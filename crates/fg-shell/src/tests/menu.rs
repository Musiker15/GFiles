//! The context menus: where they open, in which pane they act and on what, and what their commands do to the disk.

use super::pairs::{act, beside, folders, two_folders};
use super::*;
use fg_views::sidebar::id_of;
use glint_core::fsx::{Drive, DriveKind};
use glint_explorer::explorer::tags::{self, Backend};
use glint_explorer::explorer::{ClipboardMode, CompressFormat, JobKind, NewKind};
use glint_explorer::platform::dragdrop::Offer;
use glint_model::marks::{Change, Home, NotMarked, Outcome};
use glint_model::paths::RECYCLE_BIN;
use glint_views::components::menus::{self, MenuEvent};
use glint_views::drops::STARTED;
use gpui_kit::Modifiers;
use gpui_kit::test::TestQueryExt;
use std::path::{Path, PathBuf};

pub(super) fn right_click(visual: &mut VisualTestContext, at: Point<Pixels>) {
    visual.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    visual.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    opened(visual);
}

/// A menu waits a breath for what is being found out about its item.
pub(super) fn opened(visual: &mut VisualTestContext) {
    visual.executor().advance_clock(std::time::Duration::from_millis(60));
    frame(visual);
}

fn row(visual: &mut VisualTestContext, at: usize) -> Point<Pixels> {
    testing::by_id(visual, ("file-row", at)).bounds().center()
}

/// Where pane `pane` draws `path`.
pub(super) fn spot(visual: &mut VisualTestContext, pane: usize, path: &Path) -> Point<Pixels> {
    visual.update(|window, cx| {
        glint_kit::stage::spot_of(pane, path, window, cx)
            .expect("it is on screen")
            .center()
    })
}

/// Chooses the row `name` of the open menu by typing it: the command bar has buttons of the same names.
pub(super) fn choose(visual: &mut VisualTestContext, name: &str) {
    for letter in name.chars() {
        visual.update(|window, cx| window.input(&letter.to_string(), cx));
    }
    visual.run_until_parked();
    press(visual, "enter");
}

/// The middle of pane `pane`, below its rows.
fn below(visual: &mut VisualTestContext, pane: usize) -> Point<Pixels> {
    let card = testing::by_id(visual, ("fg-page", pane)).bounds();
    point(card.center().x, card.bottom() - px(60.))
}

fn run(visual: &mut VisualTestContext, event: MenuEvent) {
    visual.update(|_, cx| menus::run(event, cx));
    frame(visual);
}

fn selected(visual: &mut VisualTestContext) -> Vec<PathBuf> {
    read(visual, Explorer::selected_paths)
}

#[gpui_kit::test]
fn a_right_click_selects_and_opens_the_items_menu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for key in ["ctrl-shift-1", "ctrl-shift-4"] {
        let mut visual = open(cx, &disk(), "C:\\x");
        press(&mut visual, key);
        // The tiles have rows of their own; the last item is where End goes.
        press(&mut visual, "end");
        let last = selected(&mut visual);
        press(&mut visual, "home");
        let at = spot(&mut visual, 0, &last[0]);
        right_click(&mut visual, at);
        assert_eq!(selected(&mut visual), last, "{key}");
        assert!(testing::has(&mut visual, "Item menu"), "{key}");
        press(&mut visual, "escape");
        assert!(!testing::has(&mut visual, "Item menu"));
    }
}

#[gpui_kit::test]
fn a_right_click_beside_the_items_opens_the_folders_menu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for key in ["ctrl-shift-1", "ctrl-shift-4"] {
        let mut visual = open(cx, &disk(), "C:\\x");
        press(&mut visual, key);
        press(&mut visual, "end");
        assert_eq!(selected(&mut visual).len(), 1, "{key}");
        let at = below(&mut visual, 0);
        right_click(&mut visual, at);
        assert!(testing::has(&mut visual, "Folder menu"), "{key}");
        assert!(selected(&mut visual).is_empty(), "{key}: nothing is selected any more");
    }
}

