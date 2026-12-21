//! The command bar: its buttons follow the selection and the folder, and send Glint's actions to the window.

use crate::command_bar::FilesCommandBar;
use crate::testing::{frame, greyed, on_explorer, open};
use glint_explorer::explorer::fake::{FakeDisk, file};
use glint_kit::actions;
use glint_kit::kit::prelude::*;
use glint_views::testing as glint;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, VisualTestContext};

/// The bar in a window that hears what it sends, as the shell's root does.
struct Heard {
    bar: Entity<FilesCommandBar>,
    focus: FocusHandle,
    sent: Vec<&'static str>,
}

impl Heard {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            bar: cx.new(|cx| FilesCommandBar::new(window, cx)),
            focus,
            sent: Vec::new(),
        }
    }
}

impl Render for Heard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &actions::Copy, _, _| this.sent.push("copy")))
            .on_action(cx.listener(|this, _: &actions::NewFolder, _, _| this.sent.push("new folder")))
            .child(self.bar.clone())
    }
}

fn window(cx: &mut TestAppContext) -> (VisualTestContext, Entity<Heard>) {
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\x",
        vec![file("C:\\x", "a.txt", 1, 0), file("C:\\x", "b.txt", 1, 0)],
    );
    open(cx, &disk, "C:\\x", false, Heard::new)
}

#[gpui_kit::test]
fn copy_is_greyed_out_without_a_selection_and_sends_glints_action_with_one(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, heard) = window(cx);
    for id in ["fg-cut", "fg-copy", "fg-rename", "fg-delete"] {
        assert!(greyed(&mut visual, id), "{id} without a selection");
    }
    assert!(!greyed(&mut visual, "fg-new-folder"));
    on_explorer(&mut visual, |e, cx| {
        let rows = e.active_tab().map(|tab| tab.rows.clone()).unwrap_or_default();
        e.select_all(&rows, cx);
    });
    for id in ["fg-cut", "fg-copy", "fg-rename", "fg-delete"] {
        assert!(!greyed(&mut visual, id), "{id} with a selection");
    }
    visual.update(|window, cx| window.click("fg-copy", cx));
    visual.update(|window, cx| window.click("fg-new-folder", cx));
    frame(&mut visual);
    assert_eq!(
        heard.read_with(&visual, |heard, _| heard.sent.clone()),
        ["copy", "new folder"]
    );
}
