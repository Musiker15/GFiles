//! The sidebar in a window: a press opens a place and marks it, a drive opens into its folders without waiting, a
//! source that never answers holds nothing up, a drive that goes away goes from the tree, the keyboard, the mirror.

use crate::choices;
use crate::clouds::CloudBar;
use crate::sidebar::model::Section;
use crate::sidebar::{FilesSidebar, FilesSidebarEvent, id_of, key_of, key_of_library, set_width, width};
use crate::sources::{CloudFolder, LibraryPlace};
use crate::testing::{Asked, FakeSources, choose, drive, frame, on_explorer, open};
use glint_core::fsx::{Drive, DriveKind};
use glint_explorer::core_bridge::{self, CoreEvent};
use glint_explorer::explorer::fake::{FakeDisk, folder};
use glint_explorer::explorer::{self, explorer};
use glint_explorer::platform::dragdrop::{Answer, DropAnswers, DropEvent};
use glint_explorer::platform::secondary;
use glint_explorer::{persistence, state};
use glint_kit::kit::prelude::*;
use glint_model::location::{Location, Moves};
use glint_model::marks::Label;
use glint_model::mosaic::{Side, Spot};
use glint_model::store::{AppState, SavedSearch};
use glint_query::MarksFilter;
use glint_views::testing as glint;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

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

fn one_drive(off: bool) -> CloudFolder {
    CloudFolder {
        name: "OneDrive".into(),
        path: Some("C:\\OneDrive".into()),
        off,
    }
}