/// Windows' own menu opens then, which a test can't show: at least ours stays away.
#[gpui_kit::test]
fn with_shift_it_isnt_ours(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for key in ["ctrl-shift-1", "ctrl-shift-4"] {
        let mut visual = open(cx, &disk(), "C:\\x");
        press(&mut visual, key);
        let at = below(&mut visual, 0);
        visual.simulate_mouse_down(at, MouseButton::Right, Modifiers::shift());
        visual.simulate_mouse_up(at, MouseButton::Right, Modifiers::shift());
        opened(&mut visual);
        assert!(!testing::has(&mut visual, "Folder menu"), "{key}");
    }
}

#[gpui_kit::test]
fn a_part_of_the_path_has_the_menu_of_its_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let first = testing::by_id(&mut visual, ("address-crumb", 0_usize))
        .bounds()
        .center();
    right_click(&mut visual, first);
    assert!(testing::has(&mut visual, "Folder menu"));
    assert!(testing::has(&mut visual, "Open in new tab"));
    assert_eq!(shown(&mut visual), "C:\\x", "nothing is opened by it");
}

/// The settings are a tab on This PC, which they cover.
#[gpui_kit::test]
fn this_pc_can_be_opened_from_its_menu_while_the_settings_are_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "");
    let menu_of_home = |visual: &mut VisualTestContext| {
        let shell = WINDOW.with_borrow(|window| window.as_ref().and_then(WeakEntity::upgrade));
        visual.update(|window, cx| {
            let host = shell.expect("the window").read(cx).menus.clone();
            host.update(cx, |menus, cx| {
                menus.open_folder_menu(&Location::default(), point(px(100.), px(100.)), window, cx);
            });
        });
        opened(visual);
        testing::has(visual, "Open in new tab")
    };
    assert!(!menu_of_home(&mut visual), "it is open");
    press(&mut visual, "escape");
    visual.update(|window, cx| crate::settings_tab::open(None, window, cx));
    frame(&mut visual);
    assert!(menu_of_home(&mut visual));
}

#[gpui_kit::test]
fn the_menu_key_opens_it_at_the_selection(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for key in ["shift-f10", "menu"] {
        let mut visual = open(cx, &disk(), "C:\\x");
        press(&mut visual, "end");
        press(&mut visual, key);
        opened(&mut visual);
        assert!(testing::has(&mut visual, "Item menu"), "{key}");
    }
}

#[gpui_kit::test]
fn the_sidebar_and_the_home_page_have_a_menu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    disk.set_drives(vec![Drive {
        path: "C:\\".into(),
        label: "System".into(),
        kind: DriveKind::Fixed,
        fs: "NTFS".into(),
        total: 100,
        free: 40,
        usb: false,
        locked: false,
    }]);
    let mut visual = open(cx, &disk, "");
    act(&mut visual, |e, cx| e.refresh_drives(cx).detach());
    let key = Location::parse("C:\\").fold_key();
    let id = id_of("fg-home-tile", &format!("drive/{key}"));
    let tile = testing::by_id(&mut visual, id).bounds().center();
    right_click(&mut visual, tile);
    assert!(testing::has(&mut visual, "Folder menu"));
    press(&mut visual, "escape");
    let place = testing::by_id(&mut visual, id_of("fg-side", &format!("drives/{key}")))
        .bounds()
        .center();
    right_click(&mut visual, place);
    assert!(testing::has(&mut visual, "Folder menu"));
    assert_eq!(shown(&mut visual), "", "the place isn't opened by it");
    press(&mut visual, "escape");
    // With the keyboard: the row it is on. The section is folded and opened again to get there.
    for _ in 0..2 {
        visual.update(|window, cx| window.click(id_of("fg-side", "drives"), cx));
        frame(&mut visual);
    }
    press(&mut visual, "shift-f10");
    opened(&mut visual);
    assert!(
        testing::has(&mut visual, "Hide Drives"),
        "a section's title has its own"
    );
    press(&mut visual, "escape");
    press(&mut visual, "down");
    for key in ["shift-f10", "menu"] {
        press(&mut visual, key);
        opened(&mut visual);
        assert!(testing::has(&mut visual, "Folder menu"), "{key}");
        press(&mut visual, "escape");
    }
}

