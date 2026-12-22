//! The command line, and that the measured run turns the wheel over the files. The window has its tests in `fg_shell`.

use glint_explorer::explorer::fake::{FakeDisk, file};
use glint_explorer::explorer::{self, NavOptions};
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

#[test]
fn a_folder_argument_is_where_the_app_opens() {
    assert_eq!(
        crate::app::start_args(args(&["C:\\x"])),
        Ok((crate::app::Mode::Show, Some("C:\\x".into())))
    );
    assert_eq!(crate::app::start_args(args(&[])), Ok((crate::app::Mode::Show, None)));
}

/// `GFiles "C:\"` reaches the app as `C:"`: Windows takes `\"` for a quote in the name.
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

/// Two processes that each keep the saved state would write over each other: only the first one keeps it.
#[test]
fn a_second_start_beside_the_first_is_a_secondary_window() {
    let name = format!("GFilesTest{}", std::process::id());
    let start = Location::parse("C:\\x");
    let (first, second) = crate::app::first_or_second(&name, &start);
    assert!(first.is_some() && second.is_none());
    let (none, second) = crate::app::first_or_second(&name, &start);
    assert!(none.is_none());
    assert_eq!(second.map(|window| window.folder), Some(start.clone()));
    drop(first);
    let (again, second) = crate::app::first_or_second(&name, &start);
    assert!(again.is_some() && second.is_none(), "the name is free again");
}
