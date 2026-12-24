//! Settings → Windows: one switch that has Glint wherever Windows would show File Explorer, and the switches it stands for:
//! "Open in Glint" on File Explorer's right-click menu, opening folders here when they are double-clicked, and Win+E. Core
//! does the registry work (verbs.rs).

use super::SettingsView;
use super::backend::Backend;
use super::widgets::{self, bad};
use crate::kit::prelude::*;
use crate::{state, t, theme};
use glint_core::verbs::Integration;
use glint_core::win_e::needs_glint_running;
use glint_model::store::{Settings, StartupSettings};
use std::sync::Arc;

/// Set where Settings offers to keep the app running for Win+E.
struct Offers;

impl Global for Offers {}

/// Has the Win+E switch come with a button that turns on Keep running in the tray and Start with Windows, wherever Win+E
/// needs the two and one of them is off. Glint only says so in the switch's hint.
pub fn offer_to_keep_running(cx: &mut App) {
    cx.set_global(Offers);
}

/// Set where the app has a switch of its own for Win+E.
struct Elsewhere;

impl Global for Elsewhere {}

/// Leaves out the Win+E switch, which needs File Explorer's settings: the app takes the key in another way and has its
/// own switch for that.
pub fn win_e_is_elsewhere(cx: &mut App) {
    cx.set_global(Elsewhere);
}

/// Whether Win+E, `taken` by the app, sometimes opens File Explorer after all: Windows doesn't read the entry (`unread`)
/// and the app doesn't always run.
#[must_use]
pub fn sometimes_misses(taken: bool, unread: bool, startup: &StartupSettings) -> bool {
    taken && unread && !(startup.keep_in_tray && startup.start_with_windows)
}

/// The words and the button that turns the two on.
fn keep_running_row(t: &theme::Tokens) -> AnyElement {
    let both = widgets::button("win-e-keep-running", t!("Turn both on"), None).on_click(|_, _, cx| {
        state::update(cx, |s| {
            s.startup.keep_in_tray = true;
            s.startup.start_with_windows = true;
        });
    });
    widgets::setting_row(
        t!("Win+E only works while Glint is running"),
        Some(t!(
            "Keep running in the tray and Start with Windows make it work at any time"
        )),
        vec![both.into_any_element()],
        t,
    )
}

/// The three switches, divided like rows of the card they sit in.
pub struct FileExplorerRows {
    backend: Arc<dyn Backend>,
    state: Option<Integration>,
    working: bool,
}