/// Review focus 2: the pane that was clicked, though the other one had the keyboard.
#[gpui_kit::test]
fn a_menu_acts_in_the_pane_it_was_opened_in(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = two_folders();
    let mut visual = open(cx, &disk, "C:\\x");
    beside(&mut visual, "C:\\y");
    act(&mut visual, |e, cx| e.focus_pane(0, cx));
    press(&mut visual, "end");
    let other = spot(&mut visual, 1, Path::new("C:\\y\\why.txt"));
    right_click(&mut visual, other);
    assert_eq!(selected(&mut visual), [PathBuf::from("C:\\y\\why.txt")]);
    choose(&mut visual, "Delete");
    assert!(!disk.exists("C:\\y\\why.txt"));
    assert_eq!(
        disk.names("C:\\x").len(),
        3,
        "the other pane keeps what it had selected"
    );
}

/// Review focus 2: a paste that ends while the menu is open selects what it brought, which the menu wasn't opened on.
#[gpui_kit::test]
fn a_menu_acts_on_what_was_selected_when_it_opened(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let mut visual = open(cx, &disk, "C:\\x");
    let at = row(&mut visual, 1);
    right_click(&mut visual, at);
    let meant = selected(&mut visual);
    act(&mut visual, |e, cx| {
        e.select_only(Some(Path::new("C:\\x\\beta.md")), cx);
    });
    assert_ne!(meant, [PathBuf::from("C:\\x\\beta.md")]);
    choose(&mut visual, "Delete");
    assert!(disk.exists("C:\\x\\beta.md"));
    assert!(!disk.names("C:\\x").iter().any(|name| meant[0].ends_with(name)));
    // Once it is closed, the selection is free again.
    act(&mut visual, |e, cx| {
        e.select_only(Some(Path::new("C:\\x\\beta.md")), cx);
    });
    assert_eq!(selected(&mut visual), [PathBuf::from("C:\\x\\beta.md")]);
}

#[gpui_kit::test]
fn restoring_from_the_recycle_bin(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let mut visual = open(cx, &disk, "C:\\x");
    press(&mut visual, "end");
    press(&mut visual, "delete");
    assert!(!disk.exists("C:\\x\\beta.md"));
    act(&mut visual, |e, cx| {
        e.navigate(Location::parse(RECYCLE_BIN), NavOptions::default(), cx);
    });
    act(&mut visual, |e, cx| {
        let rows = e.active_tab().map(|tab| tab.rows.clone()).unwrap_or_default();
        e.select_all(&rows, cx);
    });
    let paths = selected(&mut visual);
    assert_eq!(paths.len(), 1);
    run(&mut visual, MenuEvent::Restore { paths });
    assert!(disk.exists("C:\\x\\beta.md"));
    assert_eq!(disk.bin_names(), [""; 0]);
}

fn with_something_in_the_bin(cx: &mut TestAppContext) -> (FakeDisk, VisualTestContext) {
    let disk = disk();
    let mut visual = open(cx, &disk, "C:\\x");
    press(&mut visual, "end");
    press(&mut visual, "delete");
    assert_eq!(disk.bin_names().len(), 1);
    (disk, visual)
}

#[gpui_kit::test]
fn emptying_the_recycle_bin_asks_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (disk, mut visual) = with_something_in_the_bin(cx);
    run(&mut visual, MenuEvent::EmptyRecycleBin);
    assert!(asked(&mut visual));
    assert_eq!(disk.bin_names().len(), 1, "not before the answer");
    visual.update(|window, cx| window.click("confirm-ok", cx));
    frame(&mut visual);
    assert_eq!(disk.bin_names(), [""; 0]);
}

