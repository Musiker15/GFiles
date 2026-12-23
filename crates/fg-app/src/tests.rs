//! The command line, and that the measured run turns the wheel over the files. The window has its tests in `fg_shell`.

use crate::app::{self, Launched, Measured};
use glint_explorer::explorer::fake::{FakeDisk, file};
use glint_explorer::explorer::{self, NavOptions};
use glint_explorer::platform::launch::{Request, Startup};
use glint_kit::kit::prelude::AppContext as _;
use glint_model::location::Location;
use glint_views::components::file_list::FileList;
use glint_views::testing;
use gpui_kit::{Modifiers, TestAppContext, VisualTestContext};

/// A window with Glint's list on `path` of `disk`.
fn open(cx: &mut TestAppContext, disk: &FakeDisk, path: &str) -> VisualTestContext {
    cx.update(testing::init);
    cx.update(|cx| explorer::init_with(cx, disk.source()));
    let explorer = cx.update(|cx| explorer::explorer(cx));
    let task = explorer.update(cx, |e, cx| {
        e.navigate_task(Location::parse(path), NavOptions::default(), cx)
    });
    cx.foreground_executor().block_test(task);
    let (mut visual, _list) = testing::open_window(cx, |window, cx| cx.new(|cx| FileList::new(0, window, cx)));
    frame(&mut visual);
    visual
}

fn frame(visual: &mut VisualTestContext) {
    visual.run_until_parked();
    visual.update(gpui_kit::test::TestWindowExt::render_frame);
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
    let turns: Vec<f32> = crate::bench::turns(crate::bench::NOTCHES).collect();
    assert_eq!(turns.len(), crate::bench::NOTCHES + crate::bench::NOTCHES / 2);
    let (down, up) = turns.split_at(crate::bench::NOTCHES);
    for &lines in down {
        visual.update(|window, cx| crate::bench::wheel(window, cx, lines, Modifiers::default()));
        frame(&mut visual);
    }
    let deepest = first_drawn(&mut visual).unwrap_or_default();
    assert!(deepest > 200, "the list went down to row {deepest}");
    for &lines in up {
        visual.update(|window, cx| crate::bench::wheel(window, cx, lines, Modifiers::default()));
        frame(&mut visual);
    }
    let back = first_drawn(&mut visual).unwrap_or_default();
    assert!(
        back > 0 && back < deepest,
        "the list came back to row {back} from {deepest}"
    );
}

fn args(list: &[&str]) -> Vec<std::ffi::OsString> {
    list.iter().map(std::ffi::OsString::from).collect()
}

/// What a start with `list` comes to where no copy runs: `begin` hands back an empty request.
fn launched(list: &[&str], measuring: bool) -> Launched {
    app::launched(args(list), measuring, || Startup::Run(Request::default())).unwrap()
}

/// What a measured start does, which must not ask whether another copy runs.
fn measured(list: &[&str], measuring: bool) -> Measured {
    match app::launched(args(list), measuring, || panic!("it asked for a running copy")) {
        Ok(Launched::Measured(measured)) => measured,
        other => panic!("not measured: {other:?}"),
    }
}

#[test]
fn a_measured_start_never_asks_for_a_running_copy() {
    let (folder, scroll) = (Some(Location::parse("D:\\b")), true);
    assert_eq!(
        measured(&["--bench-scroll", "D:\\b"], false),
        Measured {
            folder: folder.clone(),
            scroll
        }
    );
    // Its start or its frames are measured from outside.
    assert_eq!(measured(&["D:\\b"], true), Measured { folder, scroll: false });
    // Last time's tabs.
    assert_eq!(measured(&[], true), Measured::default());
}

#[test]
fn the_measured_run_needs_its_folder() {
    assert!(app::launched(args(&["--bench-scroll"]), false, || Startup::Exit).is_err());
}

#[test]
fn any_other_start_asks_for_a_running_copy() {
    assert_eq!(launched(&["C:\\x"], false), Launched::Run(Request::default()));
    let handed_over = app::launched(args(&["C:\\x"]), false, || Startup::Exit);
    assert_eq!(handed_over, Ok(Launched::Exit));
    assert_eq!(app::run(Launched::Exit, false), 0, "nothing opens");
}

#[test]
fn only_the_whole_command_removes_the_integration() {
    assert!(app::removes_integration(args(&["--remove-integration"])));
    assert!(!app::removes_integration(args(&["--remove-integration", "C:\\x"])));
    assert!(!app::removes_integration(args(&["C:\\x"])));
    assert!(!app::removes_integration(args(&[])));
}

/// `GFiles "C:\"` reaches the app as `C:"`: Windows takes `\"` for a quote in the name.
#[test]
fn a_drive_given_in_quotes_is_its_root() {
    assert_eq!(measured(&["C:\""], true).folder, Some(Location::parse("C:\\")));
    assert_eq!(
        measured(&["\"D:\\Work\""], true).folder,
        Some(Location::parse("D:\\Work"))
    );
}
