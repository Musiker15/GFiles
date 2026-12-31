//! The tab bar: named tabs in a tab list, opening, closing, many tabs, long names, right to left.

use crate::tab_bar::{TabBar, asked_for, place_of_start};
use crate::testing::{frame, on_explorer, open};
use glint_explorer::explorer::{
    self,
    fake::{FakeDisk, file, folder},
};
use glint_explorer::platform::secondary;
use glint_kit::kit::prelude::Role;
use glint_model::location::Location;
use glint_model::mosaic::{Side, Spot};
use glint_model::paths;
use glint_views::testing as glint;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{MouseButton, TestAppContext, VisualTestContext, px};

fn disk() -> FakeDisk {
    let disk = FakeDisk::new();
    disk.folder("C:\\x", vec![folder("C:\\x", "docs"), file("C:\\x", "a.txt", 1, 0)]);
    disk.folder("C:\\x\\docs", vec![]);
    disk
}

fn tab_ids(visual: &mut VisualTestContext) -> Vec<u32> {
    visual.update(|_, cx| {
        let explorer = explorer::explorer(cx);
        let explorer = explorer.read(cx);
        explorer
            .panes()
            .first()
            .map(|pane| pane.tabs.iter().map(|id| id.0).collect())
            .unwrap_or_default()
    })
}

fn tab_id(id: u32) -> (&'static str, usize) {
    ("fg-tab", usize::try_from(id).unwrap_or_default())
}

#[gpui_kit::test]
fn each_tab_is_a_named_tab_in_a_tab_list(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _bar) = open(cx, &disk(), "C:\\x", false, TabBar::new);
    on_explorer(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\x\\docs")), cx));
    assert_eq!(glint::by_id(&mut visual, "fg-tabs").role(), Some(Role::TabList));
    let ids = tab_ids(&mut visual);
    assert_eq!(ids.len(), 2);
    let first = glint::by_id(&mut visual, tab_id(ids[0]));
    let second = glint::by_id(&mut visual, tab_id(ids[1]));
    assert_eq!(first.role(), Some(Role::Tab));
    assert_eq!(first.label(), Some("x"));
    assert_eq!(second.label(), Some("docs"));
    assert_eq!(second.selected(), Some(true), "the new tab is the one shown");
    assert_ne!(first.selected(), Some(true));
}

/// `C:\\a\\src`, `C:\\b\\src` and `C:\\b\\doc` in tabs, the last of them shown.
fn three_folders(cx: &mut TestAppContext) -> VisualTestContext {
    let disk = FakeDisk::new();
    for path in ["C:\\a\\src", "C:\\b\\src", "C:\\b\\doc"] {
        disk.folder(path, vec![]);
    }
    let (mut visual, _bar) = open(cx, &disk, "C:\\a\\src", false, TabBar::new);
    for path in ["C:\\b\\src", "C:\\b\\doc"] {
        on_explorer(&mut visual, |e, cx| e.new_tab(Some(Location::parse(path)), cx));
        frame(&mut visual);
    }
    visual
}

fn labels(visual: &mut VisualTestContext) -> Vec<String> {
    let ids = tab_ids(visual);
    let label = |id| glint::by_id(visual, tab_id(id)).label().unwrap_or_default().to_owned();
    ids.into_iter().map(label).collect()
}

#[gpui_kit::test]
fn tabs_of_one_name_say_which_folder_they_are_in(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = three_folders(cx);
    assert_eq!(labels(&mut visual), ["src · a", "src · b", "doc"]);
    let ids = tab_ids(&mut visual);
    on_explorer(&mut visual, |e, cx| {
        e.close_tab(Some(explorer::TabId(ids[0])), cx);
    });
    assert_eq!(labels(&mut visual), ["src", "doc"]);
}

