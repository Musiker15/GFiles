//! Files dragged into the window, over its parts and out of it, and tabs dragged along their bar. A drag from outside is
//! handed over as Windows does it: the files come over the window, the pointer moves, they are let go.

use super::menu::{choose, opened};
use super::pairs::{act, bar, beside, folders, pair_of, two_folders};
use super::*;
use fg_views::sidebar::id_of;
use glint_core::fsx::{Drive, DriveKind};
use glint_explorer::explorer::{ArchiveChange, TabId};
use glint_explorer::platform::dragdrop::{Answer, DropAnswers, DropEffect, DropEvent, DropPlace};
use glint_views::drops;
use glint_views::testing::{drag_for, plain_drag};
use glint_win::shell::drag::DropEffect as Effects;
use glint_win::window::drop::Drag;
use gpui_kit::Modifiers;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A drag over the window.
pub(super) struct Dragging {
    paths: Vec<PathBuf>,
    answers: DropAnswers,
}

impl Dragging {
    fn send(&self, visual: &mut VisualTestContext, event: DropEvent) {
        visual.update(|window, cx| drops::dispatch(event, &self.answers, window, cx));
        frame(visual);
    }

    pub(super) fn over(visual: &mut VisualTestContext, paths: &[&str], at: Point<Pixels>) -> Self {
        let dragging = Self {
            paths: paths.iter().map(PathBuf::from).collect(),
            answers: DropAnswers::default(),
        };
        let (paths, x, y) = (dragging.paths.clone(), f32::from(at.x), f32::from(at.y));
        dragging.send(visual, DropEvent::Enter { paths, x, y });
        dragging.to(visual, at);
        dragging
    }

    fn to(&self, visual: &mut VisualTestContext, at: Point<Pixels>) {
        let (x, y) = (f32::from(at.x), f32::from(at.y));
        self.send(visual, DropEvent::Over { x, y });
    }

    pub(super) fn taken(&self) -> bool {
        matches!(self.answers.get(), Answer::Accept(_))
    }

    /// Lets them go with the right button, from a source that allows `allowed`.
    fn drop_right(self, visual: &mut VisualTestContext, at: Point<Pixels>, allowed: Effects) {
        let drag = Drag {
            right_button: true,
            allowed,
            ..plain_drag()
        };
        let (paths, x, y) = (self.paths.clone(), f32::from(at.x), f32::from(at.y));
        self.send(visual, DropEvent::Drop { paths, x, y, drag });
        opened(visual);
    }

    /// Lets them go, with the key held that asks for `effect`, or none.
    pub(super) fn drop(self, visual: &mut VisualTestContext, at: Point<Pixels>, effect: Option<DropEffect>) {
        let drag = effect.map_or_else(plain_drag, drag_for);
        let (paths, x, y) = (self.paths.clone(), f32::from(at.x), f32::from(at.y));
        self.send(visual, DropEvent::Drop { paths, x, y, drag });
    }
}

fn wait(visual: &mut VisualTestContext, ms: u64) {
    visual.executor().advance_clock(Duration::from_millis(ms));
    frame(visual);
}

/// The middle of pane `pane`, below its rows.
fn below(visual: &mut VisualTestContext, pane: usize) -> Point<Pixels> {
    let card = testing::by_id(visual, ("fg-page", pane)).bounds();
    point(card.center().x, card.bottom() - px(60.))
}

fn place(visual: &mut VisualTestContext, what: &str, path: &str) -> Point<Pixels> {
    let key = Location::parse(path).fold_key();
    let id = match what {
        "tile" => id_of("fg-home-tile", &format!("drive/{key}")),
        _ => id_of("fg-side", &format!("drives/{key}")),
    };
    testing::by_id(visual, id).bounds().center()
}

fn tab_at(visual: &mut VisualTestContext, id: TabId) -> Bounds<Pixels> {
    let key = usize::try_from(id.0).expect("it is small");
    testing::by_id(visual, ("fg-tab", key)).bounds()
}

fn drive(path: &str) -> Drive {
    Drive {
        path: path.into(),
        label: String::new(),
        kind: DriveKind::Fixed,
        fs: "NTFS".into(),
        total: 100,
        free: 40,
        usb: false,
        locked: false,
    }
}

