//! The window on a fake disk: Files' regions where Files has them, the home page and the list, Glint's keys, the
//! status line, notices, what is kept, folders that can't be shown, long paths, the mirror.

use crate::restore_guard::Restore;
use crate::window::{FilesWindow, Parts};
use fg_views::choices;
use fg_views::home::HomePage;
use fg_views::nav_toolbar::NavToolbar;
use fg_views::sidebar::FilesSidebar;
use fg_views::sources::{CloudFolder, LibraryPlace, Marked, Sources};
use glint_core::queue::{JobState, JobView};
use glint_explorer::core_bridge::{self, CoreEvent};
use glint_explorer::explorer::fake::{FakeDisk, file, folder};
use glint_explorer::explorer::{self, Explorer, ExplorerEvent, Fut, LaunchTarget, NavOptions, Notice};
use glint_explorer::persistence;
use glint_explorer::platform::secondary;
use glint_kit::kit::prelude::*;
use glint_model::entries::FileEntry;
use glint_model::location::Location;
use glint_model::store::AppState;
use glint_views::components::address_bar::AddressBar;
use glint_views::components::copy_queue::{Command, CopyQueue, SendError, Service};
use glint_views::components::file_grid::thumbnail::{self, ThumbSource};
use glint_views::testing;
use glint_win::shell::network::Device;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::path::Path;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};

mod about;
mod answering;
mod archives;
mod background;
mod commands;
mod connections;
mod database;
mod devices;
mod drives;
mod drops;
mod extensions;
mod file_actions;
mod finds;
mod from_files;
mod git;
mod groups;
mod info;
mod integration;
mod keys;
mod launches;
mod locked;
mod look;
mod menu;
mod network;
mod on_disk;
mod own_index;
mod pairs;
mod pdf;
mod previews;
mod profiles;
mod properties;
mod quick;
mod rules;
mod session;
mod settings;
mod shelf;
mod side_tabs;
mod split;
mod terminal;
mod unsaved;
mod updates;
mod views;
mod window;