/// Its name has two folders in it, so there is nothing to add.
#[gpui_kit::test]
fn a_tab_with_two_panes_is_not_told_apart(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = three_folders(cx);
    on_explorer(&mut visual, |e, cx| {
        e.open_in_other_pane(Location::parse("C:\\a\\src"), None, cx).detach();
    });
    frame(&mut visual);
    assert_eq!(labels(&mut visual), ["src · a", "src · b", "doc | src"]);
}

#[gpui_kit::test]
fn the_tab_search_finds_a_tab_by_its_name_and_its_path(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = three_folders(cx);
    let found = |visual: &mut VisualTestContext| -> Vec<String> {
        (0..9usize)
            .map_while(|at| {
                glint::has_id(visual, ("fg-tab-found", at)).then(|| {
                    let row = glint::by_id(visual, ("fg-tab-found", at));
                    row.description().unwrap_or_default().to_owned()
                })
            })
            .collect()
    };
    let shown = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| {
            let explorer = explorer::explorer(cx).read(cx);
            explorer.active_tab().map(|tab| tab.location.text().into_owned())
        })
    };
    let search = |visual: &mut VisualTestContext| {
        visual.update(crate::tab_search::open);
        frame(visual);
    };
    search(&mut visual);
    assert_eq!(
        found(&mut visual),
        ["C:\\b\\src", "C:\\a\\src", "C:\\b\\doc"],
        "the last used first, the one shown last"
    );
    visual.simulate_input("sr");
    frame(&mut visual);
    assert_eq!(found(&mut visual).len(), 2);
    visual.simulate_keystrokes("down enter");
    frame(&mut visual);
    assert_eq!(shown(&mut visual).as_deref(), Some("C:\\a\\src"));
    search(&mut visual);
    assert_eq!(found(&mut visual)[0], "C:\\b\\doc", "it was shown before this one");
    visual.simulate_input("b\\");
    frame(&mut visual);
    assert_eq!(found(&mut visual).len(), 2, "by the path");
    visual.simulate_input("nowhere");
    frame(&mut visual);
    assert!(found(&mut visual).is_empty() && glint::has_id(&mut visual, "fg-no-tab-found"));
    visual.simulate_keystrokes("enter");
    assert_eq!(shown(&mut visual).as_deref(), Some("C:\\a\\src"), "nothing to go to");
}

#[gpui_kit::test]
fn the_plus_opens_a_tab_and_activates_it(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _bar) = open(cx, &disk(), "C:\\x", false, TabBar::new);
    visual.update(|window, cx| window.click("fg-new-tab", cx));
    frame(&mut visual);
    let ids = tab_ids(&mut visual);
    assert_eq!(ids.len(), 2);
    let active = visual.update(|_, cx| explorer::explorer(cx).read(cx).active_tab_id().0);
    assert_eq!(active, ids[1]);
}

#[gpui_kit::test]
fn the_close_button_closes_its_tab(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _bar) = open(cx, &disk(), "C:\\x", false, TabBar::new);
    on_explorer(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\x\\docs")), cx));
    let ids = tab_ids(&mut visual);
    visual.update(|window, cx| window.click(("fg-tab-close", usize::try_from(ids[1]).unwrap_or_default()), cx));
    frame(&mut visual);
    assert_eq!(tab_ids(&mut visual), vec![ids[0]]);
}

#[gpui_kit::test]
fn a_middle_click_closes_a_tab(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _bar) = open(cx, &disk(), "C:\\x", false, TabBar::new);
    on_explorer(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\x\\docs")), cx));
    let ids = tab_ids(&mut visual);
    let at = glint::by_id(&mut visual, tab_id(ids[0])).bounds().center();
    visual.simulate_mouse_down(at, MouseButton::Middle, gpui_kit::Modifiers::default());
    visual.simulate_mouse_up(at, MouseButton::Middle, gpui_kit::Modifiers::default());
    frame(&mut visual);
    assert_eq!(tab_ids(&mut visual), vec![ids[1]]);
}

