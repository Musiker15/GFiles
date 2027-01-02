//! Keeping GFiles up to date, with Glint's updater (`glint_updater`): it looks for a newer release at the start and every
//! hour, downloads its setup program, checks that it is signed with our key, and installs it as the app quits or when
//! someone asks. Only the setup program's copy does that. Every other one says that there is a newer version.

use crate::{NAME, background, win_e};
use fg_views::closing;
use fg_views::database::has_unsaved;
use fg_views::properties::{saving, when_saved};
use glint_explorer::state;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_updater::{Hooks, Publisher, Updater, others_running};
use glint_views::components::preview::text::unsaved;
use glint_views::components::settings::{ABOUT, open_at};
use glint_views::dialogs::{self, Question};
use glint_win::sync::NamedMutex;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::OnceLock;

/// The minisign public key our releases are signed with, in base64. Installed copies take updates with no other key.
/// scripts/release.mjs reads this line, so it stays on one, and signs with no other key either.
pub(crate) const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDRDMjI3NjAzQjk4NTRFNDcKUldSSFRvVzVBM1lpVER3Z09pMklLYkhzYk5SeDUxM0k2Ykw1QnB2VXpOb0x0SkFPYVYydTA3ZlkK";

/// Where our releases are.
pub(crate) const GFILES: Publisher = Publisher {
    name: NAME,
    version: env!("CARGO_PKG_VERSION"),
    manifest: "https://github.com/Musiker15/GFiles/releases/latest/download/latest.json",
    latest_release: "https://api.github.com/repos/Musiker15/GFiles/releases/latest",
    releases: "https://github.com/Musiker15/GFiles/releases",
    public_key: PUBLIC_KEY,
    scoop: "gfiles",
    installed_by_setup: by_setup,
    had_one_for_arm,
    // The first version already wrote down which one ran.
    greets_without_a_mark: false,
    in_background: win_e::is_running_helper,
    is_window: has_window,
};

/// A process that has a window of its own holds this name, with its id after it: also a second window, one of another
/// profile, or the one that answers another program's dialog. An update waits for it, or asks.
const WINDOW: &str = r"Local\GFiles.Window.";

/// This process' name of that kind.
static MINE: OnceLock<Option<NamedMutex>> = OnceLock::new();

/// Lets the first window know that this process has one too.
pub(crate) fn has_a_window() {
    MINE.get_or_init(|| window_name(std::process::id()));
}

/// The name of the window of `process`, made here unless it is there already.
pub(crate) fn window_name(process: u32) -> Option<NamedMutex> {
    NamedMutex::create(&format!("{WINDOW}{process}")).ok()
}

/// Whether `process` has a window beside the first one's.
pub(crate) fn has_window(process: u32) -> bool {
    window_name(process).is_some_and(|name| name.existed())
}

/// Set once the app starts again by itself: the one that comes next would be ended by an update that installs now.
struct StartsAgain;

impl Global for StartsAgain {}

/// Leaves a waiting update for the next time the app quits: it ends only to start again.
pub(crate) fn not_this_time(cx: &mut App) {
    cx.set_global(StartsAgain);
}

/// Whether a waiting update may install as the app quits.
pub(crate) fn may_install_on_quit(cx: &App) -> bool {
    !cx.has_global::<StartsAgain>()
}

/// Whether the setup program put this copy here. scripts/install.ps1 leaves the same mark but no uninstaller, and builds
/// the next version itself.
fn by_setup() -> bool {
    std::env::current_exe().is_ok_and(|exe| has_uninstaller(&exe))
}

/// The file that the setup for ARM leaves in the app's data folder. installer.nsi has the same name.
const HAD_ARM: &str = "had-arm";

/// Whether the setup for ARM has been here. A copy for x64 that finds this is there because someone went back to it.
fn had_one_for_arm() -> bool {
    let data = glint_core::host::PathResolver.shared_local_data_dir();
    data.is_ok_and(|data| data.join(HAD_ARM).exists())
}