/// `C:\x`, `C:\y` and `C:\z` as elsewhere, and a file on another drive.
fn two_drives() -> FakeDisk {
    let disk = two_folders();
    disk.folder("C:\\", vec![folder("C:\\", "x"), folder("C:\\", "y")]);
    disk.folder("D:\\", vec![file("D:\\", "far.txt", 1, 0)]);
    disk.set_drives(vec![drive("C:\\"), drive("D:\\")]);
    disk
}

fn open_with_drives(cx: &mut TestAppContext, disk: &FakeDisk, path: &str) -> VisualTestContext {
    let mut visual = open(cx, disk, path);
    act(&mut visual, |e, cx| e.refresh_drives(cx).detach());
    visual
}

/// File Explorer's rule: on the same drive it moves, from another it copies; Ctrl copies and Shift moves.
#[gpui_kit::test]
fn files_dropped_from_another_app_are_copied_or_moved_as_windows_does(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for (from, held, stays) in [
        ("C:\\y\\why.txt", None, false),
        ("D:\\far.txt", None, true),
        ("C:\\y\\why.txt", Some(DropEffect::Copy), true),
        ("D:\\far.txt", Some(DropEffect::Move), false),
    ] {
        let disk = two_drives();
        let mut visual = open(cx, &disk, "C:\\x");
        let at = below(&mut visual, 0);
        let dragging = Dragging::over(&mut visual, &[from], at);
        assert!(dragging.taken(), "{from}");
        dragging.drop(&mut visual, at, held);
        let name = from.rsplit('\\').next().unwrap_or_default();
        assert!(disk.exists(&format!("C:\\x\\{name}")), "{from}");
        assert_eq!(disk.exists(from), stays, "{from}, {held:?}");
    }
}

/// A test window is no window to Windows, so the drag fails before it starts, and says so: it was asked for.
#[gpui_kit::test]
fn dragging_from_the_grid_offers_the_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "ctrl-shift-4");
    let from = visual.update(|window, cx| {
        glint_kit::stage::spot_of(0, Path::new("C:\\x\\beta.md"), window, cx)
            .expect("it is on screen")
            .center()
    });
    visual.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    for step in [20., 60.] {
        visual.simulate_mouse_move(
            from + point(px(step), px(step)),
            MouseButton::Left,
            Modifiers::default(),
        );
        frame(&mut visual);
    }
    testing::settle(&mut visual, "the failure is told", |visual| {
        testing::notices(visual) == 1
    });
}

#[gpui_kit::test]
fn a_drag_to_the_other_pane_moves_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = two_folders();
    let mut visual = open(cx, &disk, "C:\\x");
    beside(&mut visual, "C:\\y");
    let at = below(&mut visual, 1);
    let dragging = Dragging::over(&mut visual, &["C:\\x\\beta.md"], at);
    assert!(dragging.taken());
    dragging.drop(&mut visual, at, None);
    assert!(disk.exists("C:\\y\\beta.md") && !disk.exists("C:\\x\\beta.md"));
}

#[gpui_kit::test]
fn a_drop_on_a_sidebar_folder_goes_into_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = two_drives();
    let mut visual = open_with_drives(cx, &disk, "C:\\x");
    let at = place(&mut visual, "side", "D:\\");
    let dragging = Dragging::over(&mut visual, &["C:\\x\\beta.md"], at);
    assert!(dragging.taken());
    dragging.drop(&mut visual, at, None);
    assert!(disk.exists("D:\\beta.md") && disk.exists("C:\\x\\beta.md"));
    assert_eq!(shown(&mut visual), "C:\\x", "the folder isn't opened by it");
}

#[gpui_kit::test]
fn a_drop_on_a_tile_of_the_home_page_goes_into_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = two_drives();
    let mut visual = open_with_drives(cx, &disk, "");
    let at = place(&mut visual, "tile", "D:\\");
    let dragging = Dragging::over(&mut visual, &["C:\\x\\beta.md"], at);
    assert!(dragging.taken());
    dragging.drop(&mut visual, at, None);
    assert!(disk.exists("D:\\beta.md"));
}