fn sidebar(cx: &mut TestAppContext, disk: &FakeDisk, silent: bool, rtl: bool) -> VisualTestContext {
    let sources = FakeSources {
        disk: disk.clone(),
        pinned: Rc::new(RefCell::new(vec![Location::parse("C:\\Users")])),
        cloud: Rc::new(RefCell::new(vec![one_drive(false)])),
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
fn an_open_folder_is_read_again_when_dot_files_go(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let disk = disk();
    disk.folder("C:\\", vec![folder("C:\\", ".cache"), folder("C:\\", "Users")]);
    let mut visual = sidebar(cx, &disk, false, false);
    let drive = key_of(Section::Drives, &Location::parse("C:\\"));
    click(&mut visual, id_of("fg-side-chevron", &drive));
    let inside = |path: &str| id_of("fg-side", &format!("{drive}/{}", Location::parse(path).fold_key()));
    assert!(there(&mut visual, inside("C:\\.cache")));
    visual.update(|_, cx| choices::change(cx, |choices| choices.habits.dot_files = false));
    frame(&mut visual);
    assert!(!there(&mut visual, inside("C:\\.cache")));
    assert!(there(&mut visual, inside("C:\\Users")));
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

/// Hides these sections and shows the others.
fn hide(cx: &mut TestAppContext, sections: &[&str]) {
    let hidden = sections.iter().map(|section| (*section).to_string()).collect();
    cx.update(|cx| choices::change(cx, |choices| choices.hidden_sections = hidden));
}

/// A library of two folders, of which the second gets what is saved in it.
fn papers() -> LibraryPlace {
    LibraryPlace {
        name: "Papers".into(),
        file: "C:\\Libraries\\Papers.library-ms".into(),
        folder: Location::parse("D:\\"),
        folders: vec![
            ("Users".into(), Location::parse("C:\\Users")),
            ("Stick".into(), Location::parse("D:\\")),
        ],
    }
}

/// The sidebar with a library, with these sections hidden, and what it read.
fn with_library(cx: &mut TestAppContext, hidden: &[&str]) -> (VisualTestContext, Asked) {
    hide(cx, hidden);
    let disk = disk();
    disk.folder("C:\\Libraries\\Papers.library-ms", vec![folder("C:\\Users", "me")]);
    let sources = FakeSources {
        disk: disk.clone(),
        libraries: vec![papers()],
        ..FakeSources::default()
    };
    let asked = sources.asked.clone();
    let build = move |window: &mut Window, cx: &mut Context<Beside>| Beside {
        side: cx.new(|cx| FilesSidebar::with_sources(Rc::new(sources), window, cx)),
    };
    let (mut visual, _) = open(cx, &disk, "C:\\Users", false, build);
    on_explorer(&mut visual, |e, cx| e.refresh_drives(cx).detach());
    (visual, asked)
}

fn right_click(visual: &mut VisualTestContext, at: Point<Pixels>) {
    visual.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    visual.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    frame(visual);
}

fn heading(section: Section) -> ElementId {
    id_of("fg-side", section.key())
}

#[gpui_kit::test]
fn a_library_opens_as_one_folder_and_shows_all_of_them(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = with_library(cx, &[]);
    let key = key_of_library(&papers());
    click(&mut visual, id_of("fg-side", &key));
    assert_eq!(
        shown(&mut visual),
        "C:\\Libraries\\Papers.library-ms",
        "all of them as one"
    );
    assert!(there(&mut visual, id_of("fg-side-bar", &key)), "it is marked");
    click(&mut visual, id_of("fg-side-chevron", &key));
    for folder in ["C:\\Users", "D:\\"] {
        let folder = format!("{key}/{}", Location::parse(folder).fold_key());
        assert!(there(&mut visual, id_of("fg-side", &folder)), "{folder}");
    }
}

#[gpui_kit::test]
fn hidden_libraries_arent_read(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, asked) = with_library(cx, &["library"]);
    assert!(!asked.borrow().contains(&"libraries".to_string()));
    let library = id_of("fg-side", &key_of_library(&papers()));
    assert!(!there(&mut visual, library.clone()));
    hide(&mut visual, &[]);
    frame(&mut visual);
    assert!(asked.borrow().contains(&"libraries".to_string()));
    assert!(there(&mut visual, library));
}

#[gpui_kit::test]
fn a_heading_hides_its_section_and_the_empty_part_brings_it_back(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = with_library(cx, &[]);
    let at = glint::by_id(&mut visual, heading(Section::Drives)).bounds().center();
    right_click(&mut visual, at);
    choose(&mut visual, "Hide Drives");
    assert!(!there(&mut visual, heading(Section::Drives)));
    assert!(!there(&mut visual, row(Section::Drives, "C:\\")));
    visual.update(|_, cx| assert!(choices::choices(cx).hidden_sections.contains("drives")));
    let tree = glint::bounds_of(&mut visual, "fg-side-tree");
    right_click(&mut visual, point(tree.center().x, tree.bottom() - px(10.)));
    choose(&mut visual, "Drives");
    assert!(there(&mut visual, row(Section::Drives, "C:\\")));
}

/// Without a section to press, the row of the home page has the menu.
#[gpui_kit::test]
fn with_every_section_hidden_the_home_page_and_its_menu_are_left(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = with_library(cx, &Section::SWITCHED.map(Section::key));
    assert!(!there(&mut visual, heading(Section::Pinned)));
    click(&mut visual, heading(Section::Home));
    visual.update(|window, cx| window.click("fg-side-tree", cx));
    glint::press(&mut visual, "home");
    glint::press(&mut visual, "shift-f10");
    choose(&mut visual, "Tags");
    assert!(there(&mut visual, heading(Section::Tags)));
}

#[gpui_kit::test]
fn a_librarys_menu_opens_its_properties(cx: &mut TestAppContext) {
    thread_local! {
        static ASKED: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
    }
    let _guard = glint::lock();
    let (mut visual, _) = with_library(cx, &[]);
    visual.update(|_, cx| {
        glint_views::components::menus::use_properties(cx, Rc::new(|paths, _, _| ASKED.set(paths)));
    });
    let line = id_of("fg-side", &key_of_library(&papers()));
    let at = glint::by_id(&mut visual, line).bounds().center();
    right_click(&mut visual, at);
    choose(&mut visual, "Properties");
    assert_eq!(ASKED.take(), [papers().file]);
}

/// It opened the folder, as Enter alone does.
#[gpui_kit::test]
fn alt_and_enter_open_the_properties_of_a_row(cx: &mut TestAppContext) {
    thread_local! {
        static ASKED: RefCell<Vec<Vec<PathBuf>>> = const { RefCell::new(Vec::new()) };
    }
    let _guard = glint::lock();
    let (mut visual, _) = with_library(cx, &[]);
    visual.update(|_, cx| {
        glint_views::components::menus::use_properties(
            cx,
            Rc::new(|paths, _, _| ASKED.with_borrow_mut(|asked| asked.push(paths))),
        );
    });
    visual.update(|window, cx| window.click("fg-side-tree", cx));
    glint::press(&mut visual, "home");
    // The home page and the titles of the sections have none.
    for _ in 0..40 {
        glint::press(&mut visual, "alt-enter");
        glint::press(&mut visual, "down");
    }
    let asked = ASKED.take();
    assert!(asked.contains(&vec![papers().file]), "{asked:?}");
    assert!(asked.contains(&vec![PathBuf::from("C:\\")]), "{asked:?}");
    assert!(
        asked.iter().flatten().all(|path| path.is_absolute()),
        "only files and folders: {asked:?}"
    );
    assert_eq!(
        visual.update(|_, cx| explorer(cx).read(cx).current_location().text().into_owned()),
        "C:\\Users",
        "nothing opened"
    );
}

#[gpui_kit::test]
fn the_menu_of_a_tag_opens_all_that_has_it(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, side) = with_labels(cx, vec![label("Red", &["Rot"])]);
    let heard = Rc::new(RefCell::new(Vec::new()));
    let events = heard.clone();
    let _hears = visual.update(|_, cx| {
        cx.subscribe(&side, move |_, event: &FilesSidebarEvent, _| {
            events.borrow_mut().push(event.clone());
        })
    });
    let line = id_of("fg-side", &format!("{}/label:Red", Section::Tags.key()));
    let at = glint::by_id(&mut visual, line).bounds().center();
    right_click(&mut visual, at);
    choose(&mut visual, "Open all");
    assert!(
        matches!(&heard.take()[..], [FilesSidebarEvent::OpenAll(search)] if search.query == "tag:\"Red;Rot\""),
        "as a press on it searches"
    );
}

/// Pins as the app does, with sources that only note it.
fn pinning(cx: &mut TestAppContext) -> (VisualTestContext, Asked) {
    let asked = Asked::default();
    let sources = Rc::new(FakeSources {
        disk: disk(),
        pinned: Rc::new(RefCell::new(vec![Location::parse("C:\\Users")])),
        asked: asked.clone(),
        ..FakeSources::default()
    });
    let build = move |window: &mut Window, cx: &mut Context<Beside>| {
        persistence::init_with(cx, AppState::default());
        crate::pins::init(sources.clone(), cx);
        Beside {
            side: cx.new(|cx| FilesSidebar::with_sources(sources.clone(), window, cx)),
        }
    };
    let (visual, _) = open(cx, &disk(), "C:\\Users", false, build);
    (visual, asked)
}

#[gpui_kit::test]
fn what_is_pinned_shows_at_once_and_the_menus_know_it(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, asked) = pinning(cx);
    let known = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| {
            let app = persistence::app(cx).expect("the state");
            app.pinned.iter().map(|pin| pin.text().into_owned()).collect::<Vec<_>>()
        })
    };
    assert_eq!(known(&mut visual), ["C:\\Users"]);
    let toggle = |visual: &mut VisualTestContext, path: &str| {
        let place = Location::parse(path);
        visual.update(|window, cx| glint_views::components::sidebar::pins::toggle(&place, window, cx));
        frame(visual);
    };
    toggle(&mut visual, "C:\\Windows");
    assert!(there(&mut visual, row(Section::Pinned, "C:\\Windows")));
    assert_eq!(known(&mut visual), ["C:\\Users", "C:\\Windows"]);
    // The menu's row takes it out now. The other one refuses, and that is said.
    toggle(&mut visual, "C:\\Windows");
    assert!(!there(&mut visual, row(Section::Pinned, "C:\\Windows")));
    toggle(&mut visual, "C:\\refused");
    assert_eq!(glint::notices(&mut visual), 1);
    let done: Vec<String> = asked.borrow().iter().filter(|one| one.contains(' ')).cloned().collect();
    assert_eq!(done, ["pin C:\\Windows", "unpin C:\\Windows", "pin C:\\refused"]);
}