#[gpui_kit::test]
fn forty_tabs_keep_the_window_buttons_free(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _bar) = open(cx, &disk(), "C:\\x", false, TabBar::new);
    for _ in 0..39 {
        on_explorer(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\x\\docs")), cx));
    }
    assert_eq!(tab_ids(&mut visual).len(), 40);
    let width = visual.update(|window, _| window.viewport_size().width);
    let plus = glint::by_id(&mut visual, "fg-new-tab").bounds();
    let last = *tab_ids(&mut visual).last().unwrap();
    let shown = glint::by_id(&mut visual, tab_id(last)).bounds();
    assert!(
        shown.right() <= plus.origin.x + px(1.),
        "the tab shown is scrolled to: {shown:?}"
    );
    assert!(
        shown.size.width >= px(100.),
        "no tab is narrower than WinUI's least: {shown:?}"
    );
    assert!(
        plus.right() <= width - crate::tab_bar::CAPTION_ROOM,
        "the + ends at {:?} of {width:?}",
        plus.right()
    );
}

#[gpui_kit::test]
fn a_very_long_name_is_cut_to_the_widest_tab(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let long = format!("C:\\{}", "n".repeat(200));
    let disk = disk();
    disk.folder(&long, vec![]);
    let (mut visual, _bar) = open(cx, &disk, &long, false, TabBar::new);
    let ids = tab_ids(&mut visual);
    let tab = glint::by_id(&mut visual, tab_id(ids[0])).bounds();
    assert!(tab.size.width <= px(240.), "{:?}", tab.size.width);
}

#[gpui_kit::test]
fn the_tabs_mirror_for_right_to_left(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _bar) = open(cx, &disk(), "C:\\x", true, TabBar::new);
    on_explorer(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\x\\docs")), cx));
    let ids = tab_ids(&mut visual);
    let first = glint::by_id(&mut visual, tab_id(ids[0])).bounds();
    let second = glint::by_id(&mut visual, tab_id(ids[1])).bounds();
    glint::set_rtl(false);
    assert!(first.origin.x > second.origin.x, "first {first:?}, second {second:?}");
}

#[gpui_kit::test]
fn closing_the_last_tab_closes_the_window(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _bar) = open(cx, &disk(), "C:\\x", false, TabBar::new);
    let ids = tab_ids(&mut visual);
    visual.update(|window, cx| window.click(("fg-tab-close", usize::try_from(ids[0]).unwrap_or_default()), cx));
    visual.run_until_parked();
    assert_eq!(cx.windows(), Vec::new(), "the window went with its last tab");
}

#[gpui_kit::test]
fn a_tab_is_reached_and_shown_with_the_keyboard(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _bar) = open(cx, &disk(), "C:\\x", false, TabBar::new);
    on_explorer(&mut visual, |e, cx| {
        e.new_tab(Some(Location::parse("C:\\x\\docs")), cx);
    });
    let first = tab_id(tab_ids(&mut visual)[0]);
    assert_ne!(glint::by_id(&mut visual, first).selected(), Some(true));
    // The bar's first stop is the button for tab actions, then its first tab.
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.focus_next(cx);
        window.focus_next(cx);
        window.press("enter", cx);
    });
    frame(&mut visual);
    assert_eq!(glint::by_id(&mut visual, first).selected(), Some(true));
}

/// The small window in front and that of a program's dialog have no room at their side.
#[gpui_kit::test]
fn a_small_window_has_its_tabs_above(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    for (small, has) in [(false, false), (true, true)] {
        let is_small: fn() -> bool = if small { || true } else { || false };
        let (mut visual, _bar) = open(cx, &disk(), "C:\\x", false, move |window, cx| {
            TabBar::with_lead(None, is_small, window, cx)
        });
        visual.update(|_, cx| crate::choices::change(cx, |choices| choices.side_tabs = true));
        frame(&mut visual);
        assert_eq!(glint::has_id(&mut visual, "fg-tabs"), has, "{small}");
        visual.update(|_, cx| crate::choices::change(cx, |choices| choices.side_tabs = false));
    }
}