thread_local! {
    /// Where the next window opened gets its thumbnails; none without one.
    static THUMBS: std::cell::RefCell<Option<Rc<dyn ThumbSource>>> = const { std::cell::RefCell::new(None) };
    /// What the next window opened has kept from last time; nothing without one.
    static SAVED: std::cell::RefCell<Option<AppState>> = const { std::cell::RefCell::new(None) };
    /// The dialog of a program that the window answers.
    static ASKED: std::cell::RefCell<Option<glint_core::file_dialog::Asked>> = const { std::cell::RefCell::new(None) };
    /// What of it the next window opened brings back; all without one.
    static RESTORE: std::cell::RefCell<Option<Restore>> = const { std::cell::RefCell::new(None) };
    /// The file the next windows opened read their look from; none keeps nothing.
    static LOOK: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
    /// The window opened last.
    static WINDOW: std::cell::RefCell<Option<WeakEntity<FilesWindow>>> = const { std::cell::RefCell::new(None) };
    /// What has a tag, whichever it is.
    static MARKED: std::cell::RefCell<Marked> = std::cell::RefCell::default();
    /// The Git of the next window opened; none finds no repository.
    static GIT: std::cell::RefCell<Option<Arc<dyn crate::git::Backend>>> = const { std::cell::RefCell::new(None) };
    /// The cloud folders of the next window opened.
    static CLOUD: std::cell::RefCell<Vec<CloudFolder>> = const { std::cell::RefCell::new(Vec::new()) };
    /// What is on the network.
    static DEVICES: std::cell::RefCell<Vec<Device>> = const { std::cell::RefCell::new(Vec::new()) };
    /// How often it was looked for.
    static NETWORK_LOOKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// How often `OneDrive` was started.
    static ONE_DRIVE_STARTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// How often the recent files were asked for.
    static RECENT_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Nothing pinned, no cloud, nothing recent.
struct NoSources;

impl Sources for NoSources {
    fn pinned(&self) -> Fut<Option<Vec<Location>>> {
        Box::pin(std::future::ready(Some(Vec::new())))
    }
    fn pin(&self, _: &Location, _: bool) -> Fut<Result<(), String>> {
        Box::pin(std::future::ready(Ok(())))
    }
    fn cloud(&self) -> Fut<Vec<CloudFolder>> {
        Box::pin(std::future::ready(CLOUD.with_borrow(Clone::clone)))
    }
    fn start_one_drive(&self, _: bool) -> Fut<Result<(), String>> {
        ONE_DRIVE_STARTS.with(|starts| starts.set(starts.get() + 1));
        Box::pin(std::future::ready(Ok(())))
    }
    fn libraries(&self) -> Fut<Vec<LibraryPlace>> {
        Box::pin(std::future::ready(Vec::new()))
    }
    fn folders(&self, _: &Location, _: bool) -> Fut<Option<Vec<(String, Location)>>> {
        Box::pin(std::future::ready(None))
    }
    fn recent(&self) -> Fut<Vec<FileEntry>> {
        RECENT_READS.with(|reads| reads.set(reads.get() + 1));
        Box::pin(std::future::ready(Vec::new()))
    }
    fn clear_recent(&self) -> Fut<Result<(), String>> {
        Box::pin(std::future::ready(Ok(())))
    }
    fn marked(&self, _: &str, _: usize, _: bool, _: Vec<String>) -> Fut<Marked> {
        Box::pin(std::future::ready(MARKED.with_borrow(Clone::clone)))
    }
    fn devices(&self) -> async_channel::Receiver<Result<Device, String>> {
        NETWORK_LOOKS.with(|looks| looks.set(looks.get() + 1));
        let (tell, heard) = async_channel::unbounded();
        for device in DEVICES.with_borrow(Clone::clone) {
            tell.try_send(Ok(device)).expect("the channel is open");
        }
        heard
    }
}

/// No repository anywhere.
struct NoGit;

impl crate::git::Backend for NoGit {
    fn installed(&self) -> bool {
        false
    }
    fn version(&self) -> Option<String> {
        None
    }
    fn editors(&self) -> Vec<(&'static str, &'static str)> {
        Vec::new()
    }
    fn look(&self, _: &Path) -> Option<crate::git::Look> {
        None
    }
    fn current(&self, _: &fg_git::Repo) -> Result<Option<fg_git::Branch>, fg_git::Error> {
        Ok(None)
    }
    fn branches(&self, _: &fg_git::Repo) -> Result<Vec<fg_git::Branch>, fg_git::Error> {
        Ok(Vec::new())
    }
    fn uncommitted(&self, _: &fg_git::Repo) -> Result<usize, fg_git::Error> {
        Ok(0)
    }
    fn act(
        &self,
        _: &fg_git::Repo,
        _: &crate::git::Act,
        _: &std::sync::atomic::AtomicBool,
        _: &mut dyn FnMut(fg_git::Progress),
    ) -> Result<fg_git::Moved, fg_git::Error> {
        Err(fg_git::Error::Stopped)
    }
    fn init(&self, _: &Path) -> Result<(), fg_git::Error> {
        Err(fg_git::Error::Stopped)
    }
    fn clone_repo(
        &self,
        _: &fg_git::Clone,
        _: &std::sync::atomic::AtomicBool,
        _: &mut dyn FnMut(fg_git::Progress),
    ) -> Result<(), fg_git::Error> {
        Err(fg_git::Error::Stopped)
    }
}

/// The queue without core: its jobs come as core's events.
struct NoQueue;

impl Service for NoQueue {
    fn jobs(&self) -> Pin<Box<dyn Future<Output = Vec<JobView>> + Send>> {
        Box::pin(std::future::ready(Vec::new()))
    }
    fn send(&self, _: Command) -> Pin<Box<dyn Future<Output = Result<(), SendError>> + Send>> {
        Box::pin(std::future::ready(Ok(())))
    }
}

fn open_in(cx: &mut TestAppContext, disk: &FakeDisk, path: &str, rtl: bool) -> VisualTestContext {
    let target = LaunchTarget {
        path: Location::parse(path),
        select: None,
    };
    open_on(cx, disk, vec![target], rtl)
}

fn open_on(cx: &mut TestAppContext, disk: &FakeDisk, targets: Vec<LaunchTarget>, rtl: bool) -> VisualTestContext {
    cx.update(testing::init);
    // After the kit's start, which sets left to right whatever Windows speaks.
    testing::set_rtl(rtl);
    cx.update(|cx| {
        let saved = SAVED.take();
        let first = saved.is_none();
        persistence::init_with(cx, saved.unwrap_or_default());
        if first {
            crate::first_start(cx);
        }
        explorer::init_with(cx, disk.source());
        crate::remember(RESTORE.take().unwrap_or(Restore::Session), cx);
        if let Some(source) = THUMBS.take() {
            thumbnail::init_with(cx, source);
        }
        fg_theme::init(cx);
        crate::keys::set();
        glint_kit::actions::init(cx);
        crate::look_like_files(cx);
        crate::about::init(cx);
        crate::kept::init(cx);
        crate::settings_tab::init(cx);
        crate::properties::init(cx);
        crate::database::init(cx);
        crate::previews::init(cx);
        crate::pairs::init(cx);
        crate::drives::init(cx);
        crate::commands::init(cx);
        crate::file_actions::rows::init(cx);
        crate::git::columns::init();
        crate::on_disk::init(cx);
        // Never the one of this PC.
        crate::git::init_with(GIT.take().unwrap_or_else(|| Arc::new(NoGit)), cx);
        // Never Windows' own window.
        cx.set_global(crate::drives::Formats(|_, _, _| Task::ready(())));
        cx.set_global(crate::drives::Unlocks(|_, _| Task::ready(Ok(false))));
        crate::look::init_at(cx, LOOK.take());
        if let Some(asked) = ASKED.take() {
            glint_explorer::platform::file_dialog::answer(cx, asked);
        }
    });
    let source = disk.source();
    let (mut visual, files) = testing::open_window(cx, |window, cx| {
        let address = cx.new(|cx| AddressBar::with_source(source, window, cx));
        let parts = Parts {
            nav: cx.new(|cx| NavToolbar::with_address(address, cx)),
            sidebar: cx.new(|cx| FilesSidebar::with_sources(Rc::new(NoSources), window, cx)),
            home: Rc::new(|window, cx| cx.new(|cx| HomePage::with_sources(Rc::new(NoSources), window, cx))),
            queue: cx.new(|cx| CopyQueue::with_service(Arc::new(NoQueue), None, cx)),
        };
        cx.new(|cx| FilesWindow::with_parts(parts, window, cx))
    });
    WINDOW.set(Some(files.downgrade()));
    visual.update(|window, _| window.activate_window());
    frame(&mut visual);
    // As `crate::open` does: the window is there, on nothing yet, and then the first folder is asked for.
    let task = TestAppContext::update(&visual, |cx| crate::first_folders(targets, cx));
    visual.foreground_executor().block_test(task);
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
    disk.folder("C:\\one", vec![file("C:\\one", "only.txt", 1, 0)]);
    disk
}

#[gpui_kit::test]
fn the_window_has_files_regions_where_files_has_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let [tabs, nav, side, commands] =
        ["fg-tabs", "fg-nav", "fg-sidebar", "fg-command-bar"].map(|id| testing::bounds_of(&mut visual, id));
    let [page, status] = ["fg-page", "fg-status"].map(|id| testing::by_id(&mut visual, (id, 0usize)).bounds());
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

/// Ctrl+Tab in the order the tabs were used: the way through them ends when Ctrl is let go, or another window has the
/// keyboard then.
#[gpui_kit::test]
fn ctrl_tab_by_use_ends_when_ctrl_is_let_go(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    glint_model::habits::set_habits(glint_model::habits::Habits {
        tabs_by_use: true,
        ..glint_model::habits::habits()
    });
    for _ in 0..2 {
        press(&mut visual, "ctrl-t");
    }
    let tabs = read(&mut visual, |e| e.panes()[0].tabs.clone());
    let front = |visual: &mut VisualTestContext| read(visual, Explorer::active_tab_id);
    let hold = |visual: &mut VisualTestContext, control: bool| {
        visual.simulate_modifiers_change(Modifiers {
            control,
            ..Modifiers::default()
        });
    };
    hold(&mut visual, true);
    press(&mut visual, "ctrl-tab");
    assert_eq!(front(&mut visual), tabs[1]);
    press(&mut visual, "ctrl-tab");
    assert_eq!(front(&mut visual), tabs[0], "one further back while Ctrl is held");
    hold(&mut visual, false);
    hold(&mut visual, true);
    press(&mut visual, "ctrl-tab");
    assert_eq!(front(&mut visual), tabs[2], "and back to where it began");
    // Let go in another window, which this one doesn't hear.
    visual.deactivate_window();
    visual.update(|window, _| window.activate_window());
    frame(&mut visual);
    press(&mut visual, "ctrl-tab");
    assert_eq!(front(&mut visual), tabs[0]);
}

/// From the palette, say, no key is held that could be let go: each time goes to the tab used before.
#[gpui_kit::test]
fn the_next_tab_by_use_without_a_key_is_the_one_used_before(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    glint_model::habits::set_habits(glint_model::habits::Habits {
        tabs_by_use: true,
        ..glint_model::habits::habits()
    });
    for _ in 0..2 {
        press(&mut visual, "ctrl-t");
    }
    let tabs = read(&mut visual, |e| e.panes()[0].tabs.clone());
    for tab in [tabs[1], tabs[2], tabs[1]] {
        visual.update(|window, cx| window.dispatch_action(Box::new(glint_kit::actions::NextTab), cx));
        frame(&mut visual);
        assert_eq!(read(&mut visual, Explorer::active_tab_id), tab);
    }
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
            visual.update(|window, cx| window.click("fg-tool-CopyItem", cx));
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
        testing::by_id(visual, ("fg-status", 0usize))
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
fn the_status_line_counts_files_and_folders(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let said = |visual: &mut VisualTestContext| {
        let line = testing::by_id(visual, ("fg-status", 0usize));
        line.label().unwrap_or_default().to_string()
    };
    visual.update(|_, cx| choices::change(cx, |choices| choices.files_and_folders = true));
    frame(&mut visual);
    for (folder, count) in [
        ("C:\\x", "2 files, 1 folder"),
        ("C:\\one", "1 file, 0 folders"),
        ("C:\\x\\docs", "0 items"),
    ] {
        pairs::act(&mut visual, |e, cx| {
            e.navigate(Location::parse(folder), NavOptions::default(), cx);
        });
        frame(&mut visual);
        assert_eq!(said(&mut visual), count, "{folder}");
    }
}

/// The one file of `C:\x` that is renamed here gets another extension, by Enter or by Tab.
#[gpui_kit::test]
fn no_keeps_the_name_and_yes_renames(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for (key, answer, renamed) in [
        ("enter", "rename-no", false),
        ("enter", "escape", false),
        ("enter", "rename-yes", true),
        ("tab", "escape", false),
        ("tab", "rename-no", false),
        ("tab", "rename-yes", true),
    ] {
        let disk = disk();
        let mut visual = open(cx, &disk, "C:\\x");
        press(&mut visual, "home");
        press(&mut visual, "down");
        press(&mut visual, "f2");
        frame(&mut visual);
        // The name without its extension is selected.
        press(&mut visual, "ctrl-a");
        visual.simulate_input("alpha.md");
        press(&mut visual, key);
        frame(&mut visual);
        assert!(asked(&mut visual), "{key}");
        assert!(disk.exists("C:\\x\\alpha.txt"));
        if answer == "escape" {
            press(&mut visual, "escape");
        } else {
            visual.update(|window, cx| window.click(answer, cx));
        }
        frame(&mut visual);
        assert!(!asked(&mut visual), "{key} and {answer}: asked once");
        assert_eq!(disk.exists("C:\\x\\alpha.md"), renamed, "{key} and {answer}");
        let box_on = read(&mut visual, |e| e.active_tab().and_then(|tab| tab.renaming.clone()));
        let expected = match (key, renamed) {
            ("tab", true) => Some("C:\\x\\beta.md"),
            ("tab", false) => Some("C:\\x\\alpha.txt"),
            _ => None,
        };
        assert_eq!(box_on.as_deref(), expected.map(Path::new), "{key} and {answer}");
        if key == "tab" && !renamed {
            // The box has the keyboard again, with what was typed.
            press(&mut visual, "enter");
            frame(&mut visual);
            assert!(asked(&mut visual), "it can be tried again");
        }
    }
}

/// Before a folder is read there is no count of its items, and "0 items" would be said of one that has some.
#[gpui_kit::test]
fn the_status_line_counts_nothing_before_the_folder_is_read(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let mut visual = open(cx, &disk, "C:\\x");
    let held = disk.hold("C:\\x\\docs");
    // In a tab of its own: one that has shown a folder keeps its rows until the next one is read.
    pairs::act(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\x\\docs")), cx));
    let mut line = || {
        testing::by_id(&mut visual, ("fg-status", 0usize))
            .label()
            .map(String::from)
            .unwrap_or_default()
    };
    assert_eq!(line(), "");
    drop(held);
    frame(&mut visual);
    let line = testing::by_id(&mut visual, ("fg-status", 0usize));
    assert_eq!(line.label(), Some("0 items"), "it is empty");
}

/// A run that can't keep what is changed says so, and until it is closed.
#[gpui_kit::test]
fn a_run_that_saves_nothing_says_why(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    TestAppContext::update(&visual, |cx| {
        persistence::init_unsaved(cx, &[persistence::Unsaved::ReadOnly]);
        crate::notices::settings_trouble(cx);
    });
    frame(&mut visual);
    assert_eq!(testing::notices(&mut visual), 1);
    let (title, words) = crate::notices::unsaved_words(persistence::Unsaved::ReadOnly);
    assert_eq!(title.as_ref(), "Changes won't be saved");
    assert!(words.contains("can't write in"), "{words}");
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

#[gpui_kit::test]
fn a_file_that_is_only_online_offers_to_start_onedrive(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let mut online = file("C:\\x", "report.txt", 1, 0);
    online.attrs |= glint_model::entries::attr::RECALL_ON_DATA_ACCESS;
    disk.folder("C:\\x", vec![online]);
    CLOUD.set(vec![CloudFolder {
        name: "OneDrive".into(),
        path: Some("C:\\x".into()),
        off: true,
    }]);
    let mut visual = open(cx, &disk, "C:\\x");
    assert!(
        testing::has_id(&mut visual, ("fg-cloud-bar", 0_usize)),
        "over the files"
    );
    press(&mut visual, "home");
    press(&mut visual, "enter");
    assert_eq!(testing::notices(&mut visual), 1);
    visual.update(|window, cx| window.click("fg-start-onedrive", cx));
    frame(&mut visual);
    // The notice slides away.
    visual.executor().advance_clock(std::time::Duration::from_secs(1));
    frame(&mut visual);
    CLOUD.take();
    assert_eq!((ONE_DRIVE_STARTS.take(), testing::notices(&mut visual)), (1, 0));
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
    let page = testing::by_id(&mut visual, ("fg-page", 0usize)).bounds();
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

fn asked(visual: &mut VisualTestContext) -> bool {
    visual.update(WindowExt::has_active_dialog)
}

/// Closing the window ends the process, and with it a delete or a copy that still runs: it is asked first, whichever
/// way the window is closed.
#[gpui_kit::test]
fn closing_with_work_running_is_asked_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for by_key in [Some("ctrl-w"), Some("ctrl-shift-w"), None] {
        let disk = disk();
        let mut visual = open(cx, &disk, "C:\\x");
        let hold = disk.hold_ops();
        press(&mut visual, "end");
        press(&mut visual, "delete");
        assert_eq!(read(&mut visual, Explorer::busy_count), 1);
        let before = visual.windows().len();
        if let Some(keys) = by_key {
            press(&mut visual, keys);
        } else {
            assert!(!visual.simulate_close(), "the window's X closes nothing yet");
            frame(&mut visual);
        }
        assert!(asked(&mut visual), "by key: {by_key:?}");
        assert_eq!(visual.windows().len(), before);
        visual.update(|window, cx| window.click("confirm-ok", cx));
        visual.run_until_parked();
        assert_eq!(visual.windows().len(), before - 1, "yes closes it");
        drop(hold);
    }
}

#[gpui_kit::test]
fn closing_with_nothing_running_asks_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    assert!(visual.simulate_close());
}

/// From the home page to a folder, by the sidebar, the history or a tab: the arrows and Enter work at once.
#[gpui_kit::test]
fn the_files_have_the_keyboard_after_the_home_page(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "");
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            e.navigate(Location::parse("C:\\x"), NavOptions::default(), cx);
        });
    });
    frame(&mut visual);
    press(&mut visual, "home");
    press(&mut visual, "enter");
    assert_eq!(shown(&mut visual), "C:\\x\\docs");
}