#[gpui_kit::test]
fn cancelling_leaves_it_full(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (disk, mut visual) = with_something_in_the_bin(cx);
    run(&mut visual, MenuEvent::EmptyRecycleBin);
    visual.update(|window, cx| window.click("confirm-cancel", cx));
    frame(&mut visual);
    assert!(!asked(&mut visual));
    assert_eq!(disk.bin_names().len(), 1);
}

#[gpui_kit::test]
fn pasting_into_a_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let mut visual = open(cx, &disk, "C:\\x");
    disk.set_clipboard(&["C:\\x\\beta.md"], ClipboardMode::Copy);
    let folder = PathBuf::from("C:\\x\\docs");
    run(&mut visual, MenuEvent::PasteInto { folder });
    assert_eq!(disk.names("C:\\x\\docs"), ["beta.md"]);
    assert!(disk.exists("C:\\x\\beta.md"));
}

#[gpui_kit::test]
fn making_a_text_document(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    disk.set_new_kinds(vec![NewKind {
        ext: ".txt".into(),
        name: "Text Document".into(),
        icon: None,
        by_app: false,
    }]);
    let mut visual = open(cx, &disk, "C:\\x");
    // The kinds are read when they are first asked for.
    act(&mut visual, |e, cx| {
        e.new_kinds(cx);
    });
    run(&mut visual, MenuEvent::NewTextDocument);
    assert!(disk.exists("C:\\x\\New Text Document.txt"), "{:?}", disk.names("C:\\x"));
}

#[gpui_kit::test]
fn packing_and_unpacking(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    disk.folder("C:\\z", vec![file("C:\\z", "old.zip", 9, 0)]);
    disk.archive_contents("C:\\z\\old.zip", &[("in.txt", 3)]);
    let mut visual = open(cx, &disk, "C:\\x");
    let paths = vec!["C:\\x\\beta.md".to_string()];
    let format = CompressFormat::Zip;
    run(
        &mut visual,
        MenuEvent::Compress {
            paths: paths.clone(),
            format,
        },
    );
    assert_eq!(disk.compressions().len(), 1);
    // The options are asked for, and nothing is packed before.
    run(&mut visual, MenuEvent::CompressWithOptions { paths });
    assert!(asked(&mut visual));
    assert_eq!(disk.compressions().len(), 1);
    press(&mut visual, "escape");
    act(&mut visual, |e, cx| {
        e.navigate(Location::parse("C:\\z"), NavOptions::default(), cx);
    });
    let path = PathBuf::from("C:\\z\\old.zip");
    run(&mut visual, MenuEvent::ExtractHere { path });
    assert_eq!(disk.extracted_to().len(), 1);
}

#[gpui_kit::test]
fn copying_to_the_other_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = two_folders();
    let mut visual = open(cx, &disk, "C:\\x");
    beside(&mut visual, "C:\\y");
    act(&mut visual, |e, cx| e.focus_pane(0, cx));
    let paths = vec![PathBuf::from("C:\\x\\beta.md")];
    let kind = JobKind::Copy;
    run(&mut visual, MenuEvent::CopyToOtherPane { paths, kind });
    assert!(disk.exists("C:\\y\\beta.md") && disk.exists("C:\\x\\beta.md"));
}

/// Marks that are only written down.
#[derive(Default)]
struct Written(Mutex<Vec<(Vec<String>, Change)>>);

impl Backend for Written {
    fn read(&self, paths: Vec<String>) -> tags::Fut<Vec<Vec<String>>> {
        Box::pin(async move { Ok(vec![Vec::new(); paths.len()]) })
    }

    fn set(&self, _: Vec<String>, _: Vec<String>, _: Vec<String>) -> tags::Fut<Vec<(String, NotMarked)>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn set_marks(&self, paths: Vec<String>, change: Change) -> tags::Fut<Vec<Outcome>> {
        let mut written = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        written.push((paths.clone(), change.clone()));
        let outcome = |path| Outcome {
            path,
            before: glint_model::marks::Marks::default(),
            after: Ok((change.apply(&glint_model::marks::Marks::default()), Home::Stream)),
        };
        let outcomes = paths.into_iter().map(outcome).collect();
        Box::pin(async move { Ok(outcomes) })
    }
}

