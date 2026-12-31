//! The dialogs of the tools for PDFs: what each asks, and which work it gives `fg_pdf`. A fake does the work.

use super::commands::choose_in_palette;
use super::pairs::act;
use super::*;
use crate::file_actions::pdf::{Pdfs, Uses};
use fg_pdf::{Error, Facts, Level, Page, Source, Task, What, Work};
use glint_core::actions::{Progress, Report};
use glint_views::components::preview::pdf::{Document, OpenError, PdfEngine};
use glint_win::security::secret::Secret;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// Any one: what is locked with it opens with it. Not a word in the code, which is looked through for passwords.
fn secret() -> String {
    format!("p{}", std::process::id())
}

/// What is asked is written down.
struct Fake {
    /// What the files are, by their names. The others have three pages.
    files: HashMap<&'static str, Result<Facts, What>>,
    tasks: Mutex<Vec<Task>>,
}

const PLAIN: Facts = Facts {
    pages: 3,
    is_locked: false,
    is_signed: false,
};

impl Pdfs for Fake {
    fn look(&self, source: &Source, _: &AtomicBool) -> Result<Facts, Error> {
        let name = source.path.file_name().unwrap().to_str().unwrap();
        let fails = |what| Error::File {
            name: Some(name.to_owned()),
            what,
        };
        let typed = source.password.as_ref().map(|password| password.as_str());
        match self.files.get(name).copied().unwrap_or(Ok(PLAIN)) {
            Ok(facts) if facts.is_locked && typed != Some(&secret()) => {
                Err(fails(What::Password { wrong: typed.is_some() }))
            }
            found => found.map_err(fails),
        }
    }

    fn make(&self, tasks: &[Task], _: &AtomicBool, _: &(dyn Fn(Progress) + Sync)) -> Result<Report, String> {
        self.tasks.lock().unwrap().extend_from_slice(tasks);
        Ok(Report::default())
    }

    fn engine(&self) -> Arc<dyn PdfEngine> {
        Arc::new(Blind)
    }
}

/// Draws nothing.
struct Blind;

impl PdfEngine for Blind {
    fn open(&self, _: &Path, _: Option<Secret>) -> Result<Box<dyn Document>, OpenError> {
        Err(OpenError::Damaged)
    }
}

struct Rig {
    visual: VisualTestContext,
    fake: Arc<Fake>,
}

impl Rig {
    fn new<const N: usize>(cx: &mut TestAppContext, files: [(&'static str, Result<Facts, What>); N]) -> Self {
        let disk = FakeDisk::new();
        let names = ["a.pdf", "b.pdf", "c.pdf"];
        disk.folder("C:\\x", names.map(|name| file("C:\\x", name, 1, 0)).into());
        let fake = Arc::new(Fake {
            files: HashMap::from(files),
            tasks: Mutex::default(),
        });
        let mut visual = open(cx, &disk, "C:\\x");
        visual.update(|_, cx| {
            cx.set_global(Uses(fake.clone()));
            choices::change(cx, |choices| choices.pdf_tools = true);
        });
        Self { visual, fake }
    }

    /// Chooses the command called `words` with files of these names.
    fn ask(&mut self, names: &[&str], words: &str) {
        let paths: Vec<PathBuf> = names.iter().map(|name| at(name)).collect();
        act(&mut self.visual, |e, cx| {
            let first = paths.first().map(PathBuf::as_path);
            e.set_selection(&paths, first, first, cx);
        });
        choose_in_palette(&mut self.visual, words);
        self.settle();
    }

    fn settle(&mut self) {
        for _ in 0..4 {
            self.visual.executor().advance_clock(Duration::from_millis(100));
            frame(&mut self.visual);
        }
    }

    fn click(&mut self, id: impl Into<ElementId>) {
        testing::click(&mut self.visual, id);
        self.settle();
    }

    fn write(&mut self, text: &str) {
        self.visual.simulate_input(text);
        frame(&mut self.visual);
    }

    fn has(&mut self, id: impl Into<ElementId>) -> bool {
        testing::has_id(&mut self.visual, id)
    }

    /// The one task that was given.
    fn task(&self) -> Task {
        let mut tasks = std::mem::take(&mut *self.fake.tasks.lock().unwrap());
        assert_eq!(tasks.len(), 1);
        tasks.remove(0)
    }

    fn nothing(&self) -> bool {
        self.fake.tasks.lock().unwrap().is_empty()
    }
}

fn at(name: &str) -> PathBuf {
    Path::new("C:\\x").join(name)
}

fn names(task: &Task) -> Vec<&str> {
    let names = task.sources.iter().map(|source| source.path.file_name().unwrap());
    names.map(|name| name.to_str().unwrap()).collect()
}

/// `(0, 1)` is the first page turned once to the right.
fn pages<const N: usize>(pages: [(usize, u8); N]) -> Vec<Page> {
    pages.map(|(at, turns)| Page { at, turns }).into()
}

#[gpui_kit::test]
fn files_are_combined_in_the_order_someone_gives_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, []);
    rig.ask(&["a.pdf", "b.pdf", "c.pdf"], "Combine PDFs…");
    press(&mut rig.visual, "alt-down");
    rig.click(("fg-pdf-up", 2usize));
    rig.click("fg-pdf-combine-go");
    let task = rig.task();
    assert_eq!(names(&task), ["b.pdf", "c.pdf", "a.pdf"]);
    assert_eq!(
        (task.work, task.names),
        (Work::Combine, vec!["Combined.pdf".to_owned()])
    );
    assert!(!rig.has("fg-pdf-combine"));