#[gpui_kit::test]
fn a_split_tab_is_named_after_both(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _bar) = open(cx, &disk(), "C:\\x", false, TabBar::new);
    on_explorer(&mut visual, |e, cx| {
        e.open_in_other_pane(Location::parse("C:\\x\\docs"), None, cx).detach();
    });
    frame(&mut visual);
    assert!(glint::has(&mut visual, "x | docs"));
}

/// Opens the menu of the tab `at` and chooses the row named `row`.
fn from_menu(visual: &mut VisualTestContext, at: usize, row: &str) {
    let id = tab_ids(visual)[at];
    let at = glint::by_id(visual, tab_id(id)).bounds().center();
    visual.simulate_mouse_down(at, MouseButton::Right, gpui_kit::Modifiers::default());
    visual.simulate_mouse_up(at, MouseButton::Right, gpui_kit::Modifiers::default());
    frame(visual);
    glint::click_label(visual, row);
    frame(visual);
}

fn five(cx: &mut TestAppContext, rtl: bool) -> (VisualTestContext, Vec<u32>) {
    let (mut visual, _bar) = open(cx, &disk(), "C:\\x", rtl, TabBar::new);
    for _ in 0..4 {
        on_explorer(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\x\\docs")), cx));
    }
    let ids = tab_ids(&mut visual);
    (visual, ids)
}

#[gpui_kit::test]
fn the_menu_of_a_tab_closes_what_is_beside_it(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    // The last one is shown.
    for (row, rtl, left) in [
        ("Close tabs to the left", false, vec![2, 3, 4]),
        ("Close tabs to the right", false, vec![0, 1, 2]),
        ("Close tabs to the left", true, vec![0, 1, 2]),
        ("Close tabs to the right", true, vec![2, 3, 4]),
        ("Close other tabs", false, vec![2]),
    ] {
        let (mut visual, ids) = five(cx, rtl);
        from_menu(&mut visual, 2, row);
        let wanted: Vec<u32> = left.into_iter().map(|at| ids[at]).collect();
        assert_eq!(tab_ids(&mut visual), wanted, "{row}, {rtl}");
        glint::set_rtl(false);
    }
}

#[gpui_kit::test]
fn the_menu_key_opens_the_menu_of_the_tab(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = five(cx, false);
    glint::press(&mut visual, "tab");
    glint::press(&mut visual, "shift-f10");
    frame(&mut visual);
    assert!(glint::has(&mut visual, "Close other tabs") || glint::has(&mut visual, "New tab"));
}

/// The windows that were asked for, by their command lines.
type Started = std::sync::Arc<std::sync::Mutex<Vec<Vec<std::ffi::OsString>>>>;

fn starts(cx: &mut TestAppContext, works: bool) -> Started {
    let started = Started::default();
    let seen = started.clone();
    cx.update(|cx| {
        secondary::use_spawner(
            cx,
            std::sync::Arc::new(move |spawn: &secondary::Spawn| {
                seen.lock().unwrap().push(spawn.args.clone());
                if works {
                    Ok(())
                } else {
                    Err(std::io::ErrorKind::NotFound.into())
                }
            }),
        );
    });
    started
}

#[gpui_kit::test]
fn a_tab_that_is_dragged_out_gets_a_window_and_goes(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, ids) = five(cx, false);
    let started = starts(cx, true);
    let from = glint::by_id(&mut visual, tab_id(ids[4])).bounds().center();
    let none = gpui_kit::Modifiers::default();
    for (to, windows) in [
        // Into the files: nothing takes it there.
        (gpui_kit::point(px(300.), px(300.)), 0),
        (gpui_kit::point(px(300.), px(5000.)), 1),
    ] {
        visual.simulate_mouse_down(from, MouseButton::Left, none);
        for at in [from + gpui_kit::point(px(0.), px(20.)), to] {
            visual.simulate_mouse_move(at, MouseButton::Left, none);
            frame(&mut visual);
        }
        visual.simulate_mouse_up(to, MouseButton::Left, none);
        frame(&mut visual);
        assert_eq!(started.lock().unwrap().len(), windows, "{to:?}");
    }
    assert_eq!(tab_ids(&mut visual), ids[..4]);
    let args = started.lock().unwrap()[0].clone();
    let read = secondary::parse(args).unwrap().expect("a window");
    assert_eq!(read.folder, Location::parse("C:\\x\\docs"));
    assert!(read.at.is_some(), "where it was let go");
}