#[gpui_kit::test]
fn labels_and_tags(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let written = Arc::new(Written::default());
    visual.update(|_, cx| tags::init_with(cx, written.clone()));
    let paths = vec!["C:\\x\\beta.md".to_string()];
    let label = visual.update(|_, cx| glint_explorer::state::settings(cx).labels[0].name.clone());
    let set = MenuEvent::SetLabel {
        paths: paths.clone(),
        label: Some(label),
    };
    run(&mut visual, set);
    testing::settle(&mut visual, "the label is written", |_| {
        !written.0.lock().unwrap_or_else(PoisonError::into_inner).is_empty()
    });
    let first = written.0.lock().unwrap_or_else(PoisonError::into_inner)[0].0.clone();
    assert_eq!(first, paths);
    run(&mut visual, MenuEvent::EditTags { paths });
    assert!(asked(&mut visual), "the tags are asked for");
}

#[gpui_kit::test]
fn search_here_opens_the_folder_and_its_search_box(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let folder = "C:\\x\\docs".to_string();
    run(&mut visual, MenuEvent::SearchText { folder });
    assert_eq!(folders(&mut visual), ["C:\\x\\docs"]);
    visual.update(|window, cx| window.input("q", cx));
    frame(&mut visual);
    assert!(
        read(&mut visual, |e| e.selected_paths().is_empty()),
        "typing doesn't reach the files"
    );
}

#[gpui_kit::test]
fn the_menu_mirrors_right_to_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open_in(cx, &disk(), "C:\\x", true);
    let at = row(&mut visual, 0);
    right_click(&mut visual, at);
    let menu = visual.update(|window, _| window.find_all_by_role(Role::Menu)[0].bounds());
    testing::set_rtl(false);
    assert!(
        (menu.right() - at.x).abs() < px(8.),
        "it opens to the left of the pointer: {menu:?} {at:?}"
    );
}

/// Whether the menu of the first file, and that of its folder, have the entry "Copy path".
fn have_copy_path(visual: &mut VisualTestContext) -> [bool; 2] {
    press(visual, "end");
    let last = selected(visual);
    let at = spot(visual, 0, &last[0]);
    let beside = below(visual, 0);
    [at, beside].map(|at| {
        right_click(visual, at);
        assert!(testing::has(visual, "Item menu") || testing::has(visual, "Folder menu"));
        let has = testing::has(visual, "Copy path");
        press(visual, "escape");
        has
    })
}

#[gpui_kit::test]
fn an_entry_that_is_left_out_goes_at_once_and_comes_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    visual.update(|_, cx| choices::change(cx, |choices| choices.toolbar = false));
    frame(&mut visual);
    assert_eq!(have_copy_path(&mut visual), [true, true]);
    let leave_out = |visual: &mut VisualTestContext, words: &[&str]| {
        let words = words.iter().map(ToString::to_string).collect();
        visual.update(|_, cx| choices::change(cx, |choices| choices.menu_left_out = words));
        frame(visual);
    };
    // A word of a later version changes nothing.
    leave_out(&mut visual, &["later"]);
    assert_eq!(have_copy_path(&mut visual), [true, true]);
    leave_out(&mut visual, &["copy-path", "later"]);
    assert_eq!(have_copy_path(&mut visual), [false, false]);
    leave_out(&mut visual, &[]);
    assert_eq!(have_copy_path(&mut visual), [true, true]);
}