fn titles(visual: &mut VisualTestContext) -> Vec<&'static str> {
    let mut shown: Vec<(Pixels, &str)> = Vec::new();
    for section in Section::SWITCHED {
        let id = id_of("fg-side", section.key());
        if there(visual, id.clone()) {
            shown.push((glint::by_id(visual, id).bounds().top(), section.key()));
        }
    }
    shown.sort_by(|a, b| a.0.as_f32().total_cmp(&b.0.as_f32()));
    shown.into_iter().map(|(_, key)| key).collect()
}

#[gpui_kit::test]
fn a_section_is_moved_by_its_title_and_with_the_keyboard(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = sidebar(cx, &disk(), false, false);
    let at_first = titles(&mut visual);
    assert_eq!(at_first, ["pinned", "drives", "cloud", "network", "tags"]);
    let middle =
        |visual: &mut VisualTestContext, key: &str| glint::by_id(visual, id_of("fg-side", key)).bounds().center();
    let (from, to) = (middle(&mut visual, "tags"), middle(&mut visual, "drives"));
    let none = Modifiers::default();
    visual.simulate_mouse_down(from, MouseButton::Left, none);
    for at in [from - point(px(0.), px(20.)), to] {
        visual.simulate_mouse_move(at, MouseButton::Left, none);
        frame(&mut visual);
    }
    visual.simulate_mouse_up(to, MouseButton::Left, none);
    frame(&mut visual);
    assert_eq!(titles(&mut visual), ["pinned", "tags", "drives", "cloud", "network"]);
    // The first one goes no further up; down it goes past the next.
    visual.update(|window, cx| {
        while !window.find("fg-side-tree").focused().unwrap_or(false) {
            window.focus_next(cx);
            window.render_frame(cx);
        }
    });
    glint::press(&mut visual, "home");
    glint::press(&mut visual, "down");
    glint::press(&mut visual, "alt-shift-up");
    assert_eq!(titles(&mut visual)[0], "pinned");
    glint::press(&mut visual, "alt-shift-down");
    assert_eq!(titles(&mut visual), ["tags", "pinned", "drives", "cloud", "network"]);
}

#[gpui_kit::test]
fn an_open_folder_shows_what_comes_into_it(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let disk = disk();
    let mut visual = sidebar(cx, &disk, false, false);
    let drive = key_of(Section::Drives, &Location::parse("D:\\"));
    click(&mut visual, id_of("fg-side-chevron", &drive));
    let new = format!("{drive}/{}", Location::parse("D:\\new").fold_key());
    assert!(!there(&mut visual, id_of("fg-side", &new)));
    disk.folder("D:\\", vec![folder("D:\\", "new")]);
    visual.update(|_, cx| core_bridge::emit(cx, CoreEvent::DirChanged("d:\\".into())));
    frame(&mut visual);
    assert!(there(&mut visual, id_of("fg-side", &new)));
}

#[gpui_kit::test]
fn the_arrow_keys_make_it_wider(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = sidebar(cx, &disk(), false, false);
    let before = visual.update(|_, cx| width(cx));
    let handle = glint::by_id(&mut visual, "fg-side-handle");
    assert_eq!(handle.role(), Some(Role::Splitter));
    glint::click(&mut visual, "fg-side-handle");
    glint::press(&mut visual, "right");
    assert!(visual.update(|_, cx| width(cx)) > before);
    visual.update(|_, cx| set_width(cx, before));
}

#[gpui_kit::test]
fn a_group_of_panes_is_pinned_and_opened_again(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = pinning(cx);
    on_explorer(&mut visual, |e, cx| {
        e.set_most_panes(6);
        let spot = Spot::Beside(e.active_pane(), Side::End);
        e.tile_folder(Location::parse("D:\\"), &spot, cx);
        let lead = e.lead_of(e.active_tab_id());
        assert!(e.pin_set(lead, cx));
    });
    frame(&mut visual);
    let id = visual.update(|_, cx| persistence::pinned_sets(cx)[0].id.clone());
    let group = format!("pinned/group:{id}");
    assert!(
        there(&mut visual, id_of("fg-side-bar", &group)),
        "it is what is shown, not one of its folders"
    );
    on_explorer(&mut visual, |e, cx| {
        e.new_tab(None, cx);
        let lead = e.tab_of_pinned(&id).expect("it is open");
        e.close_tab(Some(lead), cx);
    });
    frame(&mut visual);
    assert!(!there(&mut visual, id_of("fg-side-bar", &group)));
    click(&mut visual, id_of("fg-side", &group));
    let panes = visual.update(|_, cx| explorer(cx).read(cx).on_screen().len());
    assert_eq!(panes, 2);
    assert!(there(&mut visual, id_of("fg-side-bar", &group)));
}

