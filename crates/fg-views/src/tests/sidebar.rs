//! The sidebar in a window: a press opens a place and marks it, a drive opens into its folders without waiting, a
//! source that never answers holds nothing up, a drive that goes away goes from the tree, the keyboard, the mirror.

use crate::sidebar::model::Section;
use crate::sidebar::{FilesSidebar, FilesSidebarEvent, id_of, key_of, set_width, width};
use crate::sources::CloudFolder;
use crate::testing::{FakeSources, drive, frame, on_explorer, open};
use glint_core::fsx::DriveKind;
use glint_explorer::explorer::explorer;
use glint_explorer::explorer::fake::{FakeDisk, folder};
use glint_explorer::state;
use glint_kit::kit::prelude::*;
use glint_model::location::Location;
use glint_model::marks::Label;
use glint_query::MarksFilter;
use glint_views::testing as glint;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::cell::RefCell;
use std::rc::Rc;

fn disk() -> FakeDisk {
    let disk = FakeDisk::new();
    disk.folder("C:\\", vec![folder("C:\\", "Users"), folder("C:\\", "Windows")]);
    disk.folder("C:\\Users", vec![]);
    disk.folder("D:\\", vec![]);
    disk.set_drives(vec![
        drive("C:\\", "System", DriveKind::Fixed),
        drive("D:\\", "Stick", DriveKind::Removable),
        drive("Z:\\", "Share", DriveKind::Network),
    ]);
    disk
}

/// The sidebar beside an empty page, in a window as the app has it.
struct Beside {
    side: Entity<FilesSidebar>,
}

impl Render for Beside {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        row_start()
            .size_full()
            .items_stretch()
            .child(self.side.clone())
            .child(div().id("page").test_support().flex_1().h_full())
    }
}

fn sidebar(cx: &mut TestAppContext, disk: &FakeDisk, silent: bool, rtl: bool) -> VisualTestContext {
    let sources = FakeSources {
        disk: disk.clone(),
        pinned: vec![Location::parse("C:\\Users")],
        cloud: vec![CloudFolder {
            name: "OneDrive".into(),
            path: "C:\\OneDrive".into(),
        }],
        silent,
        ..FakeSources::default()
    };
    let build = move |window: &mut Window, cx: &mut Context<Beside>| Beside {
        side: cx.new(|cx| FilesSidebar::with_sources(Rc::new(sources), window, cx)),
    };
    let (mut visual, _) = open(cx, disk, "C:\\Users", rtl, build);
    on_explorer(&mut visual, |e, cx| e.refresh_drives(cx).detach());
    visual
}

fn row(section: Section, path: &str) -> ElementId {
    id_of("fg-side", &key_of(section, &Location::parse(path)))
}