#[gpui_kit::test]
fn a_tab_stays_when_its_window_does_not_start_or_it_is_the_last(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, ids) = five(cx, false);
    let started = starts(cx, false);
    from_menu(&mut visual, 1, "Move tab to a new window");
    assert_eq!((started.lock().unwrap().len(), tab_ids(&mut visual)), (1, ids));
    let (mut visual, _bar) = open(cx, &disk(), "C:\\x", false, TabBar::new);
    let started = starts(cx, true);
    let only = tab_ids(&mut visual);
    let id = explorer::TabId(only[0]);
    visual.update(|window, cx| crate::tab_bar::new_window(id, None, window, cx));
    frame(&mut visual);
    assert_eq!((started.lock().unwrap().len(), tab_ids(&mut visual)), (0, only));
}

#[gpui_kit::test]
fn a_tab_on_the_home_page_goes_there_in_its_window(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = five(cx, false);
    let started = starts(cx, true);
    for (at, place) in ["", paths::RECYCLE_BIN].iter().enumerate() {
        let place = Location::parse(place);
        let to = place.clone();
        on_explorer(&mut visual, move |e, cx| e.new_tab(Some(to), cx));
        from_menu(&mut visual, 5, "Move tab to a new window");
        let args = started.lock().unwrap()[at].clone();
        let asked = secondary::parse(args).unwrap().expect("a window").folder;
        assert_eq!(place_of_start(&asked), place);
        assert_eq!(tab_ids(&mut visual).len(), 5);
    }
}

#[test]
fn every_place_is_found_again_by_the_window_that_is_asked_for_it() {
    for place in [
        "",
        paths::RECYCLE_BIN,
        paths::RECENT,
        paths::GALLERY,
        "C:\\x",
        "C:\\x\\a.zip\\in",
    ] {
        let place = Location::parse(place);
        let asked = Location::parse(&asked_for(&place).text());
        assert!(!asked.text().is_empty(), "nothing asks for no window");
        assert_eq!(place_of_start(&asked), place);
    }
}

/// A window begins on one folder, so what has more would lose it.
#[gpui_kit::test]
fn a_tab_that_would_lose_something_stays(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, ids) = five(cx, false);
    let started = starts(cx, true);
    on_explorer(&mut visual, |e, cx| {
        e.set_most_panes(6);
        let spot = Spot::Beside(e.active_pane(), Side::End);
        e.tile_folder(Location::parse("C:\\x"), &spot, cx);
    });
    frame(&mut visual);
    from_menu(&mut visual, 4, "Move tab to a new window");
    on_explorer(&mut visual, |e, cx| e.new_tab(Some(Location::parse("")), cx));
    visual.update(|_, cx| crate::settings::open(None, cx));
    frame(&mut visual);
    let tabs = tab_ids(&mut visual).len();
    from_menu(&mut visual, tabs - 1, "Move tab to a new window");
    assert!(started.lock().unwrap().is_empty());
    assert_eq!((tab_ids(&mut visual).len(), tabs), (tabs, ids.len() + 2));
}

