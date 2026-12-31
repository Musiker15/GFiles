//! The Shelf at the end of the window (`fg_views::shelf`): when it is there, and what is done about what it says.

use crate::compact;
use crate::pairs;
use crate::window::FilesWindow;
use fg_views::choices::{self, choices};
use fg_views::shelf::{Shelf, ShelfEvent};
use glint_explorer::explorer::{self, DropAction, OpNotice};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::format::{format_count, plural};
use glint_model::paths::RECYCLE_BIN;
use std::path::Path;

/// A window that is narrower has no room for it: the files would have next to none.
const LEAST: Pixels = px(700.);

fn has_room(window: &Window, cx: &App) -> bool {
    pairs::width_of(window, cx) >= LEAST && !compact::is_on()
}

impl FilesWindow {
    /// Makes the Shelf when it is wanted and has room, and lets go of it when not.
    pub(crate) fn follow_shelf(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shows = choices(cx).shelf && has_room(window, cx) && self.answers.is_none();
        if shows == self.shelf.is_some() {
            return;
        }
        self.shelf = shows.then(|| {
            let made = cx.new(|cx| Shelf::new(window, cx));
            cx.subscribe_in(&made, window, |this, _, event, window, cx| {
                this.on_shelf(event, window, cx);
            })
            .detach();
            made
        });
        cx.notify();
    }

    /// Shows the Shelf, with the keyboard in it, or takes it away. What it holds stays.
    pub(crate) fn toggle_shelf(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !choices(cx).shelf && !has_room(window, cx) {
            let small = Notification::info(t!("Make the window wider first."));
            window.push_notification(small.title(t!("There is no room for the Shelf")), cx);
            return;
        }
        choices::change(cx, |choices| choices.shelf = !choices.shelf);
        self.follow_shelf(window, cx);
        match &self.shelf {
            Some(there) => window.focus(&there.focus_handle(cx), cx),
            None => self.focus_files(window, cx),
        }
    }

    fn on_shelf(&mut self, event: &ShelfEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            ShelfEvent::Menu(command) => Self::menu_command(command, window, cx),
            ShelfEvent::Delete(paths) => {
                // Whatever the tab in front shows: they are somewhere else.
                let bin = Path::new(RECYCLE_BIN);
                let deleting = explorer::explorer(cx).update(cx, |_, cx| {
                    explorer::Explorer::drop_files(paths.clone(), bin, DropAction::Move, cx)
                });
                cx.spawn(async move |_, cx| {
                    deleting.await;
                    cx.update(|cx| explorer::explorer(cx).update(cx, explorer::Explorer::prune_basket))
                        .await;
                })
                .detach();
            }
            ShelfEvent::ToFiles => self.focus_files(window, cx),
        }
    }

    /// Says what was put on the Shelf, unless it can be seen there. `false` for any other notice.
    pub(crate) fn tells_of_shelf(&self, notice: &OpNotice, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let OpNotice::Basketed { added, total } = notice else {
            return false;
        };
        if self.shelf.is_none() {
            let said = if *added == 0 {
                Notification::info(t!("All of it is on the Shelf already"))
            } else {
                Notification::success(t!(
                    "Added {what} to the Shelf ({total} on it)",
                    what = plural(*added, "item"),
                    total = format_count(*total)
                ))
            };
            window.push_notification(said, cx);
        }
        true
    }
}