/// How many commands the palette has for each of some words.
fn in_the_palette(visual: &mut VisualTestContext) -> Vec<usize> {
    press(visual, "ctrl-shift-p");
    let counts = [
        "Open in Terminal",
        "path",
        "tab",
        "window",
        "pin",
        "compress",
        "copy",
        "tags",
    ]
    .map(|words| {
        visual.update(|window, cx| glint_views::components::palette::type_query(words, window, cx));
        frame(visual);
        (0_usize..200)
            .take_while(|at| testing::has_id(visual, ("palette-item", *at)))
            .count()
    });
    press(visual, "escape");
    counts.to_vec()
}

#[gpui_kit::test]
fn the_palette_keeps_every_command(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "end");
    let before = in_the_palette(&mut visual);
    assert!(before[0] > 0, "{before:?}");
    let all = menus::Optional::ALL.map(|one| one.key().to_string()).into();
    visual.update(|_, cx| choices::change(cx, |choices| choices.menu_left_out = all));
    assert_eq!(in_the_palette(&mut visual), before);
}

/// As in File Explorer: the button may still turn out to drag.
#[gpui_kit::test]
fn the_menu_opens_when_the_right_button_is_let_go(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for key in ["ctrl-shift-1", "ctrl-shift-4"] {
        let mut visual = open(cx, &disk(), "C:\\x");
        press(&mut visual, key);
        let beside = below(&mut visual, 0);
        let item = spot(&mut visual, 0, Path::new("C:\\x\\beta.md"));
        for (at, menu) in [(item, "Item menu"), (beside, "Folder menu")] {
            visual.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
            opened(&mut visual);
            assert!(!testing::has(&mut visual, menu), "{key}: the button is down");
            visual.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
            opened(&mut visual);
            assert!(testing::has(&mut visual, menu), "{key}");
            press(&mut visual, "escape");
        }
    }
}

#[gpui_kit::test]
fn the_right_button_drags_what_is_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let item = Path::new("C:\\x\\beta.md");
    let from = spot(&mut visual, 0, item);
    STARTED.with(|started| started.borrow_mut().clear());
    visual.simulate_mouse_down(from, MouseButton::Right, Modifiers::default());
    let to = from + point(px(30.), px(0.));
    visual.simulate_mouse_move(to, MouseButton::Right, Modifiers::default());
    visual.simulate_mouse_up(to, MouseButton::Right, Modifiers::default());
    opened(&mut visual);
    let started = STARTED.with(|started| started.borrow().clone());
    assert_eq!(started, [(vec![item.to_path_buf()], Offer::Any)]);
    assert!(!testing::has(&mut visual, "Item menu"));
}

/// Beside the items nothing can be dragged, so the hand may shake.
#[gpui_kit::test]
fn the_folders_menu_opens_however_far_the_pointer_went(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let from = below(&mut visual, 0);
    visual.simulate_mouse_down(from, MouseButton::Right, Modifiers::default());
    let to = from + point(px(20.), px(0.));
    visual.simulate_mouse_move(to, MouseButton::Right, Modifiers::default());
    visual.simulate_mouse_up(to, MouseButton::Right, Modifiers::default());
    opened(&mut visual);
    assert!(testing::has(&mut visual, "Folder menu"));
}

/// Esc ends the drag, and the button is still down.
#[gpui_kit::test]
fn letting_go_after_a_drag_with_the_right_button_opens_no_menu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for key in ["ctrl-shift-1", "ctrl-shift-4", "ctrl-shift-6"] {
        let mut visual = open(cx, &disk(), "C:\\x");
        press(&mut visual, key);
        let from = spot(&mut visual, 0, Path::new("C:\\x\\beta.md"));
        let beside = below(&mut visual, 0);
        for to in [beside, from] {
            visual.simulate_mouse_down(from, MouseButton::Right, Modifiers::default());
            visual.simulate_mouse_move(beside, MouseButton::Right, Modifiers::default());
            visual.simulate_mouse_up(to, MouseButton::Right, Modifiers::default());
            opened(&mut visual);
            let menus = ["Item menu", "Folder menu"].map(|menu| testing::has(&mut visual, menu));
            assert_eq!(menus, [false, false], "{key}");
        }
    }
}
