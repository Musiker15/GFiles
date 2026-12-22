//! The home page: its parts in Files' order, a drive's free space said and drawn, tiles that open, sources that never
//! answer, a drive that goes away, folding, the mirror.

use crate::home::{HomeEvent, HomePage};
use crate::sidebar::id_of;
use crate::testing::{FakeSources, drive, frame, on_explorer, open};
use glint_core::fsx::DriveKind;
use glint_explorer::explorer::explorer;
use glint_explorer::explorer::fake::{FakeDisk, file};
use glint_kit::kit::prelude::{Context, ElementId, Window, px};
use glint_model::location::Location;
use glint_views::testing as glint;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::cell::RefCell;
use std::rc::Rc;

fn disk() -> FakeDisk {
    let disk = FakeDisk::new();
    disk.folder("C:\\x", vec![]);
    disk.folder("D:\\", vec![]);
    disk.set_drives(vec![
        drive("C:\\", "System", DriveKind::Fixed),
        drive("D:\\", "Stick", DriveKind::Removable),
    ]);
    disk
}

fn home(cx: &mut TestAppContext, disk: &FakeDisk, silent: bool, rtl: bool) -> VisualTestContext {
    let sources = FakeSources {
        disk: disk.clone(),
        pinned: vec![Location::parse("C:\\x"), Location::parse("D:\\")],
        recent: vec![file("C:\\x", "report.pdf", 10, 0)],
        silent,
        ..FakeSources::default()
    };
    let build =
        move |window: &mut Window, cx: &mut Context<HomePage>| HomePage::with_sources(Rc::new(sources), window, cx);
    let (mut visual, _) = open(cx, disk, "", rtl, build);
    on_explorer(&mut visual, |e, cx| e.refresh_drives(cx).detach());
    visual
}

fn tile(kind: &str, path: &str) -> ElementId {
    id_of("fg-home-tile", &format!("{kind}/{}", Location::parse(path).fold_key()))
}

fn part(name: &str) -> ElementId {
    id_of("fg-home-part", name)
}

fn click(visual: &mut VisualTestContext, id: ElementId) {
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    });
    frame(visual);
}

fn shown(visual: &mut VisualTestContext) -> String {
    visual.update(|_, cx| {
        let explorer = explorer(cx).read(cx);
        explorer
            .active_tab()
            .map(|tab| tab.location.text().into_owned())
            .unwrap_or_default()
    })
}

#[gpui_kit::test]
fn the_parts_come_in_files_order(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = home(cx, &disk(), false, false);
    let tops: Vec<_> = ["quick-access", "drives", "tags", "recent"]
        .into_iter()
        .map(|name| glint::by_id(&mut visual, part(name)).bounds().origin.y)
        .collect();
    assert!(tops.is_sorted(), "{tops:?}");
    assert!(
        !glint::has_id(&mut visual, part("network")),
        "no network drive, no part for them"
    );
}

#[gpui_kit::test]
fn a_drive_tile_says_and_draws_how_full_it_is(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = home(cx, &disk(), false, false);
    let tile = glint::by_id(&mut visual, tile("drive", "C:\\"));
    assert_eq!(tile.label(), Some("System (C:)"));
    let said = tile.description().unwrap_or_default().to_string();
    assert!(said.contains("400") && said.contains("free of"), "{said}");
    let room = glint::by_id(&mut visual, id_of("fg-home-room", "C:\\"))
        .bounds()
        .size
        .width;
    let used = glint::by_id(&mut visual, id_of("fg-home-used", "C:\\"))
        .bounds()
        .size
        .width;
    assert!((used / room - 0.6).abs() < 0.02, "{used:?} of {room:?}");
}

#[gpui_kit::test]
fn a_press_on_a_tile_opens_its_place(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = home(cx, &disk(), false, false);
    click(&mut visual, tile("pin", "C:\\x"));
    assert_eq!(shown(&mut visual), "C:\\x");
    click(&mut visual, tile("drive", "D:\\"));
    assert_eq!(shown(&mut visual), "D:\\");
}

#[gpui_kit::test]
fn recent_files_that_never_come_hold_nothing_up(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = home(cx, &disk(), true, false);
    assert!(!glint::has_id(&mut visual, part("recent")));
    assert!(glint::has_id(&mut visual, tile("drive", "C:\\")));
}

#[gpui_kit::test]
fn a_drive_that_goes_away_leaves_the_page(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let disk = disk();
    let mut visual = home(cx, &disk, false, false);
    assert!(glint::has_id(&mut visual, tile("drive", "D:\\")));
    disk.set_drives(vec![drive("C:\\", "System", DriveKind::Fixed)]);
    on_explorer(&mut visual, |e, cx| e.refresh_drives(cx).detach());
    assert!(!glint::has_id(&mut visual, tile("drive", "D:\\")));
}

#[gpui_kit::test]
fn a_title_folds_its_part(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = home(cx, &disk(), false, false);
    click(&mut visual, id_of("fg-home-title", "drives"));
    assert!(!glint::has_id(&mut visual, tile("drive", "C:\\")));
    click(&mut visual, id_of("fg-home-title", "drives"));
    assert!(glint::has_id(&mut visual, tile("drive", "C:\\")));
}

#[gpui_kit::test]
fn the_page_mirrors_for_right_to_left(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = home(cx, &disk(), false, true);
    let first = glint::by_id(&mut visual, tile("drive", "C:\\")).bounds();
    let second = glint::by_id(&mut visual, tile("drive", "D:\\")).bounds();
    let room = glint::by_id(&mut visual, id_of("fg-home-room", "C:\\")).bounds();
    let used = glint::by_id(&mut visual, id_of("fg-home-used", "C:\\")).bounds();
    glint::set_rtl(false);
    assert!(first.origin.x > second.origin.x, "{first:?} then {second:?}");
    assert!(
        (used.right() - room.right()).abs() < px(1.),
        "the bar fills from the right: {used:?} in {room:?}"
    );
}

#[gpui_kit::test]
fn a_press_on_a_label_searches_for_it(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, page) = open(cx, &disk(), "", false, |window, cx| {
        HomePage::with_sources(Rc::new(FakeSources::default()), window, cx)
    });
    // Folded at first.
    click(&mut visual, id_of("fg-home-title", "tags"));
    let asked = Rc::new(RefCell::new(None));
    let heard = asked.clone();
    let _hears = visual.update(|_, cx| {
        cx.subscribe(&page, move |_, event: &HomeEvent, _| {
            if let HomeEvent::Search(search) = event {
                *heard.borrow_mut() = Some(search.query.clone());
            }
        })
    });
    click(&mut visual, id_of("fg-home-label", "Red"));
    assert_eq!(asked.take().as_deref(), Some("tag:\"Red\""));
}
