//! The properties window: its pages, what the first says of a real file and a real folder, and when it closes.

use crate::properties::{AnyPage, Failure, Host, PageView, PropertiesWindow, Saved, when_saved};
use crate::testing::{frame, greyed};
use fg_properties::Page;
use glint_explorer::explorer;
use glint_explorer::explorer::fake::FakeDisk;
use glint_kit::kit::prelude::*;
use glint_model::format::format_count;
use glint_views::testing as glint;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};

/// A folder that is gone after the test.
pub(super) struct Folder(PathBuf);

impl Folder {
    pub(super) fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("fg-views-properties-{}-{next}", std::process::id()));
        fs::create_dir_all(&path).expect("made");
        Self(path)
    }

    pub(super) fn path(&self) -> PathBuf {
        self.0.clone()
    }

    pub(super) fn file(&self, name: &str, bytes: usize) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().expect("has a folder")).expect("made");
        fs::write(&path, vec![b'x'; bytes]).expect("written");
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok();
    }
}

/// An app that notes what it is asked for.
#[derive(Default)]
pub(super) struct FakeHost {
    pub(super) windows: RefCell<Vec<PathBuf>>,
    pub(super) changed: RefCell<Vec<PathBuf>>,
    /// What each rename was asked for.
    pub(super) renames: RefCell<Vec<(PathBuf, String)>>,
    /// Why renaming fails.
    pub(super) refuses: RefCell<Option<String>>,
}

impl Host for FakeHost {
    fn rename(&self, path: &Path, name: &str, _: &mut App) -> Task<Result<PathBuf, String>> {
        self.renames.borrow_mut().push((path.to_path_buf(), name.to_owned()));
        if let Some(why) = self.refuses.borrow().clone() {
            return Task::ready(Err(why));
        }
        let to = path.with_file_name(name);
        Task::ready(fs::rename(path, &to).map(|()| to).map_err(|error| error.to_string()))
    }

    fn changed(&self, paths: &[PathBuf], _: &mut App) {
        self.changed.borrow_mut().extend_from_slice(paths);
    }

    fn windows_dialog(&self, path: &Path, _: &mut Window, _: &mut App) {
        self.windows.borrow_mut().push(path.to_path_buf());
    }

    fn reveal(&self, _: &Path, _: &mut App) {}
}

/// The window about `paths`, once what it is about is read.
pub(super) fn about(
    cx: &mut TestAppContext,
    host: &Rc<FakeHost>,
    paths: Vec<PathBuf>,
) -> (VisualTestContext, Entity<PropertiesWindow>) {
    cx.update(glint::init);
    glint::set_rtl(false);
    let disk = FakeDisk::new();
    cx.update(|cx| explorer::init_with(cx, disk.source()));
    cx.update(fg_theme::init);
    let subject = fg_properties::subject(paths).expect("there is something");
    let host = host.clone();
    let (mut visual, view) = glint::open_window(cx, |window, cx| {
        cx.new(|cx| PropertiesWindow::new(subject, host, window, cx))
    });
    visual.update(|window, _| window.activate_window());
    glint::settle(&mut visual, "the items are read", |visual| {
        let gone = glint::has_id(visual, "fg-properties-unreadable");
        gone || glint::has_id(visual, "fg-properties-name")
    });
    (visual, view)
}

pub(super) fn label(visual: &mut VisualTestContext, id: impl Into<ElementId>) -> String {
    glint::by_id(visual, id).label().unwrap_or_default().to_string()
}

pub(super) fn value(visual: &mut VisualTestContext, key: &str) -> String {
    label(visual, crate::sidebar::id_of("fg-properties-value", key))
}

fn page(key: &str) -> ElementId {
    crate::sidebar::id_of("fg-properties-page", key)
}

/// A page with something to save, which takes until `gate` is told how it went.
struct Slow {
    changed: bool,
    /// Where the item is, as far as this page was told.
    told: Rc<RefCell<Vec<PathBuf>>>,
    gate: async_channel::Receiver<Saved>,
}

impl PageView for Slow {
    fn is_changed(&self, _: &App) -> bool {
        self.changed
    }

    fn save(&mut self, cx: &mut Context<Self>) -> Task<Saved> {
        let gate = self.gate.clone();
        cx.spawn(async move |this, cx| {
            let saved = gate.recv().await.expect("told");
            if saved.is_ok() {
                this.update(cx, |this, _| this.changed = false).ok();
            }
            saved
        })
    }

    fn moved(&mut self, to: &[PathBuf], _: &mut Context<Self>) {
        *self.told.borrow_mut() = to.to_vec();
    }
}