/// A second window is a secondary one: it neither writes the saved state nor sweeps the archives' copies.
#[gpui_kit::test]
fn another_window_is_started_as_a_secondary_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let started: Arc<Mutex<Vec<secondary::Spawn>>> = Arc::default();
    let log = started.clone();
    visual.update(|_, cx| {
        secondary::use_spawner(
            cx,
            Arc::new(move |spawn| {
                log.lock().unwrap_or_else(PoisonError::into_inner).push(spawn.clone());
                Ok(())
            }),
        );
    });
    press(&mut visual, "ctrl-n");
    let started = started.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let window = started.first().map(|spawn| secondary::parse(spawn.args.clone()));
    let folder = window.and_then(Result::ok).flatten().map(|window| window.folder);
    assert_eq!(folder, Some(Location::parse("C:\\x")), "{started:?}");
}

/// What a secondary window changed in Settings would be lost, so it leaves them to the first, and says so when that one
/// doesn't answer.
#[gpui_kit::test]
fn a_secondary_window_leaves_settings_to_the_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let secondary = secondary::as_secondary(secondary::window_on("C:\\x"));
    visual.update(|_, cx| secondary::use_main_ask(cx, Arc::new(|_| false)));
    press(&mut visual, "ctrl-,");
    assert!(!asked(&mut visual));
    assert_eq!(testing::notices(&mut visual), 1);
    drop(secondary);
}