#[gpui_kit::test]
fn a_new_tab_opens_what_settings_say(cx: &mut TestAppContext) {
    use crate::choices::{NewTab, change};
    let _guard = glint::lock();
    let (mut visual, _bar) = open(cx, &disk(), "C:\\x", false, TabBar::new);
    let opened = |visual: &mut VisualTestContext, new_tab: NewTab, folder: &str| {
        visual.update(|window, cx| {
            change(cx, |choices| {
                choices.new_tab = new_tab;
                choices.new_tab_folder = folder.to_string();
            });
            window.click("fg-new-tab", cx);
        });
        frame(visual);
        visual.update(|_, cx| {
            let e = explorer::explorer(cx).read(cx);
            e.current_location().text().into_owned()
        })
    };
    assert_eq!(opened(&mut visual, NewTab::Here, ""), "C:\\x");
    assert_eq!(opened(&mut visual, NewTab::HomePage, "C:\\x"), "");
    assert_eq!(opened(&mut visual, NewTab::Picked, "C:\\x"), "C:\\x");
    assert_eq!(opened(&mut visual, NewTab::Picked, ""), "", "none was picked");
    assert_eq!(
        opened(&mut visual, NewTab::Picked, "C:\\gone\\deeper"),
        "",
        "it isn't there any more"
    );
    assert_eq!(
        opened(&mut visual, NewTab::Picked, "C:\\x\\gone"),
        "",
        "nor does the folder it was in open"
    );
    visual.update(|_, cx| change(cx, |choices| *choices = crate::choices::Choices::default()));
}

#[gpui_kit::test]
fn a_new_tab_has_two_panes_where_that_is_wanted(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _bar) = open(cx, &disk(), "C:\\x", false, TabBar::new);
    on_explorer(&mut visual, |e, _| e.set_most_panes(6));
    visual.update(|_, cx| crate::choices::change(cx, |choices| choices.two_panes = true));
    visual.update(|window, cx| window.click("fg-new-tab", cx));
    frame(&mut visual);
    let panes = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| {
            let e = explorer::explorer(cx).read(cx);
            (e.mosaic().panes(), e.active_pane())
        })
    };
    let (both, active) = panes(&mut visual);
    assert_eq!((both.len(), both[0]), (2, active), "the first one has the keyboard");
    assert_eq!(tab_ids(&mut visual).len(), 2);
    // A narrow window has no room for them.
    on_explorer(&mut visual, |e, _| e.set_most_panes(1));
    visual.update(|window, cx| window.click("fg-new-tab", cx));
    frame(&mut visual);
    assert_eq!(panes(&mut visual).0.len(), 1);
    visual.update(|_, cx| crate::choices::change(cx, |choices| choices.two_panes = false));
}

/// Both panes show what new tabs open, and both the home page where that is gone.
#[gpui_kit::test]
fn both_panes_of_a_new_tab_open_what_was_chosen(cx: &mut TestAppContext) {
    use crate::choices::{NewTab, change};
    let _guard = glint::lock();
    let (mut visual, _bar) = open(cx, &disk(), "C:\\x", false, TabBar::new);
    on_explorer(&mut visual, |e, _| e.set_most_panes(6));
    for (opens, picked, shown) in [
        (NewTab::Here, "", "C:\\x"),
        (NewTab::Picked, "C:\\x", "C:\\x"),
        (NewTab::Picked, "C:\\x\\gone", ""),
    ] {
        on_explorer(&mut visual, |e, cx| e.select_tab(1, cx));
        visual.update(|window, cx| {
            change(cx, |choices| {
                choices.two_panes = true;
                choices.new_tab = opens;
                choices.new_tab_folder = picked.to_string();
            });
            window.click("fg-new-tab", cx);
        });
        frame(&mut visual);
        let folders = visual.update(|_, cx| {
            let e = explorer::explorer(cx).read(cx);
            let panes = e.mosaic().panes().into_iter().filter_map(|pane| e.pane_tab(pane));
            panes.map(|tab| tab.location.text().into_owned()).collect::<Vec<_>>()
        });
        assert_eq!(folders, [shown, shown], "{picked}");
    }
    visual.update(|_, cx| change(cx, |choices| *choices = crate::choices::Choices::default()));
}