impl Render for Slow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// Gives the window a page that has something to save. What it is told is how saving went.
fn with_a_change(visual: &mut VisualTestContext, view: &Entity<PropertiesWindow>) -> async_channel::Sender<Saved> {
    with_a_page(visual, view, Rc::default())
}

/// [`with_a_change`], which writes to `told` where the item is once it has moved.
fn with_a_page(
    visual: &mut VisualTestContext,
    view: &Entity<PropertiesWindow>,
    told: Rc<RefCell<Vec<PathBuf>>>,
) -> async_channel::Sender<Saved> {
    let (says, gate) = async_channel::unbounded();
    visual.update(|_, cx| {
        let changed = true;
        let page: Rc<dyn AnyPage> = Rc::new(cx.new(|_| Slow { changed, told, gate }));
        view.update(cx, |view, cx| view.add_page(Page::Hashes, page, cx));
    });
    frame(visual);
    says
}

/// The box of an attribute.
fn flag(key: &str) -> ElementId {
    crate::sidebar::id_of("fg-properties-flag", key)
}

fn is_on(visual: &mut VisualTestContext, key: &str) -> bool {
    glint::by_id(visual, flag(key)).checked() == Some(true)
}

/// Types `name` in the box of the name, as a person does.
fn type_name(visual: &mut VisualTestContext, view: &Entity<PropertiesWindow>, name: &str) {
    let input = visual.update(|_, cx| view.read(cx).name_input(cx));
    glint_kit::testing::type_into(visual, &input, name);
    frame(visual);
}

fn typed(visual: &mut VisualTestContext, view: &Entity<PropertiesWindow>) -> String {
    visual.update(|_, cx| view.read(cx).name_input(cx).read(cx).value().to_string())
}

/// Saves, and waits until that is over.
fn save(visual: &mut VisualTestContext) {
    glint::click(visual, "fg-properties-save");
    visual.run_until_parked();
}

fn attributes(path: &Path) -> u32 {
    glint_win::files::attributes(path).expect("it is there") & 0b11
}

/// Waits until there are `count` windows.
fn settle_windows(cx: &TestAppContext, count: usize) {
    let from = std::time::Instant::now();
    while windows(cx) != count {
        assert!(from.elapsed().as_secs() < 20, "the windows stay as they are");
        std::thread::sleep(std::time::Duration::from_millis(5));
        cx.run_until_parked();
    }
}

fn windows(cx: &TestAppContext) -> usize {
    cx.windows().len()
}

#[gpui_kit::test]
fn the_first_page_says_what_a_file_is(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (mut visual, view) = about(cx, &Rc::default(), vec![folder.file("notes.txt", 5000)]);
    assert_eq!(typed(&mut visual, &view), "notes.txt");
    // The thousands are parted as Windows is set.
    assert_eq!(
        value(&mut visual, "size"),
        format!("Size: 4.9 KB ({} bytes)", format_count(5000))
    );
    let place = value(&mut visual, "place");
    assert!(place.contains("fg-views-properties-"), "{place}");
    for key in ["created", "modified", "accessed", "size-on-disk", "kind"] {
        assert!(!value(&mut visual, key).is_empty(), "{key}");
    }
    assert!(glint::has_id(&mut visual, page("general")));
}

#[gpui_kit::test]
fn an_item_that_is_gone_says_why_there_is_nothing(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let gone = folder.path().join("gone.txt");
    let (mut visual, _) = about(cx, &Rc::default(), vec![gone]);
    assert!(label(&mut visual, "fg-properties-unreadable").contains("gone.txt"));
    assert!(greyed(&mut visual, "fg-properties-save"));
}

#[gpui_kit::test]
fn escape_closes_and_changes_nothing(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let host = Rc::new(FakeHost::default());
    let (mut visual, view) = about(cx, &host, vec![folder.file("a.txt", 1)]);
    let _told = with_a_change(&mut visual, &view);
    visual.update(|window, cx| window.press("escape", cx));
    visual.run_until_parked();
    assert_eq!(windows(cx), 0);
    assert!(host.changed.borrow().is_empty());
}

#[gpui_kit::test]
fn save_is_off_until_something_changed(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.file("a.txt", 1);
    let host = Rc::new(FakeHost::default());
    let (mut visual, view) = about(cx, &host, vec![path.clone()]);
    assert!(greyed(&mut visual, "fg-properties-save"));
    let told = with_a_change(&mut visual, &view);
    assert!(!greyed(&mut visual, "fg-properties-save"));
    assert_eq!(label(&mut visual, page("hashes")), "Hashes, not saved yet");
    told.try_send(Ok(())).expect("sent");
    visual.update(|window, cx| window.press("ctrl-s", cx));
    visual.run_until_parked();
    assert_eq!(windows(cx), 0, "all is saved");
    assert_eq!(*host.changed.borrow(), [path]);
}

