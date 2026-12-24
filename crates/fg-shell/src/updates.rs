//! Keeping GFiles up to date, with Glint's updater (`glint_updater`): it looks for a newer release at the start and every
//! hour, downloads its setup program, checks that it is signed with our key, and installs it as the app quits or when
//! someone asks. Only the setup program's copy does that. Every other one says that there is a newer version.

use crate::{NAME, background, win_e};
use fg_views::closing;
use fg_views::properties::{saving, when_saved};
use glint_explorer::state;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_updater::{Hooks, Publisher, Updater, others_running};
use glint_views::components::settings::{ABOUT, open_at};
use glint_views::dialogs::{self, Question};
use std::cell::RefCell;
use std::rc::Rc;

/// The minisign public key our releases are signed with, in base64. Empty until there is one, and nothing is looked for
/// then. scripts/release.mjs reads this line, so it stays on one, and signs with no other key.
pub(crate) const PUBLIC_KEY: &str = "";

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
    // The first version already wrote down which one ran.
    greets_without_a_mark: false,
    in_background: win_e::is_running_helper,
};

/// Whether the setup program put this copy here. scripts/install.ps1 leaves the same mark but no uninstaller, and builds
/// the next version itself.
fn by_setup() -> bool {
    std::env::current_exe().is_ok_and(|exe| has_uninstaller(&exe))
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
        busy: Rc::new(|cx| closing::working(cx) || saving(cx)),
        main_window: |cx| cx.windows().first().copied(),
        reveal: background::reveal,
        open_about: |window, cx| open_at(window, cx, Some(ABOUT)),
    };
    let auto = state::settings(cx).app.auto_update;
    let tls = glint_core::tools::install_tls_provider;
    let updater = glint_updater::init(cx, GFILES, tls, hooks, in_tray, auto);
    follow(&updater, cx);
    cx.on_app_quit(|cx| {
        glint_updater::on_quit(cx);
        std::future::ready(())
    })
    .detach();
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
    let leave = move |cx: &mut App| {
        if let Some(go) = go.borrow_mut().take() {
            when_saved(cx, go);
        }
    };
    let Some(window) = cx.windows().first().copied().filter(|_| others || closing::working(cx)) else {
        return leave(cx);
    };
    let words = if others {
        t!(
            "The other windows of Glint are closed too, and a copy, a move or a delete that still runs stops where it is."
        )
    } else {
        t!("A copy, a move or a delete is still running, and installing the update stops it where it is.")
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