#[gpui_kit::test]
fn a_saved_search_stands_in_the_sidebar_until_it_is_taken_out(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let build = |window: &mut Window, cx: &mut Context<Beside>| {
        persistence::init_with(cx, AppState::default());
        Beside {
            side: cx.new(|cx| FilesSidebar::with_sources(Rc::new(FakeSources::default()), window, cx)),
        }
    };
    let (mut visual, beside) = open(cx, &disk(), "C:\\Users", false, build);
    let heading = id_of("fg-side", Section::Searches.key());
    assert!(!there(&mut visual, heading.clone()), "nothing is saved");
    let hide = |choices: &mut choices::Choices| {
        choices.hidden_sections.insert(Section::Searches.key().into());
    };
    visual.update(|_, cx| choices::change(cx, hide));
    let search = |folder: &str| SavedSearch {
        query: "invoice".into(),
        folder: Location::parse(folder),
    };
    let save = |visual: &mut VisualTestContext, folder: &str| {
        let search = search(folder);
        visual.update(|_, cx| persistence::update_app(cx, |app| app.toggle_saved_search(search)));
        frame(visual);
    };
    save(&mut visual, "C:\\Users");
    save(&mut visual, "C:\\Windows");
    assert!(there(&mut visual, heading), "who saves one wants to see it");
    let row = |folder: &str| {
        let folder = Location::parse(folder).fold_key();
        id_of(
            "fg-side",
            &format!("{}/search:{folder}:invoice", Section::Searches.key()),
        )
    };
    let side = visual.update(|_, cx| beside.read(cx).side.clone());
    let heard: Rc<RefCell<Vec<SavedSearch>>> = Rc::default();
    let asked = heard.clone();
    let listening = visual.update(|_, cx| {
        cx.subscribe(&side, move |_, event: &FilesSidebarEvent, _| {
            if let FilesSidebarEvent::Search(search) = event {
                asked.borrow_mut().push(search.clone());
            }
        })
    });
    click(&mut visual, row("C:\\Windows"));
    assert_eq!(*heard.borrow(), [search("C:\\Windows")], "it looks where it looked");
    drop(listening);
    // The key takes out the one it is on, not the other one of that name.
    visual.update(|window, cx| {
        window.focus(&side.read(cx).focus_handle(cx), cx);
        window.press("delete", cx);
    });
    frame(&mut visual);
    let left = visual.update(|_, cx| persistence::app(cx).expect("the state").saved_searches.clone());
    assert_eq!(left, [search("C:\\Users")]);
    assert!(!there(&mut visual, row("C:\\Windows")) && there(&mut visual, row("C:\\Users")));
}

#[gpui_kit::test]
fn a_connection_is_asked_for_until_it_is_there_and_its_drive_is_shown_once(cx: &mut TestAppContext) {
    use crate::connections::{Shown, State, show};
    use crate::sidebar::Ask;
    let _guard = glint::lock();
    let disk = disk();
    disk.folder("Z:\\", vec![folder("Z:\\", "Photos")]);
    let build = |window: &mut Window, cx: &mut Context<Beside>| Beside {
        side: cx.new(|cx| FilesSidebar::with_sources(Rc::new(FakeSources::default()), window, cx)),
    };
    let (mut visual, beside) = open(cx, &disk, "C:\\Users", false, build);
    on_explorer(&mut visual, |e, cx| e.refresh_drives(cx).detach());
    let nas = |state| Shown {
        id: "nas".into(),
        name: "NAS".into(),
        cloud: false,
        state,
    };
    visual.update(|_, cx| show(vec![nas(State::Off)], cx));
    let connection = || id_of("fg-side", "network/connection:nas");
    frame(&mut visual);
    assert!(there(&mut visual, connection()) && there(&mut visual, row(Section::Network, "Z:\\")));
    let heard: Rc<RefCell<Vec<FilesSidebarEvent>>> = Rc::default();
    let side = visual.update(|_, cx| beside.read(cx).side.clone());
    visual.update(|_, cx| {
        let heard = heard.clone();
        cx.subscribe(&side, move |_, event: &FilesSidebarEvent, _| {
            heard.borrow_mut().push(event.clone());
        })
        .detach();
    });
    click(&mut visual, connection());
    assert_eq!(
        *heard.borrow(),
        [FilesSidebarEvent::Connection(Ask::Connect("nas".into()))]
    );
    visual.update(|_, cx| show(vec![nas(State::On(Location::parse("Z:\\")))], cx));
    frame(&mut visual);
    assert!(there(&mut visual, connection()));
    assert!(
        !there(&mut visual, row(Section::Network, "Z:\\")),
        "the drive is the connection"
    );
    click(&mut visual, connection());
    let shown = visual.update(|_, cx| explorer(cx).read(cx).current_location().clone());
    assert!(shown.same(&Location::parse("Z:\\")), "{shown:?}");
}

/// The button that ejects the drive at `path`, in the section of the drives.
fn eject_button(path: &str) -> ElementId {
    id_of("fg-eject", &key_of(Section::Drives, &Location::parse(path)))
}