/// With "Copy and move with Glint's queue" on, a name that is taken is asked about in the queue's panel, and a job
/// that waits there counts as work.
#[gpui_kit::test]
fn the_copy_queue_opens_when_something_is_queued(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let job = JobView {
        id: 1,
        state: JobState::Asking,
        sources: vec!["C:\\x\\alpha.txt".into()],
        dest: "D:\\".into(),
        ..Default::default()
    };
    visual.update(|_, cx| {
        core_bridge::emit(cx, CoreEvent::CopyQueue(vec![job]));
        explorer::explorer(cx).update(cx, |_, cx| cx.emit(ExplorerEvent::QueueOpened));
    });
    frame(&mut visual);
    assert!(testing::has_id(&mut visual, "copy-queue"));
    press(&mut visual, "ctrl-w");
    assert!(asked(&mut visual), "a queued job is work too");
}

#[gpui_kit::test]
fn enter_on_many_files_asks_and_then_opens_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let files = (0..12).map(|n| file("C:\\x", &format!("{n:02}.txt"), 1, 0)).collect();
    disk.folder("C:\\x", files);
    let mut visual = open(cx, &disk, "C:\\x");
    press(&mut visual, "ctrl-a");
    press(&mut visual, "enter");
    assert!(asked(&mut visual));
    // The fake disk knows no app for the files, so each try to open one is told.
    let tried = Rc::new(std::cell::RefCell::new(0));
    let count = tried.clone();
    let _watch = visual.update(|_, cx| {
        cx.subscribe(&explorer::explorer(cx), move |_, event: &ExplorerEvent, _| {
            if let ExplorerEvent::Notice(Notice::CouldNotOpenFile { .. }) = event {
                *count.borrow_mut() += 1;
            }
        })
    });
    visual.update(|window, cx| window.click("confirm-ok", cx));
    frame(&mut visual);
    assert_eq!(*tried.borrow(), 12);
}

