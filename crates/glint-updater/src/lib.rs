//! Finding, downloading and installing updates: Glint's, or those of an app that embeds Glint's crates and says so
//! ([`Publisher`]).
//!
//! docs/architecture/updates.md describes the flow from a check to the installer. Copies that are already installed
//! rely on the feed, `PUBLIC_KEY`, the installer's command line and the files in the updates folder, so a change to
//! any of them must keep those copies updating.

#![forbid(unsafe_code)]
#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

mod feed;
mod files;
mod installer;
mod model;
mod rows;
mod scoop;
mod signature;
mod source;
mod view;
mod words;

pub use feed::{Available, notes_text};
pub use model::{ConfirmQuit, Hooks, Install, InstallError, Offer, Policy, Status, Updater, UpdaterEvent, Waits};
pub use rows::{auto_row, install_words, update_row, with_notes};
pub use source::CheckError;
pub use view::{show, update_button, window_active};

// The kit's and the explorer's modules keep the paths they have in the crates above (`crate::kit`, `crate::t!`).
#[cfg(all(feature = "test-support", not(test)))]
use glint_explorer::testing;
pub(crate) use glint_explorer::{core_bridge, persistence, platform};
pub(crate) use glint_kit::{i18n, kit, t, theme};
#[cfg(test)]
use glint_views::testing;

use crate::kit::prelude::*;
use feed::parse_version;
use installer::{LaunchError, Launcher, Windows};
use model::Config;
use source::Source;
use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// The minisign public key the releases are signed with, in base64 as Tauri's updater stores it.
///
/// `crates/glint-index/update-pubkey.txt` holds the same key for the instant search service, and a test compares
/// the two. `scripts/release.mjs` reads this line with a regular expression, so it stays in this file on one line.
pub const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IENFMzYxRjUwQTI4MTYxQzcKUldUSFlZR2lVQjgyenRlb0tmR1RMMEprZWxKdTNHZVhON0hNU1haSGNUYzdSY0czYkt0dXJLaXgK";

/// Whose updates these are.
#[derive(Clone, Copy, Debug)]
pub struct Publisher {
    /// The app's name, which GitHub is told with the version.
    pub name: &'static str,
    /// This build's version, `x.y.z`.
    pub version: &'static str,
    /// The update manifest of the latest release.
    pub manifest: &'static str,
    /// GitHub's API for the latest release, asked when the manifest can't be used.
    pub latest_release: &'static str,
    /// The releases page. A version's notes are at `…/tag/v<version>`.
    pub releases: &'static str,
    /// The minisign public key the releases are signed with, in base64 as Tauri's updater stores it. Empty while there is
    /// none: nothing is looked for then.
    pub public_key: &'static str,
    /// The app's name in Scoop.
    pub scoop: &'static str,
    /// Whether the setup program installed this copy, which then updates itself with the next one.
    pub installed_by_setup: fn() -> bool,
    /// Whether a copy made for an ARM processor was installed here once.
    pub had_one_for_arm: fn() -> bool,
    /// Whether a start that finds saved settings but no note of the version before is told that it was updated: the
    /// app's first versions wrote no such note.
    pub greets_without_a_mark: bool,
    /// Whether a process of this same program, by its id, only waits in the background, so that installing may end it.
    pub in_background: fn(u32) -> bool,
    /// Whether a process that this one started, by its id, has a window of its own, which installing would end. The others
    /// it started are its helpers.
    pub is_window: fn(u32) -> bool,
}

/// Glint's own releases.
pub const GLINT: Publisher = Publisher {
    name: "Glint",
    version: env!("CARGO_PKG_VERSION"),
    manifest: "https://github.com/shadijhade/glint/releases/latest/download/latest.json",
    latest_release: "https://api.github.com/repos/shadijhade/glint/releases/latest",
    releases: "https://github.com/shadijhade/glint/releases",
    public_key: PUBLIC_KEY,
    scoop: "glint",
    installed_by_setup: glint_core::installed_by_setup,
    had_one_for_arm: || false,
    greets_without_a_mark: true,
    in_background: |_| false,
    is_window: |_| false,
};

/// Where the tests' models look.
#[cfg(any(test, feature = "test-support"))]
pub(crate) const RELEASES: &str = GLINT.releases;

/// Whose updates this process looks for ([`init`]).
static PUBLISHER: OnceLock<Publisher> = OnceLock::new();

/// Whose updates these are: what [`init`] was given, and Glint in the tests, which make their models themselves.
pub(crate) fn publisher() -> &'static Publisher {
    PUBLISHER.get().unwrap_or(&GLINT)
}