    rig.ask(&["a.pdf", "b.pdf", "c.pdf"], "Combine PDFs…");
    press(&mut rig.visual, "delete");
    press(&mut rig.visual, "delete");
    rig.click("fg-pdf-combine-go");
    assert_eq!(names(&rig.task()), ["b.pdf", "c.pdf"], "two at least stay");
}

#[gpui_kit::test]
fn a_dragged_file_goes_where_it_is_let_go(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, []);
    rig.ask(&["a.pdf", "b.pdf", "c.pdf"], "Combine PDFs…");
    let mut place = |n: usize| testing::by_id(&mut rig.visual, ("fg-pdf-file", n)).bounds();
    let (first, last) = (place(0), place(2));
    let to = point(last.center().x, last.bottom() - px(4.));
    drag(&mut rig.visual, first.center(), to);
    rig.click("fg-pdf-combine-go");
    assert_eq!(names(&rig.task()), ["b.pdf", "c.pdf", "a.pdf"]);
}

fn drag(visual: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    let (left, none) = (MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_down(from, left, none);
    visual.simulate_mouse_move(from + point(px(6.), px(12.)), left, none);
    visual.simulate_mouse_move(to, left, none);
    frame(visual);
    visual.simulate_mouse_up(to, left, none);
    frame(visual);
}

#[gpui_kit::test]
fn a_locked_file_waits_for_its_password(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let locked = Facts {
        is_locked: true,
        ..PLAIN
    };
    let mut rig = Rig::new(cx, [("a.pdf", Ok(locked))]);
    rig.ask(&["a.pdf"], "Remove the password of the PDF…");
    rig.click("fg-pdf-password-go");
    assert!(rig.nothing() && rig.has("fg-pdf-password"));
    rig.write("no");
    press(&mut rig.visual, "enter");
    rig.settle();
    assert!(rig.nothing() && rig.has("fg-pdf-password"), "that was the wrong one");
    press(&mut rig.visual, "ctrl-a");
    rig.write(&secret());
    press(&mut rig.visual, "enter");
    rig.settle();
    press(&mut rig.visual, "enter");
    rig.settle();
    let task = rig.task();
    assert_eq!(
        (task.work, task.names),
        (Work::Unlock, vec!["a (unlocked).pdf".to_owned()])
    );
    let known = task.sources[0].password.as_ref().map(|password| password.as_str());
    assert_eq!(known, Some(secret().as_str()));
}

#[gpui_kit::test]
fn a_new_password_has_to_be_typed_twice(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, []);
    rig.ask(&["a.pdf"], "Set a password for the PDF…");
    rig.write(&secret());
    press(&mut rig.visual, "enter");
    assert!(rig.nothing());
    press(&mut rig.visual, "tab");
    rig.write("other");
    rig.click("fg-pdf-password-go");
    assert!(rig.nothing(), "they differ");
    // Past the eye of the first box, or not.
    press(&mut rig.visual, "ctrl-a");
    rig.write(&secret());
    rig.click("fg-pdf-password-go");
    let task = rig.task();
    assert_eq!(task.names, ["a (locked).pdf"]);
    assert_eq!(task.work, Work::Lock(secret().into()));
}

