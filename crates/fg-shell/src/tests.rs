//! The window on a fake disk: Files' regions where Files has them, the home page and the list, Glint's keys, the
//! status line, notices, what is kept, folders that can't be shown, long paths, the mirror.

use crate::window::{FilesWindow, Parts};
use fg_views::home::HomePage;
use fg_views::nav_toolbar::NavToolbar;
use fg_views::sidebar::FilesSidebar;
use fg_views::sources::{CloudFolder, Sources};
use glint_explorer::explorer::fake::{FakeDisk, file, folder};
use glint_explorer::explorer::{self, Explorer, ExplorerEvent, Fut, LaunchTarget, NavOptions, Notice};
use glint_explorer::persistence;
use glint_kit::kit::prelude::*;
use glint_model::entries::FileEntry;
use glint_model::location::Location;
use glint_model::store::AppState;
use glint_views::components::address_bar::AddressBar;
use glint_views::testing;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::rc::Rc;

/// Nothing pinned, no cloud, nothing recent.
struct NoSources;

impl Sources for NoSources {
    fn pinned(&self) -> Fut<Vec<Location>> {
        Box::pin(std::future::ready(Vec::new()))
    }
    fn cloud(&self) -> Fut<Vec<CloudFolder>> {
        Box::pin(std::future::ready(Vec::new()))
    }
    fn folders(&self, _: &Location, _: bool) -> Fut<Option<Vec<(String, Location)>>> {
        Box::pin(std::future::ready(None))
    }
    fn recent(&self) -> Fut<Vec<FileEntry>> {
        Box::pin(std::future::ready(Vec::new()))
    }
}

fn open_in(cx: &mut TestAppContext, disk: &FakeDisk, path: &str, rtl: bool) -> VisualTestContext {
    cx.update(testing::init);
    // After the kit's start, which sets left to right whatever Windows speaks.
    testing::set_rtl(rtl);
    cx.update(|cx| {
        persistence::init_with(cx, AppState::default());
        explorer::init_with(cx, disk.source());
        fg_theme::init(cx);
        glint_kit::actions::init(cx);
        crate::look_like_files(cx);
    });
    // As `crate::open` asks for the first folder.
    let target = LaunchTarget {
        path: Location::parse(path),
        select: None,
    };
    let task = cx.update(|cx| explorer::explorer(cx).update(cx, |e, cx| e.init_explorer(vec![target], cx)));
    cx.foreground_executor().block_test(task);
    let source = disk.source();
    let (mut visual, _) = testing::open_window(cx, |window, cx| {
        let address = cx.new(|cx| AddressBar::with_source(source, window, cx));
        let parts = Parts {
            nav: cx.new(|cx| NavToolbar::with_address(address, cx)),
            sidebar: cx.new(|cx| FilesSidebar::with_sources(Rc::new(NoSources), window, cx)),
            home: cx.new(|cx| HomePage::with_sources(Rc::new(NoSources), window, cx)),
        };
        cx.new(|cx| FilesWindow::with_parts(parts, window, cx))
    });
    visual.update(|window, _| window.activate_window());
    frame(&mut visual);
    visual
}

fn open(cx: &mut TestAppContext, disk: &FakeDisk, path: &str) -> VisualTestContext {
    open_in(cx, disk, path, false)
}

fn frame(visual: &mut VisualTestContext) {
    visual.run_until_parked();
    visual.update(TestWindowExt::render_frame);
}

fn press(visual: &mut VisualTestContext, key: &str) {
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.press(key, cx);
    });
    frame(visual);
}

fn read<T>(visual: &mut VisualTestContext, what: impl FnOnce(&Explorer) -> T) -> T {
    visual.update(|_, cx| what(explorer::explorer(cx).read(cx)))
}

fn shown(visual: &mut VisualTestContext) -> String {
    read(visual, |e| e.current_location().text().into_owned())
}