#[gpui_kit::test]
fn a_drive_that_can_be_ejected_has_a_button_that_does_it_and_opens_nothing(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let disk = disk();
    let usb = Drive {
        usb: true,
        ..drive("E:\\", "Backup", DriveKind::Fixed)
    };
    disk.set_drives(vec![
        drive("C:\\", "System", DriveKind::Fixed),
        drive("D:\\", "Stick", DriveKind::Removable),
        usb,
        drive("Z:\\", "Share", DriveKind::Network),
    ]);
    disk.folder("E:\\", vec![]);
    let mut visual = sidebar(cx, &disk, false, false);
    let there = ["C:\\", "D:\\", "E:\\", "Z:\\"].map(|path| {
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.try_find(eject_button(path)).is_some()
        })
    });
    assert_eq!(there, [false, true, true, false]);

    on_explorer(&mut visual, |e, cx| {
        e.navigate(Location::parse("E:\\"), explorer::NavOptions::default(), cx);
    });
    let shown = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| explorer(cx).read(cx).active_tab().unwrap().location.clone())
    };
    assert_eq!(shown(&mut visual), Location::parse("E:\\"));
    visual.update(|window, cx| window.click(eject_button("E:\\"), cx));
    frame(&mut visual);
    assert_eq!(disk.ejected(), ["E:\\"]);
    assert!(shown(&mut visual).is_this_pc());
    // Beside the tab on the stick, the button of another drive leaves it where it is.
    on_explorer(&mut visual, |e, cx| {
        e.navigate(Location::parse("C:\\Users"), explorer::NavOptions::default(), cx);
    });
    visual.update(|window, cx| window.click(eject_button("D:\\"), cx));
    frame(&mut visual);
    assert_eq!(disk.ejected(), ["E:\\", "D:\\"]);
    assert_eq!(shown(&mut visual), Location::parse("C:\\Users"));
}

#[gpui_kit::test]
fn a_locked_drive_says_so_until_it_is_unlocked(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let disk = disk();
    let stick = |locked| {
        vec![Drive {
            locked,
            ..drive("D:\\", "Stick", DriveKind::Removable)
        }]
    };
    disk.set_drives(stick(true));
    let mut visual = sidebar(cx, &disk, false, false);
    let line = || row(Section::Drives, "D:\\");
    let label = said(&mut visual, line());
    assert!(label.ends_with(", Locked"), "{label}");
    disk.set_drives(stick(false));
    on_explorer(&mut visual, |e, cx| e.refresh_drives(cx).detach());
    frame(&mut visual);
    let label = said(&mut visual, line());
    assert!(!label.contains("Locked"), "{label}");
}

/// The sidebar with these cloud folders, beside the bar over what is shown.
fn with_clouds(
    cx: &mut TestAppContext,
    folders: Vec<CloudFolder>,
    no_one_drive: Option<&str>,
) -> (VisualTestContext, Asked, Rc<RefCell<Vec<CloudFolder>>>) {
    struct WithBar {
        side: Entity<FilesSidebar>,
        bar: Entity<CloudBar>,
    }
    impl Render for WithBar {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let page = col().flex_1().min_w_0().h_full().child(self.bar.clone());
            row_start()
                .size_full()
                .items_stretch()
                .child(self.side.clone())
                .child(page)
        }
    }
    let disk = disk();
    disk.folder("C:\\OneDrive", vec![folder("C:\\OneDrive", "Papers")]);
    disk.folder("C:\\OneDrive\\Papers", vec![]);
    disk.folder("C:\\OneDrive - Work", vec![]);
    let asked = Asked::default();
    let folders = Rc::new(RefCell::new(folders));
    let sources = FakeSources {
        disk: disk.clone(),
        cloud: folders.clone(),
        no_one_drive: no_one_drive.map(str::to_owned),
        asked: asked.clone(),
        ..FakeSources::default()
    };
    let build = move |window: &mut Window, cx: &mut Context<WithBar>| WithBar {
        side: cx.new(|cx| FilesSidebar::with_sources(Rc::new(sources), window, cx)),
        bar: cx.new(|cx| CloudBar::new(0, cx)),
    };
    let (visual, _) = open(cx, &disk, "C:\\Users", false, build);
    (visual, asked, folders)
}

fn starts(asked: &Asked) -> Vec<String> {
    let asked = asked.borrow();
    asked.iter().filter(|one| one.starts_with("start")).cloned().collect()
}

/// What the row says of itself.
fn said(visual: &mut VisualTestContext, id: ElementId) -> String {
    glint::by_id(visual, id).label().unwrap_or_default().to_string()
}

#[gpui_kit::test]
fn onedrive_that_is_off_says_so_and_starts_from_its_menu(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, asked, _) = with_clouds(cx, vec![one_drive(true), work(false)], None);
    let line = row(Section::Cloud, "C:\\OneDrive");
    assert_eq!(said(&mut visual, line.clone()), "OneDrive, Off");
    let runs = row(Section::Cloud, "C:\\OneDrive - Work");
    assert_eq!(said(&mut visual, runs), "OneDrive - Work", "each account says its own");
    // A press opens the folder nevertheless, and starts nothing.
    click(&mut visual, line.clone());
    assert_eq!(shown(&mut visual), "C:\\OneDrive");
    assert_eq!(starts(&asked), [] as [&str; 0]);
    let at = glint::by_id(&mut visual, line.clone()).bounds().center();
    right_click(&mut visual, at);
    choose(&mut visual, "Start OneDrive");
    assert_eq!(starts(&asked), ["start OneDrive, true"]);
    assert_eq!(said(&mut visual, line.clone()), "OneDrive, Starting…");
    visual.executor().advance_clock(Duration::from_secs(2));
    frame(&mut visual);
    assert_eq!(said(&mut visual, line), "OneDrive");
}