#[gpui_kit::test]
fn a_drop_on_a_tab_goes_into_its_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = two_folders();
    let mut visual = open(cx, &disk, "C:\\x");
    act(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\y")), cx));
    let first = bar(&mut visual)[0];
    let at = tab_at(&mut visual, first).center();
    let dragging = Dragging::over(&mut visual, &["C:\\y\\why.txt"], at);
    assert!(dragging.taken());
    dragging.drop(&mut visual, at, None);
    assert!(disk.exists("C:\\x\\why.txt"));
    wait(&mut visual, 1500);
    assert_eq!(
        shown(&mut visual),
        "C:\\y",
        "let go before its time: the tab stays behind"
    );
}

#[gpui_kit::test]
fn a_closed_row_opens_after_half_a_second(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open_with_drives(cx, &two_drives(), "C:\\x");
    let at = place(&mut visual, "side", "D:\\");
    let elsewhere = below(&mut visual, 0);
    // What the fake sources say of a folder's folders: that they can't be read. A row says so once it is open.
    let opened = |visual: &mut VisualTestContext| testing::has(visual, "Can't open this folder");
    let dragging = Dragging::over(&mut visual, &["C:\\x\\beta.md"], at);
    wait(&mut visual, 400);
    assert!(!opened(&mut visual));
    // Gone from it and back: the time starts again.
    dragging.to(&mut visual, elsewhere);
    dragging.to(&mut visual, at);
    wait(&mut visual, 400);
    assert!(!opened(&mut visual));
    wait(&mut visual, 200);
    assert!(opened(&mut visual));
    // Held on, it doesn't close again.
    wait(&mut visual, 1000);
    dragging.to(&mut visual, at + point(px(2.), px(0.)));
    wait(&mut visual, 1000);
    assert!(opened(&mut visual));
}

#[gpui_kit::test]
fn a_folded_section_opens_after_half_a_second(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open_with_drives(cx, &two_drives(), "C:\\x");
    let title = id_of("fg-side", "drives");
    let at = testing::by_id(&mut visual, title.clone()).bounds().center();
    testing::press_at(&mut visual, at, 1);
    frame(&mut visual);
    let drive = id_of("fg-side", &format!("drives/{}", Location::parse("D:\\").fold_key()));
    assert!(!testing::has_id(&mut visual, drive.clone()));
    let at = testing::by_id(&mut visual, title).bounds().center();
    let dragging = Dragging::over(&mut visual, &["C:\\x\\beta.md"], at);
    assert!(!dragging.taken());
    wait(&mut visual, 600);
    assert!(testing::has_id(&mut visual, drive));
}