fn pin(visual: &mut VisualTestContext, id: u32) {
    on_explorer(visual, move |e, cx| e.pin_tab(explorer::TabId(id), true, cx));
    frame(visual);
}

fn middle_click(visual: &mut VisualTestContext, id: u32) {
    let at = glint::by_id(visual, tab_id(id)).bounds().center();
    visual.simulate_mouse_down(at, MouseButton::Middle, gpui_kit::Modifiers::default());
    visual.simulate_mouse_up(at, MouseButton::Middle, gpui_kit::Modifiers::default());
    frame(visual);
}

#[gpui_kit::test]
fn a_pinned_tab_is_closed_by_its_menu_alone(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, ids) = five(cx, false);
    from_menu(&mut visual, 2, "Pin tab");
    let mut now = vec![ids[2], ids[0], ids[1], ids[3], ids[4]];
    assert_eq!(tab_ids(&mut visual), now, "it goes to the start");
    let wide = |visual: &mut VisualTestContext, id| glint::by_id(visual, tab_id(id)).bounds().size.width;
    let (pinned, other) = (wide(&mut visual, ids[2]), wide(&mut visual, ids[0]));
    assert!(pinned < px(50.) && other > px(90.), "{pinned:?} {other:?}");
    let close = |id: u32| ("fg-tab-close", usize::try_from(id).unwrap_or_default());
    assert!(!glint::has_id(&mut visual, close(ids[2])), "no button to close it");
    assert!(glint::has_id(&mut visual, close(ids[0])));

    middle_click(&mut visual, ids[2]);
    visual.update(|window, cx| crate::kept_tabs::close_unless_pinned(Some(explorer::TabId(ids[2])), window, cx));
    frame(&mut visual);
    assert_eq!(tab_ids(&mut visual), now);
    middle_click(&mut visual, ids[3]);
    now.remove(3);
    assert_eq!(tab_ids(&mut visual), now, "the others go as before");
    // The one shown, which Ctrl+W closes.
    on_explorer(&mut visual, |e, cx| e.select_tab(1, cx));
    visual.update(|window, cx| crate::kept_tabs::close_unless_pinned(None, window, cx));
    frame(&mut visual);
    assert_eq!(tab_ids(&mut visual), now);
    // The other tabs' buttons have that name too.
    visual.update(|window, cx| crate::tab_menu::Pick::Close(explorer::TabId(ids[2])).run(window, cx));
    frame(&mut visual);
    now.remove(0);
    assert_eq!(tab_ids(&mut visual), now);
}

#[gpui_kit::test]
fn closing_what_is_beside_a_tab_leaves_the_pinned_ones(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    for (row, left) in [
        ("Close tabs to the left", vec![0, 3, 4]),
        ("Close tabs to the right", vec![0, 1, 2, 3]),
        ("Close other tabs", vec![0, 3]),
    ] {
        let (mut visual, ids) = five(cx, false);
        pin(&mut visual, ids[0]);
        from_menu(&mut visual, 3, row);
        let wanted: Vec<u32> = left.into_iter().map(|at: usize| ids[at]).collect();
        assert_eq!(tab_ids(&mut visual), wanted, "{row}");
    }
}

#[gpui_kit::test]
fn a_pinned_tab_gets_no_window_of_its_own(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, ids) = five(cx, false);
    let started = starts(cx, true);
    pin(&mut visual, ids[0]);
    let id = explorer::TabId(ids[0]);
    visual.update(|window, cx| crate::tab_bar::new_window(id, None, window, cx));
    frame(&mut visual);
    assert_eq!((started.lock().unwrap().len(), tab_ids(&mut visual)), (0, ids));
}