/// `C:\x` with a folder and two files.
fn disk() -> FakeDisk {
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\x",
        vec![
            folder("C:\\x", "docs"),
            file("C:\\x", "alpha.txt", 1024, 0),
            file("C:\\x", "beta.md", 2048, 0),
        ],
    );
    disk.folder("C:\\x\\docs", vec![]);
    disk
}

#[gpui_kit::test]
fn the_window_has_files_regions_where_files_has_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let [tabs, nav, side, commands, page, status] = [
        "fg-tabs",
        "fg-nav",
        "fg-sidebar",
        "fg-command-bar",
        "fg-page",
        "fg-status",
    ]
    .map(|id| testing::bounds_of(&mut visual, id));
    assert!(
        tabs.bottom() <= nav.top() && nav.bottom() <= side.top(),
        "{tabs:?} {nav:?} {side:?}"
    );
    assert_eq!(
        commands.top(),
        side.top(),
        "the command bar starts beside the sidebar's top"
    );
    assert!(side.right() <= commands.left() && commands.bottom() <= page.top());
    assert!(
        status.bottom() <= page.bottom() && status.top() > page.center().y,
        "at the card's foot"
    );
}

#[gpui_kit::test]
fn a_this_pc_tab_shows_the_home_page_and_a_folder_tab_the_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "");
    assert!(testing::has_id(&mut visual, "fg-home"));
    assert!(
        !testing::has_id(&mut visual, "fg-command-bar"),
        "no commands where there are no files"
    );
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            e.navigate(Location::parse("C:\\x"), NavOptions::default(), cx);
        });
    });
    frame(&mut visual);
    assert!(!testing::has_id(&mut visual, "fg-home"));
    assert_eq!(
        testing::by_id(&mut visual, ("file-row", 0usize)).role(),
        Some(Role::ListBoxOption)
    );
}

#[gpui_kit::test]
fn ctrl_t_opens_the_home_page_in_a_tab_and_ctrl_w_closes_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "ctrl-t");
    assert_eq!(read(&mut visual, |e| e.tabs().count()), 2);
    assert!(testing::has_id(&mut visual, "fg-home"));
    press(&mut visual, "ctrl-w");
    assert_eq!(read(&mut visual, |e| e.tabs().count()), 1);
    assert_eq!(shown(&mut visual), "C:\\x");
}

#[gpui_kit::test]
fn alt_left_goes_back_and_enter_opens_a_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "home");
    press(&mut visual, "enter");
    assert_eq!(shown(&mut visual), "C:\\x\\docs");
    press(&mut visual, "alt-left");
    assert_eq!(shown(&mut visual), "C:\\x");
}

#[gpui_kit::test]
fn f2_starts_renaming_what_is_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "end");
    press(&mut visual, "f2");
    assert!(read(&mut visual, |e| e
        .active_tab()
        .is_some_and(|tab| tab.renaming.is_some())));
}

#[gpui_kit::test]
fn ctrl_c_and_the_command_bars_button_copy_the_selection(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for by_key in [true, false] {
        let disk = disk();
        let mut visual = open(cx, &disk, "C:\\x");
        press(&mut visual, "end");
        if by_key {
            press(&mut visual, "ctrl-c");
        } else {
            visual.update(|window, cx| window.click("fg-copy", cx));
            frame(&mut visual);
        }
        let held = disk.clipboard().map(|held| held.paths);
        assert_eq!(held, Some(vec!["C:\\x\\beta.md".into()]), "by key: {by_key}");
    }
}

#[gpui_kit::test]
fn the_status_line_counts_the_items_and_sizes_the_selection(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let said = |visual: &mut VisualTestContext| {
        testing::by_id(visual, "fg-status")
            .label()
            .unwrap_or_default()
            .to_string()
    };
    assert_eq!(said(&mut visual), "3 items");
    press(&mut visual, "end");
    press(&mut visual, "shift-up");
    let selected = said(&mut visual);
    assert!(selected.starts_with("3 items, 2 items selected, 3"), "{selected}");
    // With a folder among them there is no size to say.
    press(&mut visual, "ctrl-a");
    assert_eq!(said(&mut visual), "3 items, 3 items selected");
}