#[gpui_kit::test]
fn a_tab_comes_forward_after_1300_ms(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    act(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\y")), cx));
    let first = bar(&mut visual)[0];
    let at = tab_at(&mut visual, first).center();
    let dragging = Dragging::over(&mut visual, &["C:\\y\\why.txt"], at);
    wait(&mut visual, 1200);
    assert_eq!(shown(&mut visual), "C:\\y");
    // The drag leaves the window, and comes back: the time starts again.
    dragging.send(&mut visual, DropEvent::Leave);
    wait(&mut visual, 200);
    assert_eq!(shown(&mut visual), "C:\\y");
    let _again = Dragging::over(&mut visual, &["C:\\y\\why.txt"], at);
    wait(&mut visual, 1200);
    assert_eq!(shown(&mut visual), "C:\\y");
    wait(&mut visual, 200);
    assert_eq!(shown(&mut visual), "C:\\x");
}

/// Review focus 3: the home page, an archive, the folder they are in, the folder itself and one in it.
#[gpui_kit::test]
fn nothing_is_dropped_where_it_cannot_go(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = two_drives();
    disk.archive_folder(
        "C:\\z\\old.rar",
        "C:\\z\\old.rar",
        vec![file("C:\\z\\old.rar", "in.txt", 1, 0)],
    );
    let refused = |visual: &mut VisualTestContext, path: &str, at: Point<Pixels>, why: &str| {
        let before = disk.ops().len();
        let dragging = Dragging::over(visual, &[path], at);
        assert!(!dragging.taken(), "{why}");
        // Windows hands no refused drop over; were it to, nothing would be done.
        dragging.drop(visual, at, None);
        assert_eq!(disk.ops().len(), before, "{why}");
        assert_eq!(testing::notices(visual), 0, "{why}");
    };

    let mut visual = open_with_drives(cx, &disk, "");
    let at = below(&mut visual, 0);
    refused(&mut visual, "C:\\x\\beta.md", at, "the home page is no folder");
    let at = place(&mut visual, "tile", "C:\\");
    refused(&mut visual, "C:\\x", at, "it is in that drive's top already");
    let at = place(&mut visual, "side", "C:\\");
    refused(&mut visual, "C:\\x", at, "so says the sidebar");
    let home = bar(&mut visual)[0];
    let at = tab_at(&mut visual, home).center();
    refused(&mut visual, "C:\\x\\beta.md", at, "the home page's tab");

    let mut visual = open(cx, &disk, "C:\\x");
    let at = below(&mut visual, 0);
    refused(&mut visual, "C:\\x\\beta.md", at, "it is in this folder already");
    refused(&mut visual, "C:\\x", at, "a folder doesn't go into itself");
    let front = bar(&mut visual)[0];
    let at = tab_at(&mut visual, front).center();
    refused(&mut visual, "C:\\x", at, "nor by its tab");
    act(&mut visual, |e, cx| {
        e.navigate(Location::parse("C:\\x\\docs"), NavOptions::default(), cx);
    });
    let at = below(&mut visual, 0);
    refused(&mut visual, "C:\\x", at, "nor into a folder in it");
    let at = tab_at(&mut visual, front).center();
    refused(&mut visual, "C:\\x", at, "nor there by the tab");

    act(&mut visual, |e, cx| {
        e.navigate(Location::parse("C:\\z\\old.rar"), NavOptions::default(), cx);
    });
    assert_eq!(folders(&mut visual), ["C:\\z\\old.rar"]);
    let at = below(&mut visual, 0);
    refused(&mut visual, "C:\\x\\beta.md", at, "nothing changes in this one");
    let at = tab_at(&mut visual, front).center();
    refused(&mut visual, "C:\\x\\beta.md", at, "by its tab too");
}

fn drag_tab(visual: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    visual.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    for at in [from + (to - from) / 4., from + (to - from) / 2., to] {
        visual.simulate_mouse_move(at, MouseButton::Left, Modifiers::default());
        frame(visual);
    }
    visual.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    frame(visual);
}

#[gpui_kit::test]
fn tabs_are_put_in_order_by_dragging(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        let mut visual = open_in(cx, &two_folders(), "C:\\x", rtl);
        for path in ["C:\\y", "C:\\z"] {
            act(&mut visual, |e, cx| e.new_tab(Some(Location::parse(path)), cx));
        }
        let [a, b, c] = bar(&mut visual)[..] else {
            panic!("three tabs")
        };
        // Past the middle of the last one, to its far side.
        let (from, last) = (tab_at(&mut visual, a), tab_at(&mut visual, c));
        let far = if rtl {
            last.left() + px(40.)
        } else {
            last.right() - px(40.)
        };
        let start = point(from.center().x, from.center().y);
        drag_tab(&mut visual, start, point(far, start.y));
        assert_eq!(bar(&mut visual), [b, c, a], "right to left: {rtl}");
        assert_eq!(shown(&mut visual), "C:\\x", "the one dragged comes to the front");
        // And back to the first place.
        let (from, first) = (tab_at(&mut visual, a).center(), tab_at(&mut visual, b));
        let near = if rtl {
            first.right() - px(20.)
        } else {
            first.left() + px(20.)
        };
        drag_tab(&mut visual, from, point(near, from.y));
        testing::set_rtl(false);
        assert_eq!(bar(&mut visual), [a, b, c], "right to left: {rtl}");
    }
}