#[gpui_kit::test]
fn what_could_not_be_saved_keeps_the_window_and_is_told(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (mut visual, view) = about(cx, &Rc::default(), vec![folder.file("a.txt", 1)]);
    let told = with_a_change(&mut visual, &view);
    let failure = Failure {
        what: "Name".into(),
        reason: "in use".into(),
    };
    told.try_send(Err(vec![failure])).expect("sent");
    glint::click(&mut visual, "fg-properties-save");
    assert_eq!(label(&mut visual, ("fg-properties-failure", 0_usize)), "Name: in use");
    assert!(!greyed(&mut visual, "fg-properties-save"), "it can be tried again");
}

/// Closed while it saves, the window stays until that is done. So does what waits for it, such as the app's end.
#[gpui_kit::test]
fn closing_waits_for_a_save_that_runs(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (mut visual, view) = about(cx, &Rc::default(), vec![folder.file("a.txt", 1)]);
    let at_once = Rc::new(Cell::new(false));
    let seen = at_once.clone();
    visual.update(|_, cx| when_saved(cx, move |_| seen.set(true)));
    assert!(at_once.get(), "nothing is being saved");

    let told = with_a_change(&mut visual, &view);
    glint::click(&mut visual, "fg-properties-save");
    let ended = Rc::new(Cell::new(false));
    let seen = ended.clone();
    visual.update(|_, cx| when_saved(cx, move |_| seen.set(true)));
    glint::click(&mut visual, "fg-properties-cancel");
    assert_eq!(windows(cx), 1);
    assert!(!ended.get());

    let failure = Failure {
        what: "Name".into(),
        reason: "in use".into(),
    };
    told.try_send(Err(vec![failure])).expect("sent");
    visual.run_until_parked();
    assert_eq!(windows(cx), 0, "it was closed");
    assert!(ended.get());
}

#[gpui_kit::test]
fn a_narrow_window_shows_icons_only(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (mut visual, _) = about(cx, &Rc::default(), vec![folder.file("a.txt", 1)]);
    let width = |visual: &mut VisualTestContext| glint::bounds_of(visual, "fg-properties-pages").size.width;
    assert_eq!(width(&mut visual), px(200.));
    visual.simulate_resize(size(px(599.), px(500.)));
    frame(&mut visual);
    assert_eq!(width(&mut visual), px(56.));
    assert_eq!(
        label(&mut visual, page("general")),
        "General",
        "a screen reader hears its name"
    );
}

#[gpui_kit::test]
fn a_folder_counts_while_it_is_shown_and_stops_when_closed(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    folder.file("one/a.txt", 1000);
    folder.file("one/b.txt", 24);
    folder.file("two/c.txt", 1024);
    let (mut visual, view) = about(cx, &Rc::default(), vec![folder.path()]);
    glint::settle(&mut visual, "it is counted", |visual| {
        !glint::has_id(visual, "fg-properties-counting")
    });
    assert_eq!(value(&mut visual, "contents"), "Contents: 3 files, 2 folders");
    assert_eq!(
        value(&mut visual, "size"),
        format!("Size: 2.0 KB ({} bytes)", format_count(2048))
    );
    let stop = visual.update(|_, cx| view.read(cx).stop(cx));
    assert!(!stop.load(Ordering::Relaxed));
    drop(view);
    visual.update(|window, cx| window.press("escape", cx));
    visual.run_until_parked();
    assert!(stop.load(Ordering::Relaxed), "nobody wants it any more");
}

#[gpui_kit::test]
fn the_button_at_the_foot_asks_windows(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.file("a.txt", 1);
    let host = Rc::new(FakeHost::default());
    let (mut visual, _) = about(cx, &host, vec![path.clone()]);
    glint::click(&mut visual, "fg-properties-windows");
    assert_eq!(*host.windows.borrow(), [path]);
}

#[gpui_kit::test]
fn the_name_and_the_attributes_are_saved_and_the_window_closes(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.file("a.txt", 1);
    folder.file("a.txt:Zone.Identifier", 5);
    let host = Rc::new(FakeHost::default());
    let (mut visual, view) = about(cx, &host, vec![path.clone()]);
    // Folded, it makes room for the attributes.
    glint::click(&mut visual, crate::sidebar::id_of("fg-properties-fold", "details"));
    glint::click(&mut visual, flag("hidden"));
    assert!(is_on(&mut visual, "hidden"));
    glint::click(&mut visual, "fg-properties-unblock");
    type_name(&mut visual, &view, "b.txt");
    assert_eq!(attributes(&path), 0, "nothing is written before it is saved");
    drop(view);
    save(&mut visual);
    settle_windows(cx, 0);
    let renamed = folder.path().join("b.txt");
    assert_eq!(attributes(&renamed), 2);
    assert!(!fg_properties::about(&renamed).expect("it is there").downloaded);
    assert_eq!(*host.changed.borrow(), [renamed]);
}