impl FileExplorerRows {
    /// Reads how File Explorer is set up.
    pub fn new(backend: Arc<dyn Backend>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let asked = backend.explorer_integration();
        cx.spawn_in(window, async move |this, cx| {
            let answer = asked.await;
            this.update(cx, |this, cx| {
                if let Ok(state) = answer {
                    this.state = Some(state);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        Self {
            backend,
            state: None,
            working: false,
        }
    }

    /// (available, menu, by default, Win+E), as last read.
    #[must_use]
    pub fn flags(&self) -> (bool, bool, bool, bool) {
        self.state.as_ref().map_or((false, false, false, false), |s| {
            (s.available, s.on.menu, s.on.by_default, s.on.win_e)
        })
    }

    /// Changes the three together (`change`).
    pub fn change(&mut self, menu: bool, by_default: bool, win_e: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.working = true;
        cx.notify();
        let asked = self.backend.set_explorer_integration(menu, by_default, Some(win_e));
        cx.spawn_in(window, async move |this, cx| {
            let answer = asked.await;
            this.update_in(cx, |this, window, cx| {
                this.working = false;
                match answer {
                    Ok(state) => this.state = Some(state),
                    Err(error) => bad(
                        window,
                        cx,
                        t!("Couldn't change File Explorer's settings"),
                        error.to_string(),
                    ),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl FileExplorerRows {
    /// Why this copy of Glint can't change File Explorer's settings.
    fn unavailable(&self) -> SharedString {
        if self.state.as_ref().is_some_and(|s| s.store) {
            t!(
                "Windows doesn't let apps from the Microsoft Store change File Explorer's settings. Glint's setup program, from glint.rafd.tech, can"
            )
        } else {
            needs_installing()
        }
    }
}

/// Why a switch that needs an installed Glint is greyed out.
pub(super) fn needs_installing() -> SharedString {
    t!("Needs Glint installed with its setup program or Scoop")
}

/// Whether this app can stand in for other programs' Open and Save dialogs: Glint can, and an app that embeds its views
/// says where it can't by leaving their section out ([`crate::actions::leave_out`]).
fn stands_in_dialogs() -> bool {
    !crate::actions::is_left_out("file-dialogs")
}

impl SettingsView {
    /// Whether Glint is wherever Windows and other programs would show File Explorer, and there from sign-in on, as the
    /// one switch leaves it.
    pub(super) fn is_main_explorer(&self, s: &Settings, cx: &App) -> bool {
        let (available, _, by_default, win_e) = self.integration.read(cx).flags();
        let there = s.startup.keep_in_tray && s.startup.start_with_windows;
        available && by_default && win_e && (s.file_dialogs.on || !stands_in_dialogs()) && there
    }

    /// The one switch.
    pub(super) fn main_explorer(&self, s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.integration.read(cx);
        let available = rows.flags().0;
        let hint = if available && !stands_in_dialogs() {
            t!("Folders and Win+E open here, and Glint waits in the tray from when you sign in")
        } else if available {
            t!(
                "Folders and Win+E open here, other programs' Open and Save dialogs show Glint, and Glint waits in the tray from when you sign in"
            )
        } else {
            rows.unavailable()
        };
        let disabled = !available || rows.working;
        let row = widgets::switch_row(
            "main-explorer",
            t!("Use Glint as the main file explorer"),
            Some(hint),
            self.is_main_explorer(s, cx),
            disabled,
            widgets::toggler(cx, Self::take_over),
            t,
        );
        widgets::section(
            "main-explorer",
            t!("In place of File Explorer"),
            None,
            vec![row.into_any_element()],
            t,
        )
    }

    /// Everything the switch stands for, on or off. Turned off, Glint stays in the tray as it was, and on File Explorer's
    /// menu if it is there.
    fn take_over(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.integration.update(cx, |rows, cx| {
            let menu = rows.flags().1;
            rows.change(on || menu, on, on, window, cx);
        });
        state::update(cx, |s| {
            if stands_in_dialogs() {
                s.file_dialogs.on = on;
            }
            if on {
                s.startup.keep_in_tray = true;
                s.startup.start_with_windows = true;
            }
        });
    }
}

impl Render for FileExplorerRows {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let (available, menu, by_default, win_e) = self.flags();
        let disabled = !available || self.working;
        let win_e_hint = if needs_glint_running() {
            t!(
                "While Glint is running, Win+E opens This PC here instead of File Explorer. To have it at any time, turn on Keep running in the tray and Start with Windows."
            )
        } else {
            t!(
                "Win+E opens This PC here instead of File Explorer. Turning it off, or uninstalling Glint, gives Win+E back to File Explorer."
            )
        };
        // Why they can't be changed is said once, by the switch for all of them.
        let hint = |text: SharedString| available.then_some(text);
        let mut rows = vec![
            widgets::switch_row(
                "file-explorer-menu",
                t!("Open in Glint from File Explorer"),
                hint(t!(
                    "On the right-click menu of folders, drives and empty space in a folder (Show more options on Windows 11)"
                )),
                menu,
                disabled,
                widgets::toggler(cx, move |this, on, window, cx| {
                    this.change(on, on && by_default, on && win_e, window, cx);
                }),
                &t,
            ),
            widgets::switch_row(
                "file-explorer-default",
                t!("Open folders in Glint by default"),
                hint(t!(
                    "Double-clicking a folder in File Explorer or on the desktop opens it here. Drives, This PC, the Recycle Bin and libraries stay in File Explorer."
                )),
                by_default,
                disabled,
                widgets::toggler(cx, move |this, on, window, cx| {
                    this.change(menu || on, on, win_e, window, cx);
                }),
                &t,
            ),
        ];
        if !cx.has_global::<Elsewhere>() {
            rows.push(widgets::switch_row(
                "file-explorer-win-e",
                t!("Win+E opens Glint"),
                hint(win_e_hint),
                win_e,
                disabled,
                widgets::toggler(cx, move |this, on, window, cx| {
                    this.change(menu || on, by_default, on, window, cx);
                }),
                &t,
            ));
        }
        let mut rows: Vec<_> = rows.into_iter().map(IntoElement::into_any_element).collect();
        if cx.has_global::<Offers>() && sometimes_misses(win_e, needs_glint_running(), &state::settings(cx).startup) {
            rows.push(keep_running_row(&t));
        }
        col().children(widgets::divided(rows, &t))
    }
}