#[gpui_kit::test]
fn a_split_tab_keeps_its_second_pane_when_moved(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    beside(&mut visual, "C:\\y");
    let split = bar(&mut visual)[0];
    act(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\z")), cx));
    let other = bar(&mut visual)[1];
    let (from, to) = (tab_at(&mut visual, split).center(), tab_at(&mut visual, other));
    drag_tab(&mut visual, from, point(to.right() - px(40.), from.y));
    assert_eq!(bar(&mut visual), [other, split]);
    assert!(pair_of(&mut visual, split).is_some());
    assert_eq!(folders(&mut visual), ["C:\\x", "C:\\y"]);
}

/// A drag of files on the same drive moves them everywhere else.
#[gpui_kit::test]
fn a_drop_into_an_archive_copies_and_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = two_drives();
    let zip = "C:\\z\\pack.zip";
    disk.archive_folder(zip, zip, vec![folder(zip, "docs"), file(zip, "in.txt", 1, 0)]);
    disk.archive_folder(&format!("{zip}\\docs"), zip, Vec::new());
    let mut visual = open(cx, &disk, zip);
    let front = bar(&mut visual)[0];
    let row = testing::by_id(&mut visual, ("file-row", 0usize)).bounds().center();
    let places = [below(&mut visual, 0), tab_at(&mut visual, front).center(), row];
    for (at, folder) in places.into_iter().zip(["", "", "docs"]) {
        let before = disk.archive_changes().len();
        let dragging = Dragging::over(&mut visual, &["C:\\x\\beta.md"], at);
        let answer = dragging.answers.get();
        assert!(
            matches!(&answer, Answer::Accept(under) if under.place == DropPlace::Archive),
            "{before}, {folder}: {answer:?}"
        );
        dragging.drop(&mut visual, at, None);
        let changes = disk.archive_changes();
        assert_eq!(changes.len(), before + 1, "{folder}");
        let Some((
            _,
            ArchiveChange::Put {
                paths, folder: into, ..
            },
        )) = changes.last()
        else {
            panic!("{changes:?}");
        };
        assert_eq!(
            (paths.as_slice(), into.as_str()),
            (&[PathBuf::from("C:\\x\\beta.md")][..], folder)
        );
        // Its name is free again.
        disk.archive_folder(zip, zip, vec![folder_of(zip), file(zip, "in.txt", 1, 0)]);
    }
    assert!(disk.exists("C:\\x\\beta.md"));
    assert_eq!(disk.ops().len(), 0, "Windows copies and moves nothing");
}

fn folder_of(zip: &str) -> FileEntry {
    folder(zip, "docs")
}

const ALL: [&str; 3] = ["Copy here", "Move here", "Create shortcut here"];

/// Files of `C:\y` and of `D:` let go with the right button in `C:\x`.
#[gpui_kit::test]
fn the_right_button_asks_what_happens_to_the_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let from = "C:\\y\\why.txt";
    // The choice, whether the file is in the new folder and whether it is still in the old one.
    let choices = [
        ("Copy here", true, true),
        ("Move here", true, false),
        ("Cancel", false, true),
    ];
    for (choice, comes, stays) in choices {
        let disk = two_drives();
        let mut visual = open(cx, &disk, "C:\\x");
        let at = below(&mut visual, 0);
        let dragging = Dragging::over(&mut visual, &[from], at);
        dragging.drop_right(&mut visual, at, Effects::COPY | Effects::MOVE | Effects::LINK);
        for row in ALL {
            assert!(testing::has(&mut visual, row), "{row}");
        }
        assert!(disk.exists(from) && !disk.exists("C:\\x\\why.txt"), "nothing yet");
        choose(&mut visual, choice);
        assert!(!testing::has(&mut visual, "Move here"), "the menu is closed");
        let now = (disk.exists("C:\\x\\why.txt"), disk.exists(from));
        assert_eq!(now, (comes, stays), "{choice}");
    }
}

/// Another program's temporary files may only be copied.
#[gpui_kit::test]
fn the_right_button_offers_only_what_the_source_allows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_drives(), "C:\\x");
    let at = below(&mut visual, 0);
    let dragging = Dragging::over(&mut visual, &["C:\\y\\why.txt"], at);
    dragging.drop_right(&mut visual, at, Effects::COPY);
    assert_eq!(ALL.map(|row| testing::has(&mut visual, row)), [true, false, false]);
    // Esc closes it, and nothing happens later: the next drop with the left button asks nothing.
    press(&mut visual, "escape");
    let dragging = Dragging::over(&mut visual, &["D:\\far.txt"], at);
    dragging.drop(&mut visual, at, None);
    opened(&mut visual);
    assert!(!testing::has(&mut visual, "Copy here"));
}