fn there(visual: &mut VisualTestContext, id: ElementId) -> bool {
    glint::has_id(visual, id)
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
fn clicking_a_drive_opens_it_and_marks_it(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = sidebar(cx, &disk(), false, false);
    let bar = |path: &str, section| id_of("fg-side-bar", &key_of(section, &Location::parse(path)));
    assert!(
        there(&mut visual, bar("C:\\Users", Section::Pinned)),
        "the pinned folder shown is marked"
    );
    click(&mut visual, row(Section::Drives, "C:\\"));
    assert_eq!(shown(&mut visual), "C:\\");
    assert!(there(&mut visual, bar("C:\\", Section::Drives)));
    assert!(!there(&mut visual, bar("C:\\Users", Section::Pinned)));
    assert_eq!(
        glint::by_id(&mut visual, row(Section::Drives, "C:\\")).selected(),
        Some(true)
    );
}

#[gpui_kit::test]
fn a_drive_opens_into_its_folders_without_waiting(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let disk = disk();
    let mut visual = sidebar(cx, &disk, false, false);
    let gate = disk.hold("C:\\");
    let drive = key_of(Section::Drives, &Location::parse("C:\\"));
    click(&mut visual, id_of("fg-side-chevron", &drive));
    assert_eq!(shown(&mut visual), "C:\\Users", "the arrow opens no folder in the tab");
    assert!(
        there(&mut visual, id_of("fg-side-note", &drive)),
        "what is awaited is said"
    );
    assert!(
        there(&mut visual, row(Section::Drives, "D:\\")),
        "the rest is there meanwhile"
    );
    gate.try_send(()).unwrap();
    frame(&mut visual);
    let windows = format!("{drive}/{}", Location::parse("C:\\Windows").fold_key());
    assert!(there(&mut visual, id_of("fg-side", &windows)));
    assert!(!there(&mut visual, id_of("fg-side-note", &drive)));
    click(&mut visual, id_of("fg-side-chevron", &drive));
    assert!(
        !there(&mut visual, id_of("fg-side", &windows)),
        "the arrow closes it again"
    );
}

#[gpui_kit::test]
fn a_quick_access_read_that_never_answers_holds_nothing_up(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = sidebar(cx, &disk(), true, false);
    assert!(!there(&mut visual, row(Section::Pinned, "C:\\Users")));
    assert!(there(&mut visual, row(Section::Drives, "C:\\")));
    assert!(there(&mut visual, row(Section::Cloud, "C:\\OneDrive")));
    assert!(there(&mut visual, row(Section::Network, "Z:\\")));
}

#[gpui_kit::test]
fn a_drive_that_goes_away_leaves_the_tree(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let disk = disk();
    let mut visual = sidebar(cx, &disk, false, false);
    click(
        &mut visual,
        id_of("fg-side-chevron", &key_of(Section::Drives, &Location::parse("D:\\"))),
    );
    disk.set_drives(vec![drive("C:\\", "System", DriveKind::Fixed)]);
    on_explorer(&mut visual, |e, cx| e.refresh_drives(cx).detach());
    assert!(!there(&mut visual, row(Section::Drives, "D:\\")));
    assert!(there(&mut visual, row(Section::Drives, "C:\\")));
}

#[gpui_kit::test]
fn a_title_folds_its_section_and_the_choice_is_a_setting(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = sidebar(cx, &disk(), false, false);
    click(&mut visual, id_of("fg-side", "drives"));
    assert!(!there(&mut visual, row(Section::Drives, "C:\\")));
    let kept = visual.update(|_, cx| state::settings(cx).sidebar_folded.clone());
    assert_eq!(kept, ["files:drives"]);
    click(&mut visual, id_of("fg-side", "drives"));
    assert!(there(&mut visual, row(Section::Drives, "C:\\")));
}

#[gpui_kit::test]
fn the_keyboard_walks_the_tree_and_opens_a_place(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = sidebar(cx, &disk(), false, false);
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.focus_next(cx);
    });
    assert_eq!(glint::by_id(&mut visual, "fg-side-tree").focused(), Some(true));
    // Home, Pinned, C:\Users, Drives, C:\.
    for key in ["home", "down", "down", "down", "down", "enter"] {
        visual.update(|window, cx| window.press(key, cx));
    }
    frame(&mut visual);
    assert_eq!(shown(&mut visual), "C:\\");
}

#[gpui_kit::test]
fn the_sidebar_mirrors_for_right_to_left(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = sidebar(cx, &disk(), false, true);
    let side = glint::bounds_of(&mut visual, "fg-sidebar");
    let page = glint::bounds_of(&mut visual, "page");
    let line = glint::by_id(&mut visual, row(Section::Pinned, "C:\\Users")).bounds();
    let bar = id_of("fg-side-bar", &key_of(Section::Pinned, &Location::parse("C:\\Users")));
    let bar = glint::by_id(&mut visual, bar).bounds();
    glint::set_rtl(false);
    assert!(side.origin.x > page.origin.x, "side {side:?}, page {page:?}");
    assert!(bar.center().x > line.center().x, "bar {bar:?} in {line:?}");
}

#[gpui_kit::test]
fn the_width_stays_within_files_bounds(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = sidebar(cx, &disk(), false, false);
    assert_eq!(glint::bounds_of(&mut visual, "fg-sidebar").size.width, px(255.));
    for (asked, given) in [(100., 180.), (900., 500.), (300., 300.)] {
        visual.update(|_, cx| set_width(cx, px(asked)));
        assert_eq!(visual.update(|_, cx| width(cx)), px(given));
        assert_eq!(glint::bounds_of(&mut visual, "fg-sidebar").size.width, px(given));
    }
}