/// How often Glint looks, by the wall clock (time asleep counts).
const CHECK_EVERY: Duration = Duration::from_hours(1);

/// After a look that failed (offline, or just woken with the network not back yet), the next one comes sooner.
const RETRY_AFTER: Duration = Duration::from_mins(10);

/// How often the clock is read. Windows' timers don't count time asleep (since Windows 8), so one long timer would
/// wait for hours of time awake; a short one wakes nothing that matters.
const TICK: Duration = Duration::from_mins(5);

/// Coming back to the window after this long away looks again.
const LOOK_AGAIN_AFTER_AWAY: Duration = Duration::from_mins(30);

/// The shared model, in a GPUI `Global`.
struct Shared(Entity<Updater>);

impl Global for Shared {}

/// Makes the shared model for the updates of `from` and starts checking. `install_tls` installs rustls' process-wide
/// crypto provider.
///
/// Call it once, before the first state write, because whether a saved state exists tells an update from a fresh
/// install. `started_in_tray` is true for a `--tray` start, and `auto` is the setting to install updates by
/// themselves.
pub fn init(
    cx: &mut App,
    from: Publisher,
    install_tls: fn(),
    hooks: Hooks,
    started_in_tray: bool,
    auto: bool,
) -> Entity<Updater> {
    // The first call holds, and there is one.
    PUBLISHER.set(from).ok();
    let source: Arc<dyn Source> = source::http_source(install_tls);
    let mut config = Config::for_app(started_in_tray);
    let launcher: Arc<dyn Launcher> = match dry_run() {
        Some(version) => {
            eprintln!("glint: updater dry run as version {version}: nothing is installed");
            config.current = version;
            config.policy = Policy::SelfUpdating;
            config.sibling = None;
            Arc::new(DryRun)
        }
        None => Arc::new(Windows),
    };
    let updater = cx.new(|_| {
        let mut updater = Updater::new(source, launcher, hooks, config);
        updater.auto = auto;
        updater
    });
    cx.set_global(Shared(updater.clone()));
    updater.update(cx, Updater::start);
    updater
}

/// The version in `GLINT_UPDATE_DRY_RUN`, read in a debug build only.
///
/// With it the updater acts as the setup program's copy of that version, with the real feed, download, signature
/// check, notices and quitting, but it starts nothing and prints what it would have run.
#[must_use]
pub fn dry_run() -> Option<String> {
    if !cfg!(debug_assertions) {
        return None;
    }
    std::env::var("GLINT_UPDATE_DRY_RUN")
        .ok()
        .filter(|version| parse_version(version).is_some())
}

/// Whether installing would end another window of the app: a process of this same program that isn't a helper.
#[must_use]
pub fn others_running() -> bool {
    Windows.others_running()
}

/// The dry run's [`Launcher`], which prints what it would start and starts nothing.
struct DryRun;

impl Launcher for DryRun {
    #[expect(
        clippy::disallowed_methods,
        reason = "the dry run prints the parameters it would pass"
    )]
    fn launch(&self, installer: &Path, parameters: &[u16]) -> Result<(), LaunchError> {
        eprintln!(
            "glint: dry run: would run {} {}",
            installer.display(),
            String::from_utf16_lossy(parameters)
        );
        Ok(())
    }

    fn spawn_hidden(&self, program: &Path, args: &[OsString], _dir: &Path) -> io::Result<()> {
        eprintln!("glint: dry run: would start {} {args:?}", program.display());
        Ok(())
    }

    fn others_running(&self) -> bool {
        Windows.others_running()
    }

    fn session_ending(&self) -> bool {
        Windows.session_ending()
    }
}

/// Installs a checked update as the app quits ([`Updater::install_on_quit`]). A failure goes to the crash log, as no
/// window is left to show it.
pub fn on_quit(cx: &mut App) {
    if let Some(updater) = try_shared(cx) {
        updater.update(cx, |updater, _| {
            if let Err(error) = updater.install_on_quit() {
                glint_core::crash::note(format_args!("couldn't install the update on the way out: {error}"));
            }
        });
    }
}

/// The shared model, if one was made.
pub fn try_shared(cx: &App) -> Option<Entity<Updater>> {
    cx.try_global::<Shared>().map(|shared| shared.0.clone())
}

/// Makes `updater` the shared model without starting it.
#[cfg(any(test, feature = "test-support"))]
pub fn set_shared(cx: &mut App, updater: Entity<Updater>) {
    cx.set_global(Shared(updater));
}

/// The tests, and the fakes that About's tests use.
#[cfg(any(test, feature = "test-support"))]
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        clippy::missing_panics_doc,
        reason = "the crates above use a few of them, and they panic when they fail"
    )
)]
pub mod tests;
