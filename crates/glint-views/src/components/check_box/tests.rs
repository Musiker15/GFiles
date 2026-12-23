//! The check boxes in the list and among the tiles.

use crate::components::clicks::tests::{ONE_CLICK, Ui, VIEWS, open};
use crate::explorer::{Choosing, ViewMode};
use crate::kit::prelude::*;
use crate::testing;
use crate::theme;
use glint_model::file_dialog::FileKind;
use glint_model::habits::Habits;
use gpui_kit::accesskit::Node;
use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
use gpui_kit::{AccessibleAction, Element, TestAppContext};
use std::cell::Cell;

thread_local!(static DRAWN: Cell<usize> = const { Cell::new(0) });

/// A row of the list was drawn.
pub(in crate::components) fn row_drawn() {
    DRAWN.set(DRAWN.get() + 1);
}

const BOXES: Habits = Habits {
    check_boxes: true,
    ..Habits::GLINT
};

impl Ui {
    /// Where the check box of item `i` is and whether it is ticked, if it has one.
    fn check_box(&mut self, i: usize) -> Option<(Bounds<Pixels>, bool)> {
        let id = if self.grid {
            "file-grid-check"
        } else {
            "file-list-check"
        };
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            let found = window.try_find((id, i))?;
            Some((found.bounds(), found.checked() == Some(true)))
        })
    }

    fn press_box(&mut self, i: usize) {
        let (bounds, _) = self.check_box(i).expect("a check box");
        self.click(bounds.center(), 1);
    }
}

#[gpui_kit::test]
fn a_box_can_be_pressed_by_a_screen_reader(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    cx.update(|cx| {
        let t = theme::tokens(cx).clone();
        let square = super::check_box(("box", 0), "a.txt".into(), false, &t, |_, _| {});
        let mut node = Node::new(Role::CheckBox);
        Element::write_a11y_info(&square.into_element(), &mut node);
        assert!(node.supports_action(AccessibleAction::Click));
    });
}

#[gpui_kit::test]
fn a_selected_row_has_a_check_box_in_place_of_its_icon(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for view in VIEWS {
        let mut ui = open(cx, view, "C:\\x\\in", BOXES);
        let one = ui.item(1);
        ui.click(one, 1);
        assert_eq!(ui.check_box(1).map(|(_, on)| on), Some(true), "{view:?}");
        assert_eq!(ui.check_box(2).map(|(_, on)| on), Some(false), "{view:?}");
        ui.visual.update(|window, cx| {
            let name = if view == ViewMode::Grid {
                "file-grid-check"
            } else {
                "file-list-check"
            };
            let found = window.find((name, 1usize));
            assert_eq!(found.role(), Some(Role::CheckBox), "{view:?}");
            assert_eq!(found.label(), Some("one.txt"), "{view:?}");
            window.render_frame(cx);
        });
    }
}

#[gpui_kit::test]
fn a_click_on_the_box_toggles_and_doesnt_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let habits = Habits {
        check_boxes: true,
        ..ONE_CLICK
    };
    for view in VIEWS {
        let mut ui = open(cx, view, "C:\\x\\in", habits);
        for i in [0, 1] {
            ui.press_box(i);
            assert_eq!(ui.check_box(i).map(|(_, on)| on), Some(true), "{view:?}");
            let (bounds, _) = ui.check_box(i).expect("a check box");
            ui.click(bounds.center(), 2);
            assert_eq!(ui.check_box(i).map(|(_, on)| on), Some(false), "{view:?}");
        }
        assert_eq!(ui.opened(), Vec::<String>::new(), "{view:?}");
        assert_eq!(ui.path(), "C:\\x\\in", "{view:?}");
        // Nor does it begin to drag.
        let (bounds, _) = ui.check_box(1).expect("a check box");
        ui.down(bounds.center(), 1);
        let away = ui.item(3);
        ui.drag_to(away);
        assert!(ui.visual.update(|_, cx| !cx.has_active_drag()), "{view:?}");
        ui.up(away);
        assert_eq!(ui.selected(), ["one.txt"], "{view:?}");
    }
}

#[gpui_kit::test]
fn the_box_leaves_the_others_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for view in VIEWS {
        let mut ui = open(cx, view, "C:\\x\\in", BOXES);
        for i in [1, 2, 3] {
            ui.press_box(i);
        }
        assert_eq!(ui.selected(), ["one.txt", "two.txt", "zip.zip"], "{view:?}");
        ui.press_box(2);
        assert_eq!(ui.selected(), ["one.txt", "zip.zip"], "{view:?}");
    }
}

#[gpui_kit::test]
fn no_boxes_when_switched_off(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for view in VIEWS {
        let mut ui = open(cx, view, "C:\\x\\in", BOXES);
        assert!(ui.check_box(1).is_some(), "{view:?}");
        glint_model::habits::set_habits(Habits::GLINT);
        ui.visual.update(|_, cx| crate::state::update(cx, |_| {}));
        ui.frame();
        let one = ui.item(1);
        ui.click(one, 1);
        assert!(ui.check_box(1).is_none(), "{view:?}");

        // Nor in a window that answers a program's dialog, nor where a name is typed.
        let mut ui = open(cx, view, "C:\\x\\in", BOXES);
        ui.rename("C:\\x\\in\\one.txt");
        assert!(ui.check_box(1).is_none(), "{view:?}");
        assert!(ui.check_box(2).is_some(), "{view:?}");
        let explorer = ui.explorer.clone();
        ui.visual.update(|_, cx| {
            explorer.update(cx, |e, cx| {
                e.set_choosing(Choosing::Files(FileKind::default()), cx);
            });
        });
        ui.frame();
        assert!(ui.check_box(2).is_none(), "{view:?}");
    }
}

#[gpui_kit::test]
fn glint_has_none(_: &mut TestAppContext) {
    assert_eq!(Habits::GLINT, Habits::default());
    let boxes = Habits::default().check_boxes;
    assert!(!boxes);
}

#[gpui_kit::test]
fn a_tile_has_its_box_at_the_reading_start(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        testing::set_rtl(rtl);
        let mut ui = open(cx, ViewMode::Grid, "C:\\x\\in", BOXES);
        testing::set_rtl(rtl);
        ui.explorer.update(&mut ui.visual, |_, cx| cx.notify());
        ui.frame();
        let tile = ui.item(1);
        let (bounds, _) = ui.check_box(1).expect("a check box");
        assert_eq!(bounds.center().x > tile.x, rtl);
        assert!(bounds.center().y < tile.y);
    }
    testing::set_rtl(false);
}

/// Moving from a row's name to its icon draws as much as moving along its name does with no check boxes.
#[gpui_kit::test]
fn resting_on_an_icon_doesnt_build_the_list_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut drawn = Vec::new();
    for habits in [Habits::GLINT, BOXES] {
        let mut ui = open(cx, ViewMode::List, "C:\\x\\in", habits);
        ui.rest_on(1);
        let row = ui.item(1);
        let icon = ui.visual.update(|window, cx| {
            window.render_frame(cx);
            let line = window.find(("file-row", 1usize)).bounds();
            point(line.left() + px(20.), row.y)
        });
        DRAWN.set(0);
        ui.visual.update(|window, cx| window.pointer_move(icon, None, cx));
        ui.visual.run_until_parked();
        drawn.push(DRAWN.get());
        let on_it = ui.check_box(1).map(|(at, _)| at.contains(&icon));
        assert_eq!(on_it, habits.check_boxes.then_some(true));
    }
    assert_eq!(drawn[0], drawn[1], "{drawn:?}");
}
