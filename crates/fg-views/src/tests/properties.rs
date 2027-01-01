//! The properties window: its pages, what the first says of a real file and a real folder, and when it closes.

use crate::properties::{AnyPage, Failure, Host, PageView, PropertiesWindow, Saved, when_saved};
use crate::testing::{frame, greyed};
use fg_properties::DriveAbout;
use fg_properties::{Compatibility, Layers, Page, Sid, SignedIn};
use glint_explorer::explorer;
use glint_explorer::explorer::fake::FakeDisk;
use glint_kit::kit::prelude::*;
use glint_model::format::{format_count, format_size};
use glint_views::testing as glint;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::cell::{Cell, RefCell};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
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
        // One of an earlier process with the same number may be left.
        fs::remove_dir_all(&path).ok();
        fs::create_dir_all(&path).expect("made");
        // Windows writes the long name into a shortcut, and a temp folder may be given by its short one (`RUNNER~1`).
        let long = fs::canonicalize(&path).expect("there");
        let long = long.to_str().and_then(|long| long.strip_prefix(r"\\?\"));
        Self(long.expect("on a drive").into())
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
    /// What was to be shown in its folder.
    pub(super) revealed: RefCell<Vec<PathBuf>>,
    /// What each rename was asked for.
    pub(super) renames: RefCell<Vec<(PathBuf, String)>>,
    /// What else happens to an item that is renamed.
    pub(super) renamed: Option<fn(&Path)>,
    /// What each drive was to be called.
    pub(super) labels: RefCell<Vec<(PathBuf, String)>>,
    /// The drives to be formatted, each with what closes Windows' window.
    pub(super) formats: RefCell<Vec<(char, async_channel::Sender<()>)>>,
    /// The certificates that were to be shown.
    pub(super) certificates: RefCell<Vec<(PathBuf, SignedIn)>>,
    /// The streams that were opened.
    pub(super) streams: RefCell<Vec<(PathBuf, OsString)>>,
    /// The account that is picked.
    pub(super) picks: RefCell<Option<Sid>>,
    /// The owners that were set.
    pub(super) owners: RefCell<Vec<Sid>>,
    /// What setting one comes to: nothing, or the code of Windows' error. It waits until that is told.
    pub(super) owning: RefCell<Option<async_channel::Receiver<i32>>>,
    /// The folder that is picked.
    pub(super) folder: RefCell<Option<PathBuf>>,
    /// What Windows keeps for a program, for the user and for all users.
    pub(super) layers: RefCell<(String, String)>,
    /// Whether the user's own can't be written.
    pub(super) no_registry: Cell<bool>,
    /// The program that those for all users are for. That is the first one they are read of.
    pub(super) for_all: RefCell<Option<PathBuf>>,
    /// The code of Windows' error that setting those for all users comes to, if it fails.
    pub(super) no_administrator: RefCell<Option<i32>>,
    /// The programs settings were looked for.
    pub(super) troubled: RefCell<Vec<PathBuf>>,
    /// Why renaming fails.
    pub(super) refuses: RefCell<Option<String>>,
}

impl FakeHost {
    /// What is set for `program` for all users.
    fn for_all_of(&self, program: &Path) -> String {
        let mut of = self.for_all.borrow_mut();
        // As the registry, which doesn't tell capitals from small letters.
        let of = of.get_or_insert_with(|| program.to_path_buf());
        if of.as_os_str().eq_ignore_ascii_case(program) {
            self.layers.borrow().1.clone()
        } else {
            String::new()
        }
    }
}

impl Host for FakeHost {
    fn rename(&self, path: &Path, name: &str, _: &mut App) -> Task<Result<PathBuf, String>> {
        self.renames.borrow_mut().push((path.to_path_buf(), name.to_owned()));
        if let Some(why) = self.refuses.borrow().clone() {
            return Task::ready(Err(why));
        }
        let to = path.with_file_name(name);
        let moved = fs::rename(path, &to).map_err(|error| error.to_string());
        if let (Ok(()), Some(renamed)) = (&moved, self.renamed) {
            renamed(&to);
        }
        Task::ready(moved.map(|()| to))
    }

    fn changed(&self, paths: &[PathBuf], _: &mut App) {
        self.changed.borrow_mut().extend_from_slice(paths);
    }

    fn windows_dialog(&self, path: &Path, _: &mut Window, _: &mut App) {
        self.windows.borrow_mut().push(path.to_path_buf());
    }

    fn reveal(&self, path: &Path, _: &mut App) {
        self.revealed.borrow_mut().push(path.to_path_buf());
    }

    fn set_label(&self, root: &Path, label: &str, _: &mut App) -> Task<io::Result<()>> {
        self.labels.borrow_mut().push((root.to_path_buf(), label.to_owned()));
        let refused = self.refuses.borrow().is_some();
        Task::ready(if refused {
            Err(io::Error::from_raw_os_error(5))
        } else {
            Ok(())
        })
    }

    fn format(&self, letter: char, _: &mut Window, cx: &mut App) -> Task<()> {
        let (closes, waits) = async_channel::bounded(1);
        self.formats.borrow_mut().push((letter, closes));
        cx.background_spawn(async move {
            waits.recv().await.ok();
        })
    }

    fn open_stream(&self, path: &Path, name: &OsStr, _: &mut App) {
        self.streams.borrow_mut().push((path.to_path_buf(), name.to_owned()));
    }

    fn show_certificate(&self, path: &Path, place: SignedIn, _: &mut Window, _: &mut App) {
        self.certificates.borrow_mut().push((path.to_path_buf(), place));
    }

    fn pick_account(&self, _: &mut Window, _: &mut App) -> Task<io::Result<Option<Sid>>> {
        Task::ready(Ok(self.picks.borrow().clone()))
    }

    fn set_owner(&self, _: &Path, owner: &Sid, _: &mut Window, cx: &mut App) -> Task<io::Result<()>> {
        self.owners.borrow_mut().push(owner.clone());
        let told = self.owning.borrow().clone();
        cx.spawn(async move |_| match told {
            None => Ok(()),
            Some(told) => match told.recv().await.expect("told") {
                0 => Ok(()),
                code => Err(io::Error::from_raw_os_error(code)),
            },
        })
    }

    fn pick_folder(&self, _: &mut Window, _: &mut App) -> Task<Option<PathBuf>> {
        Task::ready(self.folder.borrow().clone())
    }

    fn compatibility(&self, program: &Path, _: &mut App) -> Task<io::Result<Compatibility>> {
        let for_everyone = self.for_all_of(program);
        Task::ready(Ok(Compatibility {
            layers: fg_properties::parse(&self.layers.borrow().0),
            for_everyone: (for_everyone != "?").then(|| fg_properties::parse(&for_everyone)),
            troubleshooter: true,
        }))
    }

    fn set_layers(&self, _: &Path, layers: &Layers, _: &mut App) -> Task<io::Result<()>> {
        if self.no_registry.get() {
            return Task::ready(Err(io::Error::from_raw_os_error(5)));
        }
        self.layers.borrow_mut().0 = layers.to_string();
        Task::ready(Ok(()))
    }

    fn set_layers_for_everyone(
        &self,
        program: &Path,
        before: &Layers,
        layers: &Layers,
        _: &mut Window,
        _: &mut App,
    ) -> Task<io::Result<()>> {
        if let Some(code) = *self.no_administrator.borrow() {
            return Task::ready(Err(io::Error::from_raw_os_error(code)));
        }
        if fg_properties::parse(&self.for_all_of(program)) != *before {
            // `ERROR_REVISION_MISMATCH`, as from the real one.
            return Task::ready(Err(io::Error::from_raw_os_error(1306)));
        }
        self.layers.borrow_mut().1 = layers.to_string();
        *self.for_all.borrow_mut() = Some(program.to_path_buf());
        Task::ready(Ok(()))
    }

    fn troubleshoot(&self, program: &Path, _: &mut App) {
        self.troubled.borrow_mut().push(program.to_path_buf());
    }

    fn clean_up(&self, _: &mut App) {}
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

#[gpui_kit::test]
fn a_control_the_keyboard_comes_to_is_scrolled_into_view(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (mut visual, _view) = about(cx, &Rc::default(), vec![folder.file("a.txt", 3)]);
    visual.simulate_resize(size(px(800.), px(500.)));
    let hidden = |visual: &mut VisualTestContext| {
        frame(visual);
        glint::by_id(visual, crate::sidebar::id_of("fg-properties-flag", "hidden"))
    };
    let page = glint::bounds_of(&mut visual, "fg-properties-general");
    assert!(
        hidden(&mut visual).bounds().bottom() > page.bottom(),
        "it is in view already"
    );

    visual.update(Window::focus_next);
    let reached = (0..30).any(|_| {
        glint::press(&mut visual, "tab");
        hidden(&mut visual).focused() == Some(true)
    });

    assert!(reached, "Tab never comes to it");
    let place = hidden(&mut visual).bounds();
    assert!(place.top() >= page.top() && place.bottom() <= page.bottom());

    let before = glint::bounds_of(&mut visual, "fg-properties-name").top();
    assert!(before < page.top(), "the page didn't move");
}

pub(super) fn value(visual: &mut VisualTestContext, key: &str) -> String {
    label(visual, crate::sidebar::id_of("fg-properties-value", key))
}

pub(super) fn page(key: &str) -> ElementId {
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

/// A size as the page writes it.
fn in_full(bytes: u32) -> String {
    let whole = format_count(usize::try_from(bytes).expect("small"));
    format!("{} ({whole} bytes)", format_size(bytes.into()))
}

/// The box of an attribute.
fn flag(key: &str) -> ElementId {
    crate::sidebar::id_of("fg-properties-flag", key)
}

fn is_on(visual: &mut VisualTestContext, key: &str) -> bool {
    glint::by_id(visual, flag(key)).checked() == Some(true)
}

/// Types `name` in the box of the name, as a person does.
pub(super) fn type_name(visual: &mut VisualTestContext, view: &Entity<PropertiesWindow>, name: &str) {
    let input = visual.update(|_, cx| view.read(cx).name_input(cx));
    glint_kit::testing::type_into(visual, &input, name);
    frame(visual);
}

fn typed(visual: &mut VisualTestContext, view: &Entity<PropertiesWindow>) -> String {
    visual.update(|_, cx| view.read(cx).name_input(cx).read(cx).value().to_string())
}

/// Saves, and waits until that is over.
pub(super) fn save(visual: &mut VisualTestContext) {
    glint::click(visual, "fg-properties-save");
    visual.run_until_parked();
}

fn attributes(path: &Path) -> u32 {
    glint_win::files::attributes(path).expect("it is there") & 0b11
}

/// Waits until there are `count` windows. When they stay, it says what the window there couldn't save.
pub(super) fn settle_windows(cx: &TestAppContext, count: usize) {
    let from = std::time::Instant::now();
    while windows(cx) != count {
        if from.elapsed().as_secs() >= 20 {
            let failure = ("fg-properties-failure", 0_usize);
            let why = cx.windows().first().and_then(|&window| {
                let mut visual = VisualTestContext::from_window(window, cx);
                glint::has_id(&mut visual, failure).then(|| label(&mut visual, failure))
            });
            panic!("the windows stay as they are: {why:?}");
        }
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

    told.try_send(Ok(())).expect("sent");
    visual.run_until_parked();
    assert_eq!(windows(cx), 0, "it was closed");
    assert!(ended.get());
}

/// Whoever closes the window while it saves would else take it for saved.
#[gpui_kit::test]
fn a_save_that_fails_keeps_a_window_that_was_closed_meanwhile(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (mut visual, view) = about(cx, &Rc::default(), vec![folder.file("a.txt", 1)]);
    let told = with_a_change(&mut visual, &view);
    glint::click(&mut visual, "fg-properties-save");
    glint::click(&mut visual, "fg-properties-cancel");
    let failure = Failure {
        what: "Name".into(),
        reason: "in use".into(),
    };
    told.try_send(Err(vec![failure])).expect("sent");
    visual.run_until_parked();
    assert_eq!(windows(cx), 1);
    assert_eq!(label(&mut visual, ("fg-properties-failure", 0_usize)), "Name: in use");
    glint::click(&mut visual, "fg-properties-cancel");
    assert_eq!(windows(cx), 0, "now it is known");
}

#[gpui_kit::test]
fn a_save_that_fails_keeps_no_window_once_the_main_one_is_gone(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (mut visual, view) = about(cx, &Rc::default(), vec![folder.file("a.txt", 1)]);
    let told = with_a_change(&mut visual, &view);
    glint::click(&mut visual, "fg-properties-save");
    visual.update(|window, cx| view.update(cx, |view, cx| view.go(window, cx)));
    assert_eq!(windows(cx), 1);
    told.try_send(Err(Vec::from([Failure {
        what: "Name".into(),
        reason: "in use".into(),
    }])))
    .expect("sent");
    visual.run_until_parked();
    assert_eq!(windows(cx), 0);
}

/// Windows renames no folder while something in it is read.
#[gpui_kit::test]
fn nothing_is_written_while_the_window_reads(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    folder.file("one/a.txt", 1);
    let host = Rc::new(FakeHost::default());
    *host.refuses.borrow_mut() = Some("in use".into());
    let (mut visual, view) = about(cx, &host, vec![folder.path().join("one")]);
    let counted = |visual: &mut VisualTestContext| {
        glint::settle(visual, "it is counted", |visual| {
            !glint::has_id(visual, "fg-properties-counting")
        });
        value(visual, "contents")
    };
    assert_eq!(counted(&mut visual), "Contents: 1 file, 0 folders");

    let reading = visual
        .update(|_, cx| view.read(cx).clone_readers())
        .update(&mut visual, |readers, _| readers.begin())
        .expect("free");
    type_name(&mut visual, &view, "two");
    save(&mut visual);
    assert!(reading.stop.load(Ordering::Relaxed), "it is asked to end");
    assert_eq!(host.renames.borrow().len(), 0, "it hasn't ended yet");
    folder.file("one/b.txt", 1);
    drop(reading);
    visual.run_until_parked();
    assert_eq!(host.renames.borrow().len(), 1);
    assert_eq!(counted(&mut visual), "Contents: 2 files, 0 folders", "it goes on after");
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

#[gpui_kit::test]
fn several_items_are_told_together(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let inner = folder.path().join("in");
    fs::create_dir(&inner).expect("made");
    let paths = vec![
        folder.file("a.txt", 1000),
        folder.file("b.txt", 500),
        folder.file(r"in\c.txt", 200),
        inner,
    ];
    let (mut visual, _) = about(cx, &Rc::default(), paths.clone());
    assert_eq!(label(&mut visual, "fg-properties-name"), "3 files, 1 folder");
    assert_eq!(value(&mut visual, "kind"), "Type: Different types");
    assert_eq!(value(&mut visual, "place"), "Location: (multiple values)");
    glint::settle(&mut visual, "it is counted", |visual| {
        !glint::has_id(visual, "fg-properties-counting")
    });
    let total = in_full(1700);
    assert_eq!(
        value(&mut visual, "size"),
        format!("Size: {total}"),
        "c.txt counts once"
    );

    let (mut visual, _) = about(cx, &Rc::default(), paths.into_iter().take(2).collect());
    assert_eq!(label(&mut visual, "fg-properties-name"), "2 files");
    assert!(value(&mut visual, "kind").starts_with("Type: All of type "));
    let place = value(&mut visual, "place");
    assert!(place.starts_with("Location: All in "), "{place}");
}

#[gpui_kit::test]
fn mixed_attributes_stay_mixed_when_saved(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (hidden, shown) = (folder.file("a.txt", 1), folder.file("b.txt", 1));
    glint_win::files::set_attributes(&hidden, 2).expect("set");
    let (mut visual, _) = about(cx, &Rc::default(), vec![hidden.clone(), shown.clone()]);
    assert_eq!(label(&mut visual, flag("hidden")), "Hidden (multiple values)");
    glint::click(&mut visual, flag("read-only"));
    save(&mut visual);
    settle_windows(cx, 0);
    assert_eq!((attributes(&hidden), attributes(&shown)), (3, 1));
}

#[gpui_kit::test]
fn one_failure_does_not_stop_the_others(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (gone, there) = (folder.file("a.txt", 1), folder.file("b.txt", 1));
    let (mut visual, _) = about(cx, &Rc::default(), vec![gone.clone(), there.clone()]);
    glint::click(&mut visual, flag("hidden"));
    fs::remove_file(&gone).expect("removed");
    save(&mut visual);
    let failure = ("fg-properties-failure", 0_usize);
    glint::settle(&mut visual, "it is told", |visual| glint::has_id(visual, failure));
    assert_eq!(attributes(&there), 2);
    assert!(!glint::has_id(&mut visual, ("fg-properties-failure", 1_usize)));
}

#[gpui_kit::test]
fn more_than_five_failures_are_counted(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let paths: Vec<_> = (0..8).map(|n| folder.file(&format!("{n}.txt"), 1)).collect();
    let (mut visual, _) = about(cx, &Rc::default(), paths.clone());
    glint::click(&mut visual, flag("hidden"));
    for path in &paths {
        fs::remove_file(path).expect("removed");
    }
    save(&mut visual);
    let more = "fg-properties-more-failures";
    glint::settle(&mut visual, "it is told", |visual| glint::has_id(visual, more));
    assert_eq!(label(&mut visual, more), "and 3 more");
    assert!(glint::has_id(&mut visual, ("fg-properties-failure", 4_usize)));
    assert!(!glint::has_id(&mut visual, ("fg-properties-failure", 5_usize)));
}

/// A drive that isn't there: nothing in these tests is written to a real one.
fn stick() -> DriveAbout {
    DriveAbout {
        root: r"Q:\".into(),
        label: "Stick".into(),
        letter: 'Q',
        file_system: "exFAT".into(),
        used: 3000,
        free: 1000,
        capacity: 4000,
        network: false,
        disc: false,
        windows: false,
        keeps_rights: false,
    }
}

/// The window about a drive that `about` tells of.
fn about_drive(
    cx: &mut TestAppContext,
    host: &Rc<FakeHost>,
    drive: DriveAbout,
) -> (VisualTestContext, Entity<PropertiesWindow>) {
    let (mut visual, view) = about(cx, host, vec![drive.root.clone()]);
    visual.update(|window, cx| view.update(cx, |view, cx| view.show_drive(drive, window, cx)));
    frame(&mut visual);
    (visual, view)
}

#[gpui_kit::test]
fn a_drive_tells_its_space_and_takes_a_label(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let host = Rc::new(FakeHost::default());
    let (mut visual, view) = about_drive(cx, &host, stick());
    assert_eq!(typed(&mut visual, &view), "Stick", "without its letter");
    assert_eq!(value(&mut visual, "used"), format!("Used space: {}", in_full(3000)));
    assert_eq!(value(&mut visual, "file-system"), "File system: exFAT");
    assert!(glint::has_id(&mut visual, "fg-properties-format"));

    *host.refuses.borrow_mut() = Some(String::new());
    type_name(&mut visual, &view, "Music");
    save(&mut visual);
    let failure = ("fg-properties-failure", 0_usize);
    glint::settle(&mut visual, "it is told", |visual| glint::has_id(visual, failure));
    assert_eq!(typed(&mut visual, &view), "Music");

    *host.refuses.borrow_mut() = None;
    drop(view);
    save(&mut visual);
    settle_windows(cx, 0);
    let asked = (PathBuf::from(r"Q:\"), "Music".to_owned());
    assert_eq!(*host.labels.borrow(), [asked.clone(), asked]);
}

#[gpui_kit::test]
fn a_drive_that_cannot_be_formatted_has_no_button_for_it(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let windows = DriveAbout {
        windows: true,
        ..stick()
    };
    let network = DriveAbout {
        network: true,
        ..stick()
    };
    for (drive, cleans) in [(windows, true), (network, false)] {
        let (mut visual, _) = about_drive(cx, &Rc::default(), drive);
        assert!(!glint::has_id(&mut visual, "fg-properties-format"));
        assert_eq!(glint::has_id(&mut visual, "fg-properties-clean-up"), cleans);
    }
}

/// Windows' window would go with this one, and leave the drive half formatted.
#[gpui_kit::test]
fn the_window_stays_while_its_drive_is_formatted(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let host = Rc::new(FakeHost::default());
    let (mut visual, _) = about_drive(cx, &host, stick());
    glint::click(&mut visual, "fg-properties-format");
    glint::click(&mut visual, "fg-properties-cancel");
    visual.run_until_parked();
    assert_eq!(windows(cx), 1);
    let (letter, closes) = host.formats.borrow_mut().pop().expect("asked for");
    assert_eq!(letter, 'Q');
    drop(closes);
    settle_windows(cx, 0);
}

/// Whether the page says how big the archive at `path` is unpacked, once that is read.
fn unpacked(cx: &mut TestAppContext, path: PathBuf) -> Option<String> {
    let (mut visual, _) = about(cx, &Rc::default(), vec![path]);
    let line = crate::sidebar::id_of("fg-properties-value", "unpacked");
    glint::settle(&mut visual, "it is read", |visual| {
        !glint::has_id(visual, line.clone()) || !value(visual, "unpacked").ends_with("Calculating…")
    });
    glint::has_id(&mut visual, line).then(|| value(&mut visual, "unpacked"))
}

#[gpui_kit::test]
fn an_archive_tells_its_size_unpacked(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    for (name, bytes) in [("a.txt", 5000), ("b.txt", 20), (r"in\c.txt", 10)] {
        folder.file(name, bytes);
    }
    let made = std::process::Command::new(r"C:\Windows\System32\tar.exe")
        .args(["-a", "-c", "-f", "all.zip", "a.txt", "b.txt", "in"])
        .current_dir(folder.path())
        .status();
    assert!(made.expect("run").success());
    let zip = folder.path().join("all.zip");
    let told = format!("Uncompressed size: {}", in_full(5030));
    assert_eq!(unpacked(cx, zip), Some(told));
    assert_eq!(unpacked(cx, folder.path().join("a.txt")), None);
}

#[gpui_kit::test]
fn an_archive_with_hidden_names_has_no_such_line(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let hidden = folder.path().join("hidden.7z");
    let bytes = include_bytes!("../../../glint-core/src/archive/fixtures/encrypted-list.7z");
    fs::write(&hidden, bytes).expect("written");
    assert_eq!(unpacked(cx, hidden), None);
    let broken = folder.file("broken.zip", 100);
    assert_eq!(unpacked(cx, broken), None);
}

#[gpui_kit::test]
fn another_extension_is_asked_about_first(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.file("a.txt", 1);
    let (mut visual, view) = about(cx, &Rc::default(), vec![path.clone()]);
    visual.update(|_, cx| crate::choices::change(cx, |choices| choices.habits.warn_extension = true));
    type_name(&mut visual, &view, "a.md");
    save(&mut visual);
    assert!(
        glint::has_id(&mut visual, "fg-properties-sure"),
        "a program may not open it then"
    );
    glint::click(&mut visual, "fg-properties-not-yet");
    frame(&mut visual);
    assert!(path.exists());
    save(&mut visual);
    drop(view);
    glint::click(&mut visual, "fg-properties-sure");
    settle_windows(cx, 0);
    assert!(folder.path().join("a.md").exists() && !path.exists());
}
