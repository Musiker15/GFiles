//! The navigation toolbar: Back and Up go where they say and are greyed out where there is nowhere to go, the
//! omnibar shows the folder's crumbs, and the bar mirrors.

use crate::nav_toolbar::NavToolbar;
use crate::testing::{frame, greyed, on_explorer, open};
use glint_explorer::explorer::NavOptions;
use glint_explorer::explorer::fake::{FakeDisk, file, folder};
use glint_kit::kit::prelude::{AppContext as _, Context, Window};
use glint_model::location::Location;
use glint_views::components::address_bar::AddressBar;
use glint_views::testing as glint;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, VisualTestContext, px};

fn disk() -> FakeDisk {
    let disk = FakeDisk::new();
    disk.folder("C:\\x", vec![folder("C:\\x", "docs"), file("C:\\x", "a.txt", 1, 0)]);
    disk.folder("C:\\x\\docs", vec![]);
    disk
}

fn toolbar(cx: &mut TestAppContext, path: &str, rtl: bool) -> VisualTestContext {
    let disk = disk();
    let source = disk.source();
    let build = move |window: &mut Window, cx: &mut Context<NavToolbar>| {
        let address = cx.new(|cx| AddressBar::with_source(source, window, cx));
        NavToolbar::with_address(address, cx)
    };
    open(cx, &disk, path, rtl, build).0
}

fn path(visual: &mut VisualTestContext) -> String {
    visual.update(|_, cx| {
        let explorer = glint_explorer::explorer::explorer(cx);
        explorer
            .read(cx)
            .active_tab()
            .map(|tab| tab.location.text().into_owned())
            .unwrap_or_default()
    })
}

fn go(visual: &mut VisualTestContext, path: &'static str) {
    on_explorer(visual, |e, cx| {
        e.navigate(Location::parse(path), NavOptions::default(), cx);
    });
}

fn click(visual: &mut VisualTestContext, id: &'static str) {
    visual.update(|window, cx| window.click(id, cx));
    frame(visual);
}

#[gpui_kit::test]
fn back_goes_back_and_does_nothing_without_history(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = toolbar(cx, "C:\\x", false);
    assert!(greyed(&mut visual, "fg-nav-forward"));
    go(&mut visual, "C:\\x\\docs");
    assert!(!greyed(&mut visual, "fg-nav-back"));
    click(&mut visual, "fg-nav-back");
    assert_eq!(path(&mut visual), "C:\\x");
    assert!(!greyed(&mut visual, "fg-nav-forward"));
    click(&mut visual, "fg-nav-forward");
    assert_eq!(path(&mut visual), "C:\\x\\docs");
}

#[gpui_kit::test]
fn up_goes_to_the_parent(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = toolbar(cx, "C:\\x\\docs", false);
    click(&mut visual, "fg-nav-up");
    assert_eq!(path(&mut visual), "C:\\x");
}

#[gpui_kit::test]
fn the_omnibar_shows_the_crumbs_of_the_folder(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = toolbar(cx, "C:\\x\\docs", false);
    assert!(glint::role_of(&mut visual, "x").is_some());
    assert!(glint::role_of(&mut visual, "docs").is_some());
    assert_eq!(glint::bounds_of(&mut visual, "address-omni").size.height, px(38.));
    assert!(
        !glint::has_id(&mut visual, "address-back"),
        "Files' own buttons stand in for Glint's"
    );
}

#[gpui_kit::test]
fn the_toolbar_mirrors_for_right_to_left(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = toolbar(cx, "C:\\x", true);
    let back = glint::bounds_of(&mut visual, "fg-nav-back");
    let omnibar = glint::bounds_of(&mut visual, "fg-omnibar");
    glint::set_rtl(false);
    assert!(back.origin.x > omnibar.origin.x, "back {back:?}, omnibar {omnibar:?}");
}
