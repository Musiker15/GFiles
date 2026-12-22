//! What is kept of the window's look between runs: the sidebar, the toolbar, the rows' size.

use super::*;
use crate::look::{self, Look};
use fg_views::layout_menu::{row_size, set_row_size};
use fg_views::sidebar::{set_width, width};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A folder of the test's own, gone when it ends.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("fg-look-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self) -> PathBuf {
        self.0.join("gfiles.json")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The window, with its look read from `file`.
fn open_with(cx: &mut TestAppContext, file: &Path) -> VisualTestContext {
    let path = file.to_owned();
    LOOK.set(Some(path));
    open(cx, &disk(), "C:\\x")
}

fn wait(visual: &mut VisualTestContext, ms: u64) {
    visual.executor().advance_clock(Duration::from_millis(ms));
    frame(visual);
}

fn kept(file: &Path) -> Option<Look> {
    std::fs::read(file).ok().map(|bytes| look::parse(&bytes))
}

#[gpui_kit::test]
fn the_look_comes_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Dir::new("back");
    let mut visual = open_with(cx, &dir.file());
    visual.update(|_, cx| {
        set_width(cx, px(320.));
        set_row_size(cx, 4);
    });
    press(&mut visual, "ctrl-b");
    press(&mut visual, "ctrl-shift-b");
    wait(&mut visual, 600);
    let expected = Look {
        sidebar_width: 320.,
        sidebar_open: false,
        toolbar_shown: false,
        row_size: 4,
    };
    assert_eq!(kept(&dir.file()), Some(expected));

    // The next run.
    visual.update(|_, cx| {
        set_width(cx, px(200.));
        set_row_size(cx, 1);
    });
    LOOK.set(Some(dir.file()));
    let mut again = cx.add_empty_window().clone();
    again.update(|_, cx| {
        look::init_at(cx, Some(dir.file()));
        assert_eq!((width(cx), row_size(cx)), (px(320.), 4));
        assert_eq!(look::of_start(cx), expected);
    });
    LOOK.set(None);
}

#[gpui_kit::test]
fn a_damaged_file_gives_the_defaults(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Dir::new("damaged");
    std::fs::write(dir.file(), "{\"sidebar_width\": 3").unwrap();
    let mut visual = open_with(cx, &dir.file());
    assert!(testing::has_id(&mut visual, "fg-sidebar"));
    assert!(testing::has_id(&mut visual, "fg-command-bar"));
    visual.update(|_, cx| assert_eq!((width(cx), row_size(cx)), (px(255.), 2)));
    // One field that makes no sense doesn't take the others with it.
    let half = look::parse(br#"{"sidebar_width": "wide", "sidebar_open": false, "row_size": -3, "new": {}}"#);
    let expected = Look {
        sidebar_open: false,
        ..Look::default()
    };
    assert_eq!(half, expected);
}

#[gpui_kit::test]
fn values_out_of_range_are_clamped(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Dir::new("range");
    std::fs::write(dir.file(), r#"{"sidebar_width": 9000, "row_size": 77}"#).unwrap();
    let mut visual = open_with(cx, &dir.file());
    visual.update(|_, cx| {
        assert_eq!(row_size(cx), 5);
        let wide = width(cx);
        set_width(cx, px(9000.));
        assert_eq!(wide, width(cx), "as wide as it can be dragged");
        assert!(wide < px(1000.));
    });
}

#[gpui_kit::test]
fn a_secondary_window_never_writes_the_look(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _secondary = secondary::as_secondary(secondary::window_on("C:\\x"));
    let dir = Dir::new("secondary");
    let written = r#"{"sidebar_width": 300}"#;
    std::fs::write(dir.file(), written).unwrap();
    let mut visual = open_with(cx, &dir.file());
    visual.update(|_, cx| {
        assert_eq!(width(cx), px(300.), "it reads it");
        set_width(cx, px(320.));
    });
    wait(&mut visual, 600);
    visual.update(|_, cx| look::flush(cx));
    assert_eq!(std::fs::read_to_string(dir.file()).unwrap(), written);
}

#[gpui_kit::test]
fn dragging_the_edge_writes_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Dir::new("drag");
    let mut visual = open_with(cx, &dir.file());
    wait(&mut visual, 600);
    assert_eq!(kept(&dir.file()), None, "nothing changed, nothing written");
    for step in 0..10_u8 {
        visual.update(|_, cx| set_width(cx, px(260. + f32::from(step))));
        wait(&mut visual, 200);
        assert_eq!(kept(&dir.file()), None, "not while it is dragged");
    }
    wait(&mut visual, 600);
    assert_eq!(kept(&dir.file()).map(|look| look.sidebar_width), Some(269.));
}

/// Closed within the moment that is waited for: it is written all the same.
#[gpui_kit::test]
fn quitting_writes_what_was_still_waiting(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Dir::new("quit");
    let mut visual = open_with(cx, &dir.file());
    visual.update(|_, cx| set_width(cx, px(301.)));
    frame(&mut visual);
    visual.update(|_, cx| look::flush(cx));
    assert_eq!(kept(&dir.file()).map(|look| look.sidebar_width), Some(301.));
}