#[gpui_kit::test]
fn a_notice_from_the_explorer_shows_in_the_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    assert_eq!(testing::notices(&mut visual), 0);
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |_, cx| {
            cx.emit(ExplorerEvent::Notice(Notice::Message("Hello".into())));
        });
    });
    frame(&mut visual);
    assert_eq!(testing::notices(&mut visual), 1);
}

/// What the explorer remembers is saved: the next start's session, the visits.
#[gpui_kit::test]
fn the_window_saves_what_the_explorer_remembers(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "home");
    press(&mut visual, "enter");
    let (kept, saved) = visual.update(|_, cx| {
        let kept = explorer::explorer(cx).read(cx).memory().app().last_folder.clone();
        (kept, persistence::app(cx).map(|app| app.last_folder.clone()))
    });
    assert_eq!(Some(kept), saved);
    assert!(format!("{saved:?}").contains("docs"), "{saved:?}");
}

/// Started on a folder that is gone: the nearest parent that is there, or the home page without one.
#[gpui_kit::test]
fn a_missing_start_folder_opens_the_nearest_parent_or_the_home_page(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x\\gone\\deeper");
    assert_eq!(shown(&mut visual), "C:\\x");
    assert!(testing::has_id(&mut visual, ("file-row", 0usize)));
    let mut visual = open(cx, &FakeDisk::new(), "D:\\nothing");
    assert!(testing::has_id(&mut visual, "fg-home"));
}

/// Asked for from the window, a missing folder is said, and what was shown stays.
#[gpui_kit::test]
fn a_missing_folder_is_said_and_leaves_the_files_where_they_are(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            e.navigate(Location::parse("C:\\does-not-exist"), NavOptions::default(), cx);
        });
    });
    frame(&mut visual);
    assert_eq!(testing::notices(&mut visual), 1);
    assert_eq!(shown(&mut visual), "C:\\x");
}

/// A folder Windows keeps closed (`C:\System Volume Information`): Glint's "no access" view, no rows, no panic.
#[gpui_kit::test]
fn a_folder_without_access_shows_glints_no_access_view(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let closed = "C:\\System Volume Information";
    disk.folder(closed, vec![file(closed, "x.dat", 1, 0)]);
    disk.deny(closed);
    let mut visual = open(cx, &disk, closed);
    assert!(!testing::has_id(&mut visual, ("file-row", 0usize)));
    assert!(testing::has_id(&mut visual, "file-list-no-access"));
}

#[gpui_kit::test]
fn an_arabic_long_path_lists_its_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut path = String::from("C:\\مجلد");
    while path.chars().count() <= 260 {
        path.push_str("\\مستندات طويلة جدا");
    }
    let disk = FakeDisk::new();
    disk.folder(&path, vec![file(&path, "تقرير.txt", 10, 0)]);
    let mut visual = open(cx, &disk, &path);
    assert!(testing::has_id(&mut visual, ("file-row", 0usize)));
}

#[gpui_kit::test]
fn the_window_mirrors_for_right_to_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open_in(cx, &disk(), "C:\\x", true);
    let side = testing::bounds_of(&mut visual, "fg-sidebar");
    let page = testing::bounds_of(&mut visual, "fg-page");
    testing::set_rtl(false);
    assert!(side.left() >= page.right(), "sidebar {side:?}, page {page:?}");
}

#[gpui_kit::test]
fn the_toolbars_switch_hides_the_sidebar_and_shows_it_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    for there in [false, true] {
        visual.update(|window, cx| window.click("fg-nav-sidebar", cx));
        frame(&mut visual);
        assert_eq!(testing::has_id(&mut visual, "fg-sidebar"), there);
    }
}