#[gpui_kit::test]
fn a_bar_over_onedrives_folders_starts_it(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, asked, _) = with_clouds(cx, vec![one_drive(true)], None);
    let bar: ElementId = ("fg-cloud-bar", 0_usize).into();
    assert!(!there(&mut visual, bar.clone()), "over another folder");
    go(&mut visual, "C:\\OneDrive - Work");
    assert!(!there(&mut visual, bar.clone()), "it is only called alike");
    go(&mut visual, "C:\\OneDrive\\Papers");
    assert!(there(&mut visual, bar.clone()));
    // Pressed twice, it starts once.
    click(&mut visual, ("fg-cloud-start", 0_usize).into());
    click(&mut visual, ("fg-cloud-start", 0_usize).into());
    assert_eq!(starts(&asked), ["start OneDrive, true"]);
    assert!(there(&mut visual, bar.clone()), "it says that it starts");
    visual.executor().advance_clock(Duration::from_secs(2));
    frame(&mut visual);
    assert!(!there(&mut visual, bar));
}

#[gpui_kit::test]
fn onedrive_without_an_account_asks_for_the_sign_in(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, asked, _) = with_clouds(cx, vec![signed_out()], None);
    let line = id_of("fg-side", &format!("{}/onedrive", Section::Cloud.key()));
    assert_eq!(said(&mut visual, line.clone()), "OneDrive, Not signed in");
    click(&mut visual, line.clone());
    assert_eq!(starts(&asked), ["start OneDrive, false"]);
    assert_eq!(shown(&mut visual), "C:\\Users", "there is no folder to go to");
    // Whoever closed its window can press again.
    for _ in 0..4 {
        visual.executor().advance_clock(Duration::from_secs(1));
        frame(&mut visual);
    }
    click(&mut visual, line);
    assert_eq!(starts(&asked).len(), 2);
}

#[gpui_kit::test]
fn why_onedrive_doesnt_start_is_said(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _, _) = with_clouds(cx, vec![one_drive(true)], Some("it is gone"));
    let line = row(Section::Cloud, "C:\\OneDrive");
    let at = glint::by_id(&mut visual, line.clone()).bounds().center();
    right_click(&mut visual, at);
    choose(&mut visual, "Start OneDrive");
    frame(&mut visual);
    assert_eq!(glint::notices(&mut visual), 1);
    assert_eq!(said(&mut visual, line), "OneDrive, Off", "it can be tried again");
}

/// Goes to `path` in the first pane.
fn go(visual: &mut VisualTestContext, path: &str) {
    let place = Location::parse(path);
    on_explorer(visual, move |e, cx| {
        e.navigate(place, explorer::NavOptions::default(), cx);
    });
    frame(visual);
}

fn signed_out() -> CloudFolder {
    CloudFolder {
        path: None,
        ..one_drive(true)
    }
}

fn work(off: bool) -> CloudFolder {
    CloudFolder {
        name: "OneDrive - Work".into(),
        path: Some("C:\\OneDrive - Work".into()),
        off,
    }
}

#[gpui_kit::test]
fn an_account_that_is_missing_and_one_that_is_off_dont_wait_for_each_other(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, asked, _) = with_clouds(cx, vec![signed_out(), work(true)], None);
    let missing = id_of("fg-side", &format!("{}/onedrive", Section::Cloud.key()));
    go(&mut visual, "C:\\OneDrive - Work");
    click(&mut visual, ("fg-cloud-start", 0_usize).into());
    assert_eq!(
        said(&mut visual, missing.clone()),
        "OneDrive, Not signed in",
        "it isn't started for that"
    );
    // Whoever wants to sign in is asked to, though the other account starts without a word.
    click(&mut visual, missing.clone());
    assert_eq!(starts(&asked), ["start OneDrive, true", "start OneDrive, false"]);
    visual.executor().advance_clock(Duration::from_secs(1));
    frame(&mut visual);
    let runs = row(Section::Cloud, "C:\\OneDrive - Work");
    assert_eq!(said(&mut visual, runs), "OneDrive - Work");
    assert_eq!(said(&mut visual, missing), "OneDrive, Starting…");
    // The one that came up isn't waited for any more, and so nothing is said of it.
    for _ in 0..32 {
        visual.executor().advance_clock(Duration::from_secs(1));
        frame(&mut visual);
    }
    assert_eq!(glint::notices(&mut visual), 0);
}

#[gpui_kit::test]
fn a_onedrive_started_elsewhere_is_seen_without_leaving_the_window(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, asked, folders) = with_clouds(cx, vec![one_drive(true)], None);
    go(&mut visual, "C:\\OneDrive");
    let bar: ElementId = ("fg-cloud-bar", 0_usize).into();
    assert!(there(&mut visual, bar.clone()));
    folders.borrow_mut()[0].off = false;
    // A file that is only online asks how it is now, whatever was seen last.
    let ask = |visual: &mut VisualTestContext| {
        let asking = visual.update(|_, cx| {
            let is_off = *cx.global::<explorer::CloudIsOff>();
            (is_off.0)(std::path::Path::new("C:\\OneDrive\\a.txt"), cx)
        });
        asking.map(|asking| visual.foreground_executor().block_test(asking))
    };
    assert_eq!(ask(&mut visual), Some(false));
    assert_eq!(ask(&mut visual), None, "that is known now");
    folders.borrow_mut()[0].off = true;
    visual.update(|_, cx| crate::clouds::read(cx));
    frame(&mut visual);
    assert!(there(&mut visual, bar.clone()));
    assert_eq!(ask(&mut visual), Some(true));
    folders.borrow_mut()[0].off = false;
    visual.executor().advance_clock(Duration::from_secs(6));
    frame(&mut visual);
    assert!(!there(&mut visual, bar));
    assert_eq!(starts(&asked), [] as [&str; 0]);
}

