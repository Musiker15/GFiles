//! Headless tests of the second pane's tab kept aside (`beside.rs`).

use super::fake::*;
use super::*;
use crate::testing;
use glint_model::location::Location;
use gpui_kit::{Entity, TestAppContext};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

struct Harness {
    explorer: Entity<Explorer>,
    disk: FakeDisk,
}

impl ExplorerRig for Harness {
    fn explorer(&self) -> &Entity<Explorer> {
        &self.explorer
    }
}

/// Two panes: `C:\a` in the first, `C:\b` in the second with `two.txt` selected and the keyboard.
fn harness(cx: &mut TestAppContext) -> (Harness, TabId, TabId) {
    let (explorer, disk, _) = explorer_on_disk(cx);
    disk.folder("C:\\a", vec![file("C:\\a", "one.txt", 1, 1)]);
    disk.folder("C:\\b", vec![file("C:\\b", "two.txt", 1, 1)]);
    let h = Harness { explorer, disk };
    assert!(h.task(cx, |e, cx| {
        e.navigate_task(Location::parse("C:\\a"), NavOptions::default(), cx)
    }));
    h.run(cx, Explorer::toggle_dual);
    assert!(h.task(cx, |e, cx| {
        e.navigate_task(Location::parse("C:\\b"), NavOptions::default(), cx)
    }));
    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\b\\two.txt")), cx));
    let [first, second] = h.read(cx, Explorer::visible_tabs)[..] else {
        panic!("two panes")
    };
    (h, first, second)
}

fn folder_of(h: &Harness, cx: &TestAppContext, id: TabId) -> Option<String> {
    h.read(cx, |e| e.tab(id).map(|tab| tab.location.text().into_owned()))
}

#[gpui_kit::test]
fn a_parked_tab_keeps_its_folder_and_selection(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (h, first, second) = harness(cx);
    assert_eq!(h.run(cx, Explorer::park_beside), Some(second));
    assert_eq!(h.read(cx, Explorer::visible_tabs), [first]);
    assert_eq!(h.read(cx, Explorer::active_pane), 0);
    assert!(h.read(cx, |e| e.is_parked(second)));
    assert_eq!(folder_of(&h, cx, second).as_deref(), Some("C:\\b"));
    assert_eq!(h.run(cx, Explorer::park_beside), None, "there is none any more");
    assert!(h.run(cx, |e, cx| e.bring_beside(second, cx)));
    cx.run_until_parked();
    let kept = h.read(cx, |e| {
        e.tab(second)
            .is_some_and(|tab| tab.selection.contains(Path::new("C:\\b\\two.txt")))
    });
    assert!(kept);
}

#[gpui_kit::test]
fn bringing_it_back_leaves_the_keyboard_where_it_was(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (h, first, second) = harness(cx);
    h.run(cx, Explorer::park_beside);
    assert!(h.run(cx, |e, cx| e.bring_beside(second, cx)));
    assert_eq!(h.read(cx, Explorer::visible_tabs), [first, second]);
    assert_eq!(h.read(cx, Explorer::active_pane), 0);
    assert!(!h.run(cx, |e, cx| e.bring_beside(second, cx)), "it is there");
}

#[gpui_kit::test]
fn trading_places_keeps_the_other_tabs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (h, first, second) = harness(cx);
    h.run(cx, |e, cx| {
        e.focus_pane(0, cx);
        e.new_tab(None, cx);
        e.activate_tab(first, cx);
        e.focus_pane(1, cx);
    });
    let other = h.read(cx, |e| e.panes()[0].tabs[1]);
    h.run(cx, Explorer::trade_beside);
    h.read(cx, |e| {
        assert_eq!(e.panes()[0].tabs, [second, other]);
        assert_eq!(e.visible_tabs(), [second, first]);
        assert_eq!(e.active_tab_id(), second, "the keyboard stays with its folder");
    });
}

#[gpui_kit::test]
fn what_opens_in_the_second_pane_joins_the_first_ones_tabs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (h, first, second) = harness(cx);
    // In the background: what is on screen stays, and so does the keyboard.
    h.run(cx, |e, cx| e.open_in_new_tab(Location::parse("C:\\a"), cx));
    h.run(cx, |e, cx| e.gather_beside(second, cx));
    h.read(cx, |e| {
        assert_eq!((e.panes()[0].tabs.len(), e.visible_tabs()), (2, vec![first, second]));
        assert_eq!(e.active_pane(), 1);
    });
    // Shown: it is so in the first pane.
    h.run(cx, |e, cx| e.new_tab(None, cx));
    let new = h.read(cx, Explorer::active_tab_id);
    h.run(cx, |e, cx| e.gather_beside(second, cx));
    h.read(cx, |e| {
        assert_eq!(e.visible_tabs(), [new, second]);
        assert_eq!(e.active_tab_id(), new);
    });
}

#[gpui_kit::test]
fn a_second_pane_that_joins_the_first_still_opens_its_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (h, first, second) = harness(cx);
    h.disk.folder("C:\\c", vec![file("C:\\c", "three.txt", 1, 1)]);
    let opening = h.run(cx, |e, cx| {
        let opening = e.open_in_other_pane(Location::parse("C:\\c"), Some(0), cx);
        e.join_beside(cx);
        opening
    });
    opening.detach();
    cx.run_until_parked();
    assert_eq!(folder_of(&h, cx, second).as_deref(), Some("C:\\c"));
    h.read(cx, |e| {
        assert_eq!(e.panes()[0].tabs, [first, second]);
        assert_eq!(e.visible_tabs(), [second]);
    });
}

#[gpui_kit::test]
fn a_forgotten_tab_stops_its_measuring_and_is_gone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (h, first, second) = harness(cx);
    h.run(cx, |e, cx| e.forget_parked(second, cx));
    assert!(folder_of(&h, cx, second).is_some(), "a tab on screen isn't parked");
    h.run(cx, Explorer::park_beside);
    let closed = heard(&h, cx);
    h.run(cx, |e, cx| e.forget_parked(second, cx));
    assert_eq!(folder_of(&h, cx, second), None);
    assert_eq!(*closed.borrow(), [second]);
    h.run(cx, |e, cx| e.forget_parked(first, cx));
    assert!(folder_of(&h, cx, first).is_some());
    drop(h.disk);
}

/// The tabs that closed from now on: what stops a search and the measuring goes with that event.
fn heard(h: &Harness, cx: &mut TestAppContext) -> Rc<RefCell<Vec<TabId>>> {
    let closed = Rc::new(RefCell::new(Vec::new()));
    let hearing = closed.clone();
    cx.update(|cx| {
        cx.subscribe(&h.explorer, move |_, event: &ExplorerEvent, _| {
            if let ExplorerEvent::TabClosed { tab, .. } = event {
                hearing.borrow_mut().push(*tab);
            }
        })
        .detach();
    });
    closed
}