#[gpui_kit::test]
fn a_double_click_names_a_tab(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = three_folders(cx);
    let ids = tab_ids(&mut visual);
    let twice = |visual: &mut VisualTestContext| {
        let at = glint::by_id(visual, tab_id(ids[0])).bounds().center();
        for count in [1, 2] {
            visual.simulate_event(gpui_kit::MouseDownEvent {
                position: at,
                modifiers: gpui_kit::Modifiers::default(),
                button: MouseButton::Left,
                click_count: count,
                first_mouse: false,
            });
            visual.simulate_event(gpui_kit::MouseUpEvent {
                position: at,
                modifiers: gpui_kit::Modifiers::default(),
                button: MouseButton::Left,
                click_count: count,
            });
            frame(visual);
        }
    };
    twice(&mut visual);
    assert!(glint::has_id(&mut visual, "fg-name-tab"));
    visual.simulate_input("Work");
    visual.simulate_keystrokes("enter");
    frame(&mut visual);
    assert!(!glint::has_id(&mut visual, "fg-name-tab"));
    // The other tab of that folder's name needs no word behind it any more.
    assert_eq!(labels(&mut visual), ["Work", "src", "doc"]);
    pin(&mut visual, ids[0]);
    let wide = glint::by_id(&mut visual, tab_id(ids[0])).bounds().size.width;
    assert!(wide > px(45.) && wide <= px(140.), "the name is drawn: {wide:?}");
    let views = visual.update(|_, cx| TabBar::views(cx));
    assert_eq!((&*views[0].name, &*views[0].path), ("Work", "C:\\a\\src"));
    twice(&mut visual);
    visual.simulate_keystrokes("backspace enter");
    frame(&mut visual);
    assert_eq!(labels(&mut visual), ["src \u{b7} a", "src \u{b7} b", "doc"]);
}

#[test]
fn a_dragged_tab_stays_on_its_side_of_the_pinned_ones() {
    use crate::tab_bar::gap_for;
    assert_eq!([0, 1, 2, 4].map(|gap| gap_for(gap, true, 2)), [0, 1, 2, 2]);
    assert_eq!([0, 1, 2, 4].map(|gap| gap_for(gap, false, 2)), [2, 2, 2, 4]);
}

fn click_at(visual: &mut VisualTestContext, at: gpui_kit::Point<gpui_kit::Pixels>, count: usize) {
    visual.simulate_event(gpui_kit::MouseDownEvent {
        position: at,
        modifiers: gpui_kit::Modifiers::default(),
        button: MouseButton::Left,
        click_count: count,
        first_mouse: false,
    });
    visual.simulate_event(gpui_kit::MouseUpEvent {
        position: at,
        modifiers: gpui_kit::Modifiers::default(),
        button: MouseButton::Left,
        click_count: count,
    });
    frame(visual);
}

/// The new tab comes under the pointer, and the second click is on it.
#[gpui_kit::test]
fn two_quick_clicks_on_the_plus_name_no_tab(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = three_folders(cx);
    let before = tab_ids(&mut visual);
    let at = glint::by_id(&mut visual, "fg-new-tab").bounds().center();
    click_at(&mut visual, at, 1);
    let ids = tab_ids(&mut visual);
    assert_eq!(ids.len(), before.len() + 1);
    let under = *ids.last().expect("tabs");
    assert!(glint::by_id(&mut visual, tab_id(under)).bounds().contains(&at));
    click_at(&mut visual, at, 2);
    assert!(!glint::has_id(&mut visual, "fg-name-tab"));
    // The tab before it was clicked once, a moment ago.
    let other = glint::by_id(&mut visual, tab_id(ids[0])).bounds().center();
    click_at(&mut visual, other, 1);
    click_at(&mut visual, at, 2);
    assert!(!glint::has_id(&mut visual, "fg-name-tab"));
    click_at(&mut visual, at, 1);
    click_at(&mut visual, at, 2);
    assert!(glint::has_id(&mut visual, "fg-name-tab"));
}