#[gpui_kit::test]
fn an_attribute_pressed_twice_is_no_change(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (mut visual, view) = about(cx, &Rc::default(), vec![folder.file("a.txt", 1)]);
    glint::click(&mut visual, flag("read-only"));
    assert!(!greyed(&mut visual, "fg-properties-save"));
    glint::click(&mut visual, flag("read-only"));
    assert!(greyed(&mut visual, "fg-properties-save"));
    type_name(&mut visual, &view, "b.txt");
    assert!(!greyed(&mut visual, "fg-properties-save"));
    for same in ["  ", "a.txt"] {
        type_name(&mut visual, &view, same);
        assert!(greyed(&mut visual, "fg-properties-save"), "{same:?}");
    }
}

/// What was saved is not saved twice.
#[gpui_kit::test]
fn a_failed_save_names_the_file_and_keeps_what_was_typed(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.file("a.txt", 1);
    let host = Rc::new(FakeHost::default());
    *host.refuses.borrow_mut() = Some("in use".into());
    let (mut visual, view) = about(cx, &host, vec![path.clone()]);
    glint::click(&mut visual, flag("read-only"));
    type_name(&mut visual, &view, "b.txt");
    save(&mut visual);
    let failure = ("fg-properties-failure", 0_usize);
    glint::settle(&mut visual, "it is told", |visual| glint::has_id(visual, failure));
    assert_eq!(label(&mut visual, failure), "a.txt, Name: in use");
    assert_eq!(typed(&mut visual, &view), "b.txt");
    assert_eq!(attributes(&path), 1, "the rest was saved");
    assert!(is_on(&mut visual, "read-only"));

    // Someone else takes the protection away. Only the name is left to be saved.
    glint_win::files::set_attributes(&path, 0x80).expect("set");
    *host.refuses.borrow_mut() = None;
    save(&mut visual);
    settle_windows(cx, 0);
    assert_eq!(attributes(&folder.path().join("b.txt")), 0);
    assert_eq!(host.renames.borrow().len(), 2);
}

#[gpui_kit::test]
fn a_file_that_is_gone_is_told_and_not_made_again(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.file("a.txt", 1);
    let (mut visual, _) = about(cx, &Rc::default(), vec![path.clone()]);
    glint::click(&mut visual, flag("hidden"));
    fs::remove_file(&path).expect("removed");
    save(&mut visual);
    let failure = ("fg-properties-failure", 0_usize);
    glint::settle(&mut visual, "it is told", |visual| glint::has_id(visual, failure));
    assert_eq!(label(&mut visual, failure), "a.txt, Hidden: It isn't there any more");
    assert!(!path.exists());
}

#[gpui_kit::test]
fn the_other_pages_follow_the_new_name(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (mut visual, view) = about(cx, &Rc::default(), vec![folder.file("a.txt", 1)]);
    let told = Rc::new(RefCell::new(Vec::new()));
    let gate = with_a_page(&mut visual, &view, told.clone());
    type_name(&mut visual, &view, "b.txt");
    save(&mut visual);
    let renamed = vec![folder.path().join("b.txt")];
    assert_eq!(*told.borrow(), renamed, "before it saves");
    let subject = visual.update(|_, cx| view.read(cx).subject().clone());
    assert_eq!(subject, fg_properties::Subject::Items(renamed));
    gate.try_send(Ok(())).expect("sent");
}

/// Enter in the name saves, and Escape there closes.
#[gpui_kit::test]
fn the_keys_work_in_the_name_too(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let host = Rc::new(FakeHost::default());
    let (mut visual, view) = about(cx, &host, vec![folder.file("a.txt", 1)]);
    type_name(&mut visual, &view, "b.txt");
    drop(view);
    visual.update(|window, cx| window.press("enter", cx));
    settle_windows(cx, 0);
    assert_eq!(host.renames.borrow().len(), 1);

    let (mut visual, view) = about(cx, &host, vec![folder.path().join("b.txt")]);
    type_name(&mut visual, &view, "c.txt");
    drop(view);
    visual.update(|window, cx| window.press("escape", cx));
    settle_windows(cx, 0);
    assert_eq!(host.renames.borrow().len(), 1);
}
