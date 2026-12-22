//! The basket's drawer, which stands over the foot of the page (after `glint-views/src/components/command_bar`, whose
//! dock opens it over its own button).

use crate::window::FilesWindow;
use glint_explorer::explorer;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_views::components::basket_drawer::{BasketDrawer, BasketDrawerEvent};
use gpui_kit::base::POPUP_PRIORITY;

/// How far it stays from the page's side and foot: over the status line.
const BESIDE: Pixels = px(8.);
const ABOVE: Pixels = px(40.);

/// The drawer over a page, while it is open.
pub(crate) fn over_page(drawer: &Entity<BasketDrawer>, cx: &App) -> Option<impl IntoElement + use<>> {
    drawer.read(cx).is_open().then(|| {
        let holder = row_start().absolute().left_0().right_0().bottom(ABOVE).px(BESIDE);
        deferred(holder.child(drawer.clone())).with_priority(POPUP_PRIORITY)
    })
}

/// Whether what the basket holds can be moved and copied to where the person is: into a folder that takes files.
fn takes_files(cx: &App) -> bool {
    let explorer = explorer::explorer(cx).read(cx);
    explorer
        .active_tab()
        .is_some_and(|tab| tab.shows_a_folder() && tab.archive().is_none() && !tab.is_closed() && !tab.is_recycle_bin())
}

impl FilesWindow {
    /// Opens the drawer, or closes it. With nothing in the basket it says so instead.
    pub(crate) fn toggle_basket(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.drawer.read(cx).is_open() {
            self.drawer.update(cx, |drawer, cx| drawer.close(window, cx));
            return;
        }
        if explorer::explorer(cx).read(cx).basket().is_empty() {
            window.push_notification(
                Notification::info(t!("Alt+Shift+B puts the selection in it, from any folder."))
                    .title(t!("The basket is empty")),
                cx,
            );
            return;
        }
        self.before_drawer = window.focused(cx);
        let here = takes_files(cx);
        self.drawer.update(cx, |drawer, cx| {
            drawer.set_here(here, cx);
            drawer.open(window, cx);
        });
        cx.notify();
    }

    /// The folder shown may be another one now.
    pub(crate) fn follow_drawer(&self, cx: &mut Context<Self>) {
        if self.drawer.read(cx).is_open() {
            let here = takes_files(cx);
            self.drawer.update(cx, |drawer, cx| drawer.set_here(here, cx));
        }
    }

    pub(crate) fn on_drawer(&mut self, event: &BasketDrawerEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            BasketDrawerEvent::Menu(command) => Self::menu_command(command, window, cx),
            BasketDrawerEvent::Closed => match self.before_drawer.take() {
                Some(before) => before.focus(window, cx),
                None => self.focus_files(window, cx),
            },
            // A press elsewhere closed it, and has the keyboard where it was made.
            BasketDrawerEvent::Dismissed => self.before_drawer = None,
        }
        cx.notify();
    }
}