/// In the Recycle Bin, Delete asks, and only about what is selected.
#[gpui_kit::test]
fn delete_in_the_recycle_bin_asks_about_the_selection_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let mut visual = open(cx, &disk, "C:\\x");
    press(&mut visual, "ctrl-a");
    press(&mut visual, "delete");
    assert_eq!(disk.bin_names().len(), 3);
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            e.navigate(
                Location::parse(glint_model::paths::RECYCLE_BIN),
                NavOptions::default(),
                cx,
            );
        });
    });
    frame(&mut visual);
    press(&mut visual, "home");
    let kept = read(&mut visual, |e| e.selected_paths().len());
    assert_eq!(kept, 1);
    press(&mut visual, "delete");
    assert!(asked(&mut visual));
    visual.update(|window, cx| window.click("confirm-ok", cx));
    frame(&mut visual);
    assert_eq!(disk.bin_names().len(), 2);
}

/// The toolbar's Refresh reads the home page again as F5 does.
#[gpui_kit::test]
fn the_toolbars_refresh_reads_the_home_page_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "");
    let before = RECENT_READS.with(std::cell::Cell::get);
    visual.update(|window, cx| window.click("fg-nav-refresh", cx));
    frame(&mut visual);
    assert!(RECENT_READS.with(std::cell::Cell::get) > before);
}

