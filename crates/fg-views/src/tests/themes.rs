//! Making a theme: the window has its colors while they are typed, and keeps them only once it is saved.

use crate::choices::{self, Coloring, choices};
use crate::sidebar::FilesSidebar;
use crate::testing::{frame, open};
use crate::themes;
use fg_import::Area;
use fg_theme::{argb, palette};
use glint_explorer::explorer::fake::FakeDisk;
use glint_kit::kit::prelude::*;
use glint_views::testing as glint;
use gpui_kit::{TestAppContext, VisualTestContext};

/// The color of the sidebar in a dark window, or whatever it is in a light one.
fn sidebar(visual: &mut VisualTestContext) -> Hsla {
    visual.update(|_, cx| palette(cx).sidebar)
}

#[gpui_kit::test]
fn a_theme_is_made_changed_and_taken_away(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = open(cx, &FakeDisk::new(), "C:\\x", false, FilesSidebar::new);
    visual.update(|_, cx| {
        glint_explorer::state::update(cx, |settings| settings.theme = glint_model::store::Theme::Dark);
    });
    let usual = sidebar(&mut visual);
    let red = "#80FF0000";
    let type_in = |visual: &mut VisualTestContext, view: &Entity<themes::ThemeDialog>, name: &str, color: &str| {
        visual.update(|window, cx| {
            view.update(cx, |view, cx| view.type_in(name, Area::Sidebar, color, window, cx));
        });
        frame(visual);
    };
    // Left without saving, nothing is kept.
    let view = visual.update(|window, cx| themes::open(None, window, cx));
    frame(&mut visual);
    type_in(&mut visual, &view, "Night", red);
    assert_eq!(sidebar(&mut visual), argb(0x80FF_0000), "it shows while it is typed");
    drop(view);
    glint::press(&mut visual, "escape");
    frame(&mut visual);
    frame(&mut visual);
    assert_eq!(sidebar(&mut visual), usual);
    assert_eq!(visual.update(|_, cx| choices(cx).themes.len()), 0);

    let view = visual.update(|window, cx| themes::open(None, window, cx));
    frame(&mut visual);
    // What is no color can't be saved, and neither can a theme without a name.
    for (name, color) in [("Night", "red"), ("", red), ("Night", "")] {
        type_in(&mut visual, &view, name, color);
        glint::press(&mut visual, "enter");
        frame(&mut visual);
        assert!(glint::has_id(&mut visual, "fg-theme"), "{name}, {color}");
    }
    type_in(&mut visual, &view, "Night", red);
    glint::click(&mut visual, "fg-theme-save");
    frame(&mut visual);
    assert!(!glint::has_id(&mut visual, "fg-theme"));
    assert_eq!(
        visual.update(|_, cx| choices(cx).coloring.clone()),
        Coloring::Own("Night".into())
    );
    assert_eq!(sidebar(&mut visual), argb(0x80FF_0000));

    visual.update(|_, cx| themes::remove(cx));
    assert_eq!(sidebar(&mut visual), usual);
    visual.update(|_, cx| choices::change(cx, |choices| *choices = choices::Choices::default()));
}