#[gpui_kit::test]
fn a_onedrive_that_doesnt_connect_is_waited_for_half_a_minute(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, asked, folders) = with_clouds(cx, vec![one_drive(true)], None);
    let line = row(Section::Cloud, "C:\\OneDrive");
    go(&mut visual, "C:\\OneDrive");
    click(&mut visual, ("fg-cloud-start", 0_usize).into());
    folders.borrow_mut()[0].off = true;
    // Asked for from elsewhere, it isn't started a second time.
    visual.update(|_, cx| crate::clouds::start(crate::clouds::Account::SignedIn, cx));
    let mut pass = |seconds: u32| {
        for _ in 0..seconds {
            visual.executor().advance_clock(Duration::from_secs(1));
            frame(&mut visual);
        }
        (said(&mut visual, line.clone()), glint::notices(&mut visual))
    };
    assert_eq!(pass(28), ("OneDrive, Starting…".into(), 0));
    assert_eq!(pass(4), ("OneDrive, Off".into(), 1));
    assert_eq!(starts(&asked), ["start OneDrive, true"]);
}

#[gpui_kit::test]
fn the_bar_is_there_with_the_section_hidden(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _, folders) = with_clouds(cx, vec![one_drive(false)], None);
    visual.update(|_, cx| {
        choices::change(cx, |choices| {
            choices.hidden_sections.insert(Section::Cloud.key().into());
        });
    });
    frame(&mut visual);
    folders.borrow_mut()[0].off = true;
    // Any other setting has everything read again.
    visual.update(|_, cx| choices::change(cx, |choices| choices.git = !choices.git));
    frame(&mut visual);
    go(&mut visual, "C:\\OneDrive");
    assert!(there(&mut visual, ("fg-cloud-bar", 0_usize).into()));
}

/// The id of the row of a group, or of the folder `inside` it.
fn in_group(name: &str, inside: Option<&str>) -> ElementId {
    let group = format!("{}/folders:{name}", Section::Pinned.key());
    let key = inside.map_or_else(
        || group.clone(),
        |path| format!("{group}/{}", Location::parse(path).fold_key()),
    );
    id_of("fg-side", &key)
}

/// The folders of the tabs, in their order.
fn tabs(visual: &mut VisualTestContext) -> Vec<String> {
    visual.update(|_, cx| {
        let explorer = explorer(cx).read(cx);
        let tabs = explorer.panes()[explorer.active_pane()].tabs.iter();
        tabs.filter_map(|id| Some(explorer.tab(*id)?.location.text().into_owned()))
            .collect()
    })
}

#[gpui_kit::test]
fn pinned_folders_in_a_group_fold_and_open_all_at_once(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, asked) = pinning(cx);
    let windows = || vec![Location::parse("C:\\Windows")];
    visual.update(|window, cx| {
        crate::pin_groups::add("Work", vec![Location::parse("C:\\Users")], window, cx);
        crate::pin_groups::add("Work", windows(), window, cx);
    });
    frame(&mut visual);
    let done: Vec<String> = asked.borrow().iter().filter(|one| one.contains(' ')).cloned().collect();
    assert_eq!(done, ["pin C:\\Windows"], "the other one was pinned already");
    assert!(there(&mut visual, in_group("Work", None)));
    assert!(
        !there(&mut visual, row(Section::Pinned, "C:\\Users")),
        "it is in the group"
    );
    assert!(there(&mut visual, in_group("Work", Some("C:\\Users"))));
    let before = tabs(&mut visual);
    right_click_on(&mut visual, in_group("Work", None));
    choose(&mut visual, "Open all in tabs");
    let after = tabs(&mut visual);
    assert_eq!(
        after[before.len()..],
        ["C:\\Users".to_string(), "C:\\Windows".to_string()]
    );
    click(&mut visual, in_group("Work", None));
    assert!(!there(&mut visual, in_group("Work", Some("C:\\Users"))), "it is folded");
    assert!(
        visual.update(|_, cx| choices::choices(cx).pin_groups[0].folded),
        "for good"
    );
    // Unpinned, a folder is in no group any more, and one without folders is gone.
    visual.update(|window, cx| {
        crate::pins::set(vec![Location::parse("C:\\Users")], false, window, cx);
        crate::pins::set(windows(), false, window, cx);
    });
    frame(&mut visual);
    assert!(!there(&mut visual, in_group("Work", None)));
    visual.update(|_, cx| assert_eq!(choices::choices(cx).pin_groups.first(), None));
}

fn right_click_on(visual: &mut VisualTestContext, id: ElementId) {
    let at = glint::by_id(visual, id).bounds().center();
    right_click(visual, at);
}