#[gpui_kit::test]
fn pages_are_arranged_and_saved_beside_the_file(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, []);
    let open = |rig: &mut Rig| rig.ask(&["a.pdf"], "Pages of the PDF…");
    open(&mut rig);
    rig.click("fg-pdf-pages-go");
    assert!(rig.nothing(), "nothing is changed yet");
    rig.click(("fg-pdf-page", 0usize));
    rig.click("fg-pdf-right");
    rig.click("fg-pdf-after");
    rig.click(("fg-pdf-page", 2usize));
    press(&mut rig.visual, "delete");
    rig.click("fg-pdf-pages-go");
    let task = rig.task();
    assert_eq!(task.names, ["a (arranged).pdf"]);
    assert_eq!(task.work, Work::Pages(vec![pages([(1, 0), (0, 1)])]));

    open(&mut rig);
    rig.click(("fg-pdf-page", 1usize));
    press(&mut rig.visual, "shift-right");
    rig.click("fg-pdf-excerpt");
    let task = rig.task();
    assert_eq!(task.names, ["a (excerpt).pdf"]);
    assert_eq!(task.work, Work::Pages(vec![pages([(1, 0), (2, 0)])]));

    open(&mut rig);
    let mut place = |n: usize| testing::by_id(&mut rig.visual, ("fg-pdf-page", n)).bounds();
    let (last, first) = (place(2), place(0));
    drag(
        &mut rig.visual,
        last.center(),
        point(first.left() + px(8.), first.center().y),
    );
    rig.click("fg-pdf-pages-go");
    assert_eq!(rig.task().work, Work::Pages(vec![pages([(2, 0), (0, 0), (1, 0)])]));
}

#[gpui_kit::test]
fn a_pdf_is_split_every_so_many_pages_or_where_someone_says(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, []);
    rig.ask(&["a.pdf"], "Pages of the PDF…");
    rig.click("fg-pdf-parts");
    rig.click("fg-pdf-pages-go");
    let task = rig.task();
    assert_eq!(task.names, ["a 1.pdf", "a 2.pdf", "a 3.pdf"]);
    assert_eq!(
        task.work,
        Work::Pages(vec![pages([(0, 0)]), pages([(1, 0)]), pages([(2, 0)])])
    );

    rig.ask(&["a.pdf"], "Pages of the PDF…");
    rig.click("fg-pdf-parts");
    rig.click(("fg-pdf-split", 1usize));
    rig.click("fg-pdf-pages-go");
    assert!(rig.nothing(), "no page is selected");
    rig.click(("fg-pdf-page", 1usize));
    rig.click("fg-pdf-pages-go");
    assert_eq!(
        rig.task().work,
        Work::Pages(vec![pages([(0, 0)]), pages([(1, 0), (2, 0)])])
    );
}

#[gpui_kit::test]
fn a_broken_file_doesnt_keep_the_others_from_getting_smaller(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, [("b.pdf", Err(What::Damaged))]);
    rig.ask(&["a.pdf", "b.pdf"], "Make PDFs smaller…");
    rig.click(("fg-pdf-level", 2usize));
    rig.click("fg-pdf-smaller-go");
    let task = rig.task();
    assert_eq!(names(&task), ["a.pdf"]);
    assert_eq!(
        (task.work, task.names),
        (Work::Smaller(Level::Smallest), vec!["a (smaller).pdf".to_owned()])
    );

    rig.ask(&["a.pdf", "b.pdf"], "Combine PDFs…");
    rig.click("fg-pdf-combine-go");
    assert!(rig.nothing() && rig.has("fg-pdf-combine"), "a part would be missing");
}

#[gpui_kit::test]
fn a_signature_is_said_to_be_lost(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let signed = Facts {
        is_signed: true,
        ..PLAIN
    };
    let mut rig = Rig::new(cx, [("a.pdf", Ok(signed))]);
    for (file, warned) in [("a.pdf", true), ("b.pdf", false)] {
        rig.ask(&[file], "Make PDFs smaller…");
        assert_eq!(rig.has("fg-pdf-lost"), warned, "{file}");
        rig.click("fg-pdf-smaller-cancel");
    }
}
