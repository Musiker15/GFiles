//! Headless tests of the shell on a fake disk: the folder shows in the content area, the regions are named, a
//! folder that can't be read says so, a long Arabic path lists, and the shell mirrors for right to left.

use crate::shell::Shell;
use glint_explorer::explorer::fake::{FakeDisk, file};
use glint_explorer::explorer::{self, NavOptions};
use glint_kit::kit::prelude::{AppContext as _, Role};
use glint_model::location::Location;
use glint_views::testing;
use gpui_kit::{TestAppContext, VisualTestContext};

/// A window with the shell, its list on `path` of `disk`.
fn open(cx: &mut TestAppContext, disk: &FakeDisk, path: &str) -> VisualTestContext {
    open_in(cx, disk, path, false)
}

/// [`open`], the interface mirrored for right to left when `rtl`.
fn open_in(cx: &mut TestAppContext, disk: &FakeDisk, path: &str, rtl: bool) -> VisualTestContext {
    cx.update(testing::init);
    // After the kit's start, which sets left to right whatever Windows speaks.
    testing::set_rtl(rtl);
    cx.update(|cx| explorer::init_with(cx, disk.source()));
    cx.update(fg_theme::init);
    let explorer = cx.update(|cx| explorer::explorer(cx));
    let task = explorer.update(cx, |e, cx| {
        e.navigate_task(Location::parse(path), NavOptions::default(), cx)
    });
    cx.foreground_executor().block_test(task);
    let (mut visual, _shell) = testing::open_window(cx, |window, cx| cx.new(|cx| Shell::new(window, cx)));
    visual.update(|window, _| window.activate_window());
    frame(&mut visual);
    visual
}

fn frame(visual: &mut VisualTestContext) {
    visual.run_until_parked();
    visual.update(gpui_kit::test::TestWindowExt::render_frame);
}

/// `C:\x` with three files.
fn three_files() -> FakeDisk {
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\x",
        vec![
            file("C:\\x", "alpha.txt", 100, 0),
            file("C:\\x", "beta.md", 3000, 0),
            file("C:\\x", "gamma.png", 20_000, 0),
        ],
    );
    disk
}

#[gpui_kit::test]
fn the_shell_shows_the_folder_in_its_content_area(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &three_files(), "C:\\x");
    let row = testing::by_id(&mut visual, ("file-row", 0usize));
    assert_eq!(row.role(), Some(Role::ListBoxOption));
    assert!(testing::has_id(&mut visual, ("file-row", 2usize)));
}

#[gpui_kit::test]
fn the_shell_names_its_regions(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &three_files(), "C:\\x");
    for (id, role) in [
        ("fg-tabs", Role::TabList),
        ("fg-toolbar", Role::Toolbar),
        ("fg-sidebar", Role::Navigation),
        ("fg-status", Role::Status),
    ] {
        let region = testing::by_id(&mut visual, id);
        assert_eq!(region.role(), Some(role), "{id}");
        assert!(region.label().is_some_and(|label| !label.is_empty()), "{id} has a name");
    }
}

#[gpui_kit::test]
fn a_missing_folder_shows_a_notice_and_no_rows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &FakeDisk::new(), "C:\\does-not-exist");
    assert!(!testing::has_id(&mut visual, ("file-row", 0usize)));
    assert_eq!(
        testing::role_of(&mut visual, "Can't open this folder"),
        Some(Role::Alert)
    );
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
fn the_shell_mirrors_for_right_to_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open_in(cx, &three_files(), "C:\\x", true);
    let sidebar = testing::bounds_of(&mut visual, "fg-sidebar");
    let content = testing::bounds_of(&mut visual, "fg-content");
    testing::set_rtl(false);
    assert!(
        sidebar.origin.x > content.origin.x,
        "sidebar {sidebar:?}, content {content:?}"
    );
}

/// The measured scroll turns the wheel over the files as Glint's measured run does (120 notches down, 60 back up),
/// and the list follows: far down after the turns down, back toward the top after the turns up.
#[gpui_kit::test]
fn bench_scroll_reaches_far_down_and_comes_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let names: Vec<String> = (0..10_000).map(|i| format!("file {i:05}.txt")).collect();
    disk.folder(
        "C:\\many",
        names.iter().map(|name| file("C:\\many", name, 1, 0)).collect(),
    );
    let mut visual = open(cx, &disk, "C:\\many");
    let first_drawn =
        |visual: &mut VisualTestContext| (0..10_000usize).find(|&row| testing::has_id(visual, ("file-row", row)));
    assert_eq!(first_drawn(&mut visual), Some(0));
    let turns: Vec<f32> = crate::bench::turns().collect();
    assert_eq!(turns.len(), crate::bench::NOTCHES + crate::bench::NOTCHES / 2);
    let (down, up) = turns.split_at(crate::bench::NOTCHES);
    for &lines in down {
        visual.update(|window, cx| crate::bench::wheel(window, cx, lines));
        frame(&mut visual);
    }
    let deepest = first_drawn(&mut visual).unwrap_or_default();
    assert!(deepest > 200, "the list went down to row {deepest}");
    for &lines in up {
        visual.update(|window, cx| crate::bench::wheel(window, cx, lines));
        frame(&mut visual);
    }
    let back = first_drawn(&mut visual).unwrap_or_default();
    assert!(
        back > 0 && back < deepest,
        "the list came back to row {back} from {deepest}"
    );
}

/// A folder Windows keeps closed (`C:\System Volume Information`): Glint's "no access" view, no rows, no panic.
#[gpui_kit::test]
fn a_folder_without_access_shows_glints_no_access_view(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\System Volume Information",
        vec![file("C:\\System Volume Information", "x.dat", 1, 0)],
    );
    disk.deny("C:\\System Volume Information");
    let mut visual = open(cx, &disk, "C:\\System Volume Information");
    assert!(!testing::has_id(&mut visual, ("file-row", 0usize)));
    assert!(testing::has_id(&mut visual, "file-list-no-access"));
}

fn args(list: &[&str]) -> Vec<std::ffi::OsString> {
    list.iter().map(std::ffi::OsString::from).collect()
}

#[test]
fn a_folder_argument_is_where_the_app_opens() {
    assert_eq!(
        crate::app::start_args(args(&["C:\\x"])),
        Ok((crate::app::Mode::Show, Some("C:\\x".into())))
    );
    assert_eq!(crate::app::start_args(args(&[])), Ok((crate::app::Mode::Show, None)));
}

/// `fg-app "C:\"` reaches the app as `C:"`: Windows takes `\"` for a quote in the name.
#[test]
fn a_drive_given_in_quotes_is_its_root() {
    assert_eq!(
        crate::app::start_args(args(&["C:\""])),
        Ok((crate::app::Mode::Show, Some("C:\\".into())))
    );
    assert_eq!(
        crate::app::start_args(args(&["\"D:\\Work\""])),
        Ok((crate::app::Mode::Show, Some("D:\\Work".into())))
    );
}

#[test]
fn the_measured_run_needs_its_folder() {
    assert_eq!(
        crate::app::start_args(args(&["--bench-scroll", "D:\\b"])),
        Ok((crate::app::Mode::BenchScroll, Some("D:\\b".into())))
    );
    assert!(crate::app::start_args(args(&["--bench-scroll"])).is_err());
}