#[gpui_kit::test]
fn a_group_is_named_renamed_and_taken_apart(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = pinning(cx);
    let names = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| {
            let groups = &choices::choices(cx).pin_groups;
            groups.iter().map(|group| group.name.clone()).collect::<Vec<_>>()
        })
    };
    let called = |visual: &mut VisualTestContext, name: &str| {
        visual.simulate_input(name);
        glint::press(visual, "enter");
        frame(visual);
    };
    visual.update(|window, cx| crate::pin_groups::ask_new(vec![Location::parse("C:\\Users")], window, cx));
    frame(&mut visual);
    called(&mut visual, "Work");
    assert_eq!(names(&mut visual), ["Work"]);
    visual.update(|window, cx| crate::pin_groups::add("Home", vec![Location::parse("C:\\Windows")], window, cx));
    frame(&mut visual);
    right_click_on(&mut visual, in_group("Home", None));
    choose(&mut visual, "Rename group…");
    called(&mut visual, "work");
    assert!(there(&mut visual, "fg-group-taken".into()), "there is one called so");
    glint::press(&mut visual, "ctrl-a");
    called(&mut visual, "Garden");
    assert_eq!(names(&mut visual), ["Work", "Garden"]);
    right_click_on(&mut visual, in_group("Garden", None));
    choose(&mut visual, "Move up");
    assert_eq!(names(&mut visual), ["Garden", "Work"]);
    right_click_on(&mut visual, in_group("Garden", None));
    choose(&mut visual, "Ungroup");
    assert_eq!(names(&mut visual), ["Work"]);
    assert!(
        there(&mut visual, row(Section::Pinned, "C:\\Windows")),
        "it stays pinned"
    );
}

#[gpui_kit::test]
fn a_group_follows_a_folder_that_is_renamed(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = pinning(cx);
    visual.update(|window, cx| {
        crate::pin_groups::add("Work", vec![Location::parse("C:\\Users")], window, cx);
        let moves: Moves = [("C:\\Users", "C:\\People")].into_iter().collect();
        let also = cx.global::<persistence::FollowsToo>().0;
        also(&moves, cx);
        let folders = &choices::choices(cx).pin_groups[0].folders;
        assert_eq!(folders, &["C:\\People"]);
    });
}

/// The first window hears later than another one that a folder is pinned again.
#[gpui_kit::test]
fn a_later_window_goes_by_the_pins_it_shows(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = pinning(cx);
    let _secondary = secondary::as_secondary(secondary::window_on("C:\\x"));
    visual.update(|window, cx| {
        let [users, windows] = ["C:\\Users", "C:\\Windows"].map(Location::parse);
        crate::pin_groups::change(cx, |groups| {
            crate::pin_groups::put(groups, "Work", std::slice::from_ref(&users));
        });
        persistence::update_app(cx, |app| app.pinned.clear());
        crate::pins::seen(&[users.clone(), windows.clone()], cx);
        assert_eq!(crate::pin_groups::places("Work", cx), std::slice::from_ref(&users));
        crate::pin_groups::add("Work", vec![windows], window, cx);
        assert_eq!(choices::choices(cx).pin_groups[0].folders, ["C:\\Users", "C:\\Windows"]);
    });
}

#[gpui_kit::test]
fn a_group_whose_folders_were_unpinned_elsewhere_is_in_nobodys_way(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = pinning(cx);
    visual.update(|_, cx| {
        crate::pin_groups::change(cx, |groups| {
            crate::pin_groups::put(groups, "Work", &[Location::parse("D:\\gone")]);
            crate::pin_groups::put(
                groups,
                "Home",
                &[Location::parse("C:\\Users"), Location::parse("D:\\gone too")],
            );
        });
        let shown: Vec<_> = crate::pin_groups::shown(cx)
            .iter()
            .map(|group| group.name.clone())
            .collect();
        assert_eq!(shown, ["Home"]);
        assert_eq!(
            crate::pin_groups::places("Home", cx),
            [Location::parse("C:\\Users")],
            "what isn't pinned doesn't open with the others"
        );
        assert!(!crate::pin_groups::can_step("Home", true, cx));
    });
    frame(&mut visual);
    assert!(!there(&mut visual, in_group("Work", None)));
    visual.update(|window, cx| {
        crate::pin_groups::add("work", vec![Location::parse("C:\\Users")], window, cx);
        let groups = &choices::choices(cx).pin_groups;
        assert_eq!(groups.len(), 2, "{groups:?}");
        assert_eq!(
            groups[1].folders,
            ["C:\\Users"],
            "a new one, without the folder nobody saw"
        );
    });
}

#[gpui_kit::test]
fn a_folder_dropped_on_a_group_is_pinned_there(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, asked) = pinning(cx);
    visual.update(|window, cx| {
        crate::pin_groups::add("Work", vec![Location::parse("C:\\Users")], window, cx);
    });
    frame(&mut visual);
    let at = glint::by_id(&mut visual, in_group("Work", None)).bounds().center();
    let (x, y) = (f32::from(at.x), f32::from(at.y));
    // Whether it is a folder is asked of the disk, which has this one.
    let paths = vec![PathBuf::from("C:\\Windows")];
    let answers = DropAnswers::default();
    let mut send = |event: DropEvent| {
        visual.update(|window, cx| glint_views::drops::dispatch(event, &answers, window, cx));
        frame(&mut visual);
    };
    send(DropEvent::Enter {
        paths: paths.clone(),
        x,
        y,
    });
    send(DropEvent::Over { x, y });
    assert!(matches!(answers.get(), Answer::Accept(_)));
    send(DropEvent::Drop {
        paths,
        x,
        y,
        drag: glint::plain_drag(),
    });
    assert!(asked.borrow().contains(&"pin C:\\Windows".to_string()));
    visual.update(|_, cx| {
        let folders = &choices::choices(cx).pin_groups[0].folders;
        assert_eq!(folders, &["C:\\Users", "C:\\Windows"]);
    });
}