/// Folders that come above it don't move the keyboard to another row, or Enter would open the wrong one.
#[gpui_kit::test]
fn the_keyboard_stays_on_its_row_when_rows_come_above_it(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = sidebar(cx, &disk(), false, false);
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.focus_next(cx);
    });
    // Home, Pinned, C:\Users, Drives, C:\, D:\.
    for key in ["home", "down", "down", "down", "down", "down"] {
        visual.update(|window, cx| window.press(key, cx));
    }
    let drive = key_of(Section::Drives, &Location::parse("C:\\"));
    click(&mut visual, id_of("fg-side-chevron", &drive));
    visual.update(|window, cx| window.press("enter", cx));
    frame(&mut visual);
    assert_eq!(shown(&mut visual), "D:\\");
}

/// What a press on the label's row searches for.
fn searched(visual: &mut VisualTestContext, side: &Entity<FilesSidebar>, label: &str) -> String {
    let asked = Rc::new(RefCell::new(None));
    let heard = asked.clone();
    let _hears = visual.update(|_, cx| {
        cx.subscribe(side, move |_, event: &FilesSidebarEvent, _| {
            if let FilesSidebarEvent::Search(search) = event {
                *heard.borrow_mut() = Some(search.query.clone());
            }
        })
    });
    let key = format!("{}/label:{label}", Section::Tags.key());
    click(visual, id_of("fg-side", &key));
    asked.take().expect("a press on a label searches")
}

/// Whether the search `query` finds an item with `label` and `tags`.
fn finds(query: &str, label: &str, tags: &[&str]) -> bool {
    let mut filter = MarksFilter::default();
    assert!(filter.add_term(query).unwrap(), "{query}");
    filter.accepts_tags(label, tags.iter().copied(), "")
}

fn with_labels(cx: &mut TestAppContext, labels: Vec<Label>) -> (VisualTestContext, Entity<FilesSidebar>) {
    let build = |window: &mut Window, cx: &mut Context<Beside>| Beside {
        side: cx.new(|cx| FilesSidebar::with_sources(Rc::new(FakeSources::default()), window, cx)),
    };
    let (mut visual, view) = open(cx, &disk(), "C:\\Users", false, build);
    let side = visual.update(|_, cx| {
        state::update(cx, |settings| settings.labels = labels);
        view.read(cx).side.clone()
    });
    frame(&mut visual);
    (visual, side)
}

fn label(name: &str, was: &[&str]) -> Label {
    Label {
        name: name.into(),
        color: 0x00_80_00,
        was: was.iter().map(ToString::to_string).collect(),
    }
}

/// Files gives an item several tags, and Glint one label: the others stay as tags of the same names.
#[gpui_kit::test]
fn a_label_in_the_sidebar_finds_items_that_have_it_as_a_second_tag(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, side) = with_labels(cx, vec![label("My garden", &[])]);
    let query = searched(&mut visual, &side, "My garden");
    assert!(finds(&query, "Bills", &["My garden"]), "{query}");
    assert!(finds(&query, "My garden", &[]));
    assert!(!finds(&query, "Bills", &["Garden"]));
}

#[gpui_kit::test]
fn a_renamed_label_still_finds_its_old_name(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, side) = with_labels(cx, vec![label("Garden", &["Yard", "Plot; old"])]);
    let query = searched(&mut visual, &side, "Garden");
    for (label, tags) in [("Garden", &[][..]), ("Yard", &[]), ("Bills", &["Yard"])] {
        assert!(finds(&query, label, tags), "{query}: {label} {tags:?}");
    }
    assert!(!finds(&query, "Plot", &[]), "a part of an old name isn't one");
}

/// `tag:` takes a comma for the end of a name, `label:` doesn't.
#[gpui_kit::test]
fn a_label_with_a_comma_finds_no_others(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, side) = with_labels(cx, vec![label("Home, garden", &["Yard"])]);
    let query = searched(&mut visual, &side, "Home, garden");
    assert!(finds(&query, "Home, garden", &[]), "{query}");
    assert!(finds(&query, "Yard", &[]));
    assert!(!finds(&query, "Home", &[]));
}