/// Whether the setup program's uninstaller is beside `exe`.
pub(crate) fn has_uninstaller(exe: &std::path::Path) -> bool {
    exe.with_file_name("uninstall.exe").exists()
}

/// Begins to look for updates. `in_tray` is a start without a window, where one installs before anyone opens it.
pub(crate) fn start(in_tray: bool, cx: &mut App) {
    let hooks = Hooks {
        confirm_quit: Rc::new(|cx, go| confirm(others_running(), go, cx)),
        quit: Rc::new(background::quit_for_update),
        busy: Rc::new(busy),
        main_window: |cx| cx.windows().first().copied(),
        reveal: background::reveal,
        open_about: |window, cx| open_at(window, cx, Some(ABOUT)),
    };
    let auto = state::settings(cx).app.auto_update;
    let tls = glint_core::tools::install_tls_provider;
    let updater = glint_updater::init(cx, GFILES, tls, hooks, in_tray, auto);
    follow(&updater, cx);
    cx.on_app_quit(|cx| {
        if may_install_on_quit(cx) {
            glint_updater::on_quit(cx);
        }
        std::future::ready(())
    })
    .detach();
}

/// Whether an update that nobody asked for waits.
pub(crate) fn busy(cx: &App) -> bool {
    closing::working(cx) || has_unsaved(cx) || unsaved::is_any(cx) || saving(cx)
}

/// Has the window say what `updater` has to say, and the updater follow the switch in the settings.
pub(crate) fn follow(updater: &Entity<Updater>, cx: &mut App) {
    cx.subscribe(updater, |_, event, cx| {
        if let Some(main) = cx.windows().first() {
            // Without it the app is ending, and there is nobody to tell.
            main.update(cx, |_, window, cx| glint_updater::show(event, window, cx))
                .ok();
        }
    })
    .detach();
    let following = updater.clone();
    cx.observe_global::<state::UiState>(move |cx| {
        let auto = state::settings(cx).app.auto_update;
        following.update(cx, |updater, cx| updater.set_auto(auto, cx));
    })
    .detach();
}

/// Does `go`, which ends the app to install, once nothing is lost by it. What runs here, or in the `others` that installing
/// ends as well, is asked about in the window. On no `go` is dropped.
pub(crate) fn confirm(others: bool, go: Box<dyn FnOnce(&mut App)>, cx: &mut App) {
    // The question's button can't say that it is pressed once.
    let go = Rc::new(RefCell::new(Some(go)));
    let first = cx.windows().first().copied();
    if let Some(window) = first.filter(|_| unsaved::is_any(cx)) {
        // A text that was changed in its preview comes first, then what else there is to ask.
        let then = move |_: &mut Window, cx: &mut App| {
            if let Some(go) = go.borrow_mut().take() {
                cx.defer(move |cx| confirm(others, go, cx));
            }
        };
        // Without the window the app is ending, and nobody can answer.
        window
            .update(cx, |_, window, cx| unsaved::ask_before(window, cx, Rc::new(then)))
            .ok();
        return;
    }
    let leave = move |cx: &mut App| {
        if let Some(go) = go.borrow_mut().take() {
            when_saved(cx, go);
        }
    };
    let Some(window) = cx
        .windows()
        .first()
        .copied()
        .filter(|_| others || closing::working(cx) || has_unsaved(cx))
    else {
        return leave(cx);
    };
    let words = if others {
        t!(
            "The other windows are closed too. A copy, a move or a delete that still runs stops where it is, and what isn't saved there is lost."
        )
    } else if closing::working(cx) {
        t!("A copy, a move or a delete is still running, and installing the update stops it where it is.")
    } else {
        t!("Changes to a database aren't saved yet. Installing the update loses them.")
    };
    window
        .update(cx, |_, window, cx| {
            let title = t!("Install the update now?");
            dialogs::confirm(
                window,
                cx,
                title,
                words,
                t!("Install"),
                Question::Danger,
                move |_, cx| leave(cx),
            );
        })
        .ok();
}