#[gpui_kit::test]
fn the_window_has_files_corners(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _visual = open(cx, &disk(), "C:\\x");
    let size = |corner: glint_kit::theme::size::Corner| corner.pixels();
    assert_eq!(size(glint_kit::theme::size::RADIUS_ROW), px(4.));
    assert_eq!(size(glint_kit::theme::size::RADIUS_SHEET), px(8.));
}

#[gpui_kit::test]
fn files_keys_are_bound_once_and_every_command_of_ours_is_answered(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let mut seen = std::collections::HashSet::new();
    for binding in glint_kit::actions::bindings() {
        assert!(seen.insert((binding.keys, binding.context)), "{:?} twice", binding.keys);
    }
    for binding in crate::keys::FILES {
        let action = (binding.action)();
        if action.name().starts_with("gfiles::") {
            assert!(
                visual.update(|window, cx| window.is_action_available(&*action, cx)),
                "nothing answers {}",
                action.name()
            );
        }
    }
    let shown = glint_views::components::command_bar::keys_of(&glint_kit::actions::GridView);
    assert_eq!(shown.as_deref(), Some("Ctrl+Shift+4"), "menus show Files' key");
}

#[gpui_kit::test]
fn ctrl_b_hides_the_sidebar_and_ctrl_shift_b_the_command_bar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    for (key, id) in [("ctrl-b", "fg-sidebar"), ("ctrl-shift-b", "fg-command-bar")] {
        press(&mut visual, key);
        assert!(!testing::has_id(&mut visual, id), "{key} hides {id}");
        press(&mut visual, key);
        assert!(testing::has_id(&mut visual, id), "{key} brings {id} back");
    }
}

#[gpui_kit::test]
fn paths_are_copied_with_quotes_one_to_a_line(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "end");
    press(&mut visual, "shift-up");
    press(&mut visual, "ctrl-alt-c");
    let text = visual.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(text.as_deref(), Some("\"C:\\x\\alpha.txt\"\r\n\"C:\\x\\beta.md\""));
}

/// Files' rule: into the one folder selected, into the folder shown with nothing selected, and nowhere else.
#[gpui_kit::test]
fn paste_into_selection_needs_one_folder_or_nothing_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for (select, wanted) in [("home", 1), ("end", 0)] {
        let disk = disk();
        let mut visual = open(cx, &disk, "C:\\x");
        press(&mut visual, "end");
        press(&mut visual, "ctrl-c");
        press(&mut visual, select);
        press(&mut visual, "ctrl-shift-v");
        assert_eq!(disk.ops().len(), wanted, "{select}: {:?}", disk.ops());
        if wanted == 1 {
            assert!(
                format!("{:?}", disk.ops()).contains("C:\\\\x\\\\docs"),
                "{:?}",
                disk.ops()
            );
        }
    }
}
