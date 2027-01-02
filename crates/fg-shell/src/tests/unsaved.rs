//! A text that was changed in its preview and isn't saved: every way that the window goes asks about it first.

use super::background::{RunsOn, copy};
use super::*;
use crate::{again, background, updates};
use fg_views::closing;
use glint_model::paths::into_text;
use glint_views::components::preview::text::unsaved;
use std::cell::Cell;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;

const SAVE: &str = "unsaved-save-all";
const DISCARD: &str = "unsaved-discard-all";
const CANCEL: &str = "unsaved-cancel";

/// A window, and a file that holds "one", on the disk.
struct Typed {
    visual: VisualTestContext,
    disk: FakeDisk,
    folder: PathBuf,
}

impl Typed {
    /// "two" was typed in a preview of the file.
    fn new(cx: &mut TestAppContext, name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("fg-unsaved-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).expect("a folder");
        let disk = disk();
        let visual = open(cx, &disk, "C:\\x");
        let mut it = Self { visual, disk, folder };
        it.types();
        it
    }

    fn file(&self) -> PathBuf {
        self.folder.join("a.txt")
    }

    fn types(&mut self) {
        fs::write(self.file(), "one").expect("the file is written");
        let path = into_text(self.file());
        self.visual
            .update(|window, cx| unsaved::typed_in(&path, "two", window.window_handle(), cx));
    }

    fn in_file(&self) -> String {
        fs::read_to_string(self.file()).expect("the file is there")
    }

    fn is_asked(&mut self) -> bool {
        frame(&mut self.visual);
        testing::has_id(&mut self.visual, SAVE)
    }

    fn press(&mut self, id: &'static str) {
        testing::click(&mut self.visual, id);
        self.visual.run_until_parked();
    }

    fn settles(&mut self, what: &str, is_so: impl Fn(&mut Self) -> bool) {
        let since = std::time::Instant::now();
        while !is_so(self) {
            self.visual.run_until_parked();
            assert!(since.elapsed() < std::time::Duration::from_secs(20), "{what}");
        }
    }

    fn is_open(&mut self) -> bool {
        !self.visual.windows().is_empty()
    }

    /// Asks the window to close, as its cross does.
    fn close(&mut self) {
        if self.visual.update(background::may_close) {
            self.visual.update(|window, _| window.remove_window());
        }
        self.visual.run_until_parked();
    }
}

impl Drop for Typed {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.folder).ok();
    }
}

#[gpui_kit::test]
fn a_window_closes_once_the_text_is_saved(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut it = Typed::new(cx, "save");
    it.close();
    assert!(it.is_open() && it.is_asked());
    it.press(CANCEL);
    assert!(it.is_open() && !it.is_asked());
    assert_eq!(it.in_file(), "one");
    it.close();
    it.press(SAVE);
    it.settles("the window goes", |it| !it.is_open());
    assert_eq!(it.in_file(), "two");
}

#[gpui_kit::test]
fn a_window_closes_without_the_text_when_it_is_let_go_of(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut it = Typed::new(cx, "discard");
    it.close();
    it.press(DISCARD);
    assert!(!it.is_open());
    assert_eq!(it.in_file(), "one");
}

/// Another program changed the file meanwhile: nothing is written over that, and the window stays.
#[gpui_kit::test]
fn a_window_stays_when_the_text_cant_be_saved(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut it = Typed::new(cx, "changed");
    fs::write(it.file(), "other").expect("another program writes");
    it.close();
    it.press(SAVE);
    it.settles("it asks about the other program's text", |it| {
        frame(&mut it.visual);
        testing::has_id(&mut it.visual, "unsaved-save")
    });
    assert!(it.is_open());
    assert_eq!(it.in_file(), "other");
}

#[gpui_kit::test]
fn what_still_runs_is_asked_about_after_the_text(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut it = Typed::new(cx, "copying");
    let _copying = copy(&mut it.visual, &it.disk);
    it.close();
    it.press(DISCARD);
    assert!(it.is_open() && !it.is_asked());
    assert!(asked(&mut it.visual), "a copy is running");
    it.press("confirm-ok");
    assert!(!it.is_open());
}

#[gpui_kit::test]
fn a_window_is_hidden_only_once_the_text_is_dealt_with(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _runs_on = RunsOn::new();
    let mut it = Typed::new(cx, "hidden");
    let hidden = Rc::new(Cell::new(0));
    let close = |it: &mut Typed| {
        let hides = hidden.clone();
        it.visual
            .update(|window, cx| background::close_or_hide(window, cx, |_| hides.set(hides.get() + 1)))
    };
    assert!(!close(&mut it));
    assert_eq!(hidden.get(), 0);
    assert!(it.is_asked());
    it.press(DISCARD);
    assert!(it.is_open(), "it runs on");
    assert!(!close(&mut it));
    assert_eq!(hidden.get(), 1);
}

#[gpui_kit::test]
fn quitting_and_starting_again_ask_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut it = Typed::new(cx, "quit");
    it.visual.cx.update(background::quit);
    assert!(it.is_asked());
    it.press(CANCEL);
    let started = Rc::new(Cell::new(0));
    let starts = started.clone();
    it.visual.update(|window, cx| {
        let launch = move || {
            starts.set(starts.get() + 1);
            Err(std::io::Error::other("only a test"))
        };
        again::end_and(launch, window, cx);
    });
    assert!(it.is_asked());
    assert_eq!(started.get(), 0);
    it.press(DISCARD);
    assert_eq!(started.get(), 1);
    it.types();
    it.visual.cx.update(background::quit);
    it.press(SAVE);
    it.settles("it ends", |it| !it.is_open());
    assert_eq!(it.in_file(), "two");
}

#[gpui_kit::test]
fn an_update_waits_for_the_text_and_asks_about_it_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut it = Typed::new(cx, "update");
    assert!(
        it.visual.update(|_, cx| updates::busy(cx)),
        "one that nobody asked for waits"
    );
    // How often it went ahead, and a token that tells when it was let go of.
    let (went, held) = (Rc::new(Cell::new(0)), Rc::new(()));
    let update = |it: &mut Typed| {
        let (went, held) = (went.clone(), held.clone());
        let go = move |_: &mut App| {
            drop(held);
            went.set(went.get() + 1);
        };
        it.visual.cx.update(|cx| updates::confirm(false, Box::new(go), cx));
        it.visual.run_until_parked();
    };
    update(&mut it);
    assert!(it.is_asked());
    it.press(CANCEL);
    it.settles("it is let go of", |_| Rc::strong_count(&held) == 1);
    assert_eq!(went.get(), 0);
    update(&mut it);
    it.press(SAVE);
    it.settles("the text is saved", |_| went.get() == 1);
    assert_eq!(it.in_file(), "two");
    it.types();
    let _copying = copy(&mut it.visual, &it.disk);
    assert!(it.visual.update(|_, cx| closing::working(cx)));
    update(&mut it);
    it.press(DISCARD);
    assert_eq!(went.get(), 1, "a copy is asked about next");
    assert!(asked(&mut it.visual));
    it.press("confirm-ok");
    assert_eq!((went.get(), it.in_file().as_str()), (2, "one"));
}