#[gpui_kit::test]
fn the_right_button_asks_on_a_sidebar_folder_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = two_drives();
    let mut visual = open_with_drives(cx, &disk, "C:\\x");
    let at = place(&mut visual, "row", "D:\\");
    let dragging = Dragging::over(&mut visual, &["C:\\y\\why.txt"], at);
    dragging.drop_right(&mut visual, at, Effects::COPY | Effects::MOVE);
    choose(&mut visual, "Move here");
    assert!(disk.exists("D:\\why.txt") && !disk.exists("C:\\y\\why.txt"));
}

/// A picture of a web page, or an attachment of a mail: another program makes the file once it is let go here.
#[gpui_kit::test]
fn files_without_a_path_go_into_folders_and_nowhere_else(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = two_drives();
    disk.promise_files(&["photo.jpg"]);
    let mut visual = open_with_drives(cx, &disk, "");
    let tile = place(&mut visual, "tile", "D:\\");
    let side = place(&mut visual, "side", "C:\\");
    for (count, (at, made)) in [(tile, "D:\\photo.jpg"), (side, "C:\\photo.jpg")]
        .into_iter()
        .enumerate()
    {
        let dragging = Dragging::over(&mut visual, &["photo.jpg"], at);
        assert!(dragging.taken(), "{made}");
        // Nobody can move what isn't there yet.
        dragging.drop(&mut visual, at, Some(DropEffect::Move));
        visual.run_until_parked();
        assert!(disk.exists(made), "{made}");
        assert_eq!(disk.unstaged().len(), count + 1, "{made}");
    }

    act(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\y")), cx));
    let tab = bar(&mut visual)[1];
    let tab = tab_at(&mut visual, tab).center();
    let dragging = Dragging::over(&mut visual, &["photo.jpg"], tab);
    assert!(dragging.taken());
    dragging.drop(&mut visual, tab, None);
    visual.run_until_parked();
    assert!(disk.exists("C:\\y\\photo.jpg"));

    act(&mut visual, |e, cx| {
        e.new_tab(Some(Location::Place(glint_model::location::Place::RecycleBin)), cx);
    });
    let bin = bar(&mut visual)[2];
    let bin = tab_at(&mut visual, bin).center();
    press(&mut visual, "alt-b");
    let shelf = testing::by_id(&mut visual, "fg-shelf").bounds().center();
    for (at, what) in [(bin, "the Recycle Bin"), (shelf, "the Shelf")] {
        assert!(!Dragging::over(&mut visual, &["photo.jpg"], at).taken(), "{what}");
    }
}

#[gpui_kit::test]
fn an_item_of_the_recycle_bin_is_dropped_on_a_folder_and_not_on_the_shelf(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = two_drives();
    let mut visual = open_with_drives(cx, &disk, "C:\\x");
    press(&mut visual, "end");
    press(&mut visual, "delete");
    act(&mut visual, |e, cx| {
        let bin = Location::Place(glint_model::location::Place::RecycleBin);
        e.navigate(bin, NavOptions::default(), cx);
    });
    let kept = read(&mut visual, |e| {
        let entries = e.active_tab().expect("the tab").entries();
        glint_model::paths::into_text(&entries[0].path)
    });
    press(&mut visual, "alt-b");
    let own = bar(&mut visual)[0];
    let own = tab_at(&mut visual, own).center();
    let shelf = testing::by_id(&mut visual, "fg-shelf").bounds().center();
    for (at, what) in [(own, "the Recycle Bin"), (shelf, "the Shelf")] {
        assert!(!Dragging::over(&mut visual, &[&kept], at).taken(), "{what}");
    }
    let side = place(&mut visual, "side", "D:\\");
    let dragging = Dragging::over(&mut visual, &[&kept], side);
    assert!(dragging.taken());
    // Whatever button and key it is let go with.
    dragging.drop_right(&mut visual, side, Effects::MOVE | Effects::COPY);
    visual.run_until_parked();
    assert!(disk.exists("D:\\beta.md"));
    assert_eq!(disk.bin_names(), [""; 0]);
}
