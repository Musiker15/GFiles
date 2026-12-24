//! The short names of folders: which there are at first, and the dialog that adds and changes them.

use crate::aliases::{self, AliasDialog};
use crate::choices::choices;
use crate::sidebar::FilesSidebar;
use crate::testing::{frame, open};
use glint_explorer::explorer::fake::FakeDisk;
use glint_kit::kit::prelude::*;
use glint_model::aliases::{Alias, resolve};
use glint_views::testing as glint;
use gpui_kit::{TestAppContext, VisualTestContext};

fn dialog(visual: &mut VisualTestContext, at: Option<usize>) -> Entity<AliasDialog> {
    let view = visual.update(|window, cx| aliases::open(at, window, cx));
    frame(visual);
    view
}

/// Types both, presses Enter, and gives whether the dialog is still there.
fn save(visual: &mut VisualTestContext, view: &Entity<AliasDialog>, name: &str, path: &str) -> bool {
    let (name, path) = (name.to_string(), path.to_string());
    visual.update(|window, cx| {
        view.update(cx, |view, cx| view.type_in(name, path, window, cx));
    });
    frame(visual);
    glint::press(visual, "enter");
    for _ in 0..50 {
        visual.run_until_parked();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    frame(visual);
    glint::has_id(visual, "fg-alias")
}

#[gpui_kit::test]
fn aliases_are_added_changed_and_taken_away(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = open(cx, &FakeDisk::new(), "C:\\x", false, FilesSidebar::new);
    let there = std::env::temp_dir().display().to_string();
    let there = there.trim_end_matches('\\').to_string();
    let at_first = visual.update(|_, cx| aliases::now(cx));
    assert!(visual.update(|_, cx| choices(cx).aliases.is_none()));

    let adding = dialog(&mut visual, None);
    for (name, path) in [
        ("", there.as_str()),
        ("a\\b", &there),
        ("work", ""),
        ("work", "C:\\no such folder"),
        ("work", "relative"),
    ] {
        assert!(save(&mut visual, &adding, name, path), "{name}, {path}");
    }
    assert!(!save(&mut visual, &adding, " work ", &format!("\"{there}\"")));
    let work = Alias {
        name: "work".into(),
        path: there.clone(),
    };
    let now = visual.update(|_, cx| aliases::now(cx));
    assert_eq!((now.len(), now.last()), (at_first.len() + 1, Some(&work)));
    visual.update(|_, cx| aliases::follow(true, cx));
    assert_eq!(resolve("@WORK").as_ref(), Some(&there));

    // Another one can't have its name, but it can keep it.
    let second = dialog(&mut visual, None);
    assert!(save(&mut visual, &second, "Work", &there));
    glint::press(&mut visual, "escape");
    let last = now.len() - 1;
    let changing = dialog(&mut visual, Some(last));
    assert!(!save(&mut visual, &changing, "WORK", &there));
    assert_eq!(visual.update(|_, cx| aliases::now(cx)[last].name.clone()), "WORK");

    visual.update(|_, cx| aliases::remove(last, cx));
    assert_eq!(visual.update(|_, cx| aliases::now(cx)), at_first);
    visual.update(|_, cx| aliases::restore(cx));
    assert!(visual.update(|_, cx| choices(cx).aliases.is_none()));
    glint_model::aliases::set(Vec::new());
}
