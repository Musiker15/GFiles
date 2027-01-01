//! The home page: its parts in Files' order, a drive's free space said and drawn, tiles that open, sources that never
//! answer, a drive that goes away, folding, the mirror.

use crate::choices;
use crate::home::{HomeEvent, HomePage};
use crate::sidebar::{self, id_of};
use crate::sources::Marked;
use crate::testing::{Asked, FakeSources, choose, drive, frame, on_explorer, open};
use glint_core::fsx::{Drive, DriveKind};
use glint_explorer::explorer::explorer;
use glint_explorer::explorer::fake::{FakeDisk, file};
use glint_explorer::explorer::tags::{self, TagsChanged};
use glint_explorer::state;
use glint_kit::kit::prelude::{App, Context, ElementId, Entity, MouseButton, Pixels, Point, Window, point, px, size};
use glint_model::location::Location;
use glint_views::testing as glint;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Modifiers, TestAppContext, VisualTestContext};
use std::cell::RefCell;
use std::rc::Rc;

fn disk() -> FakeDisk {
    let disk = FakeDisk::new();
    disk.folder("C:\\x", vec![]);
    disk.folder("D:\\", vec![]);
    disk.set_drives(vec![
        drive("C:\\", "System", DriveKind::Fixed),
        drive("D:\\", "Stick", DriveKind::Removable),
    ]);
    disk
}

fn home(cx: &mut TestAppContext, disk: &FakeDisk, silent: bool, rtl: bool) -> VisualTestContext {
    let sources = FakeSources {
        disk: disk.clone(),
        pinned: Rc::new(RefCell::new(vec![Location::parse("C:\\x"), Location::parse("D:\\")])),
        recent: vec![file("C:\\x", "report.pdf", 10, 0)],
        silent,
        ..FakeSources::default()
    };
    let build =
        move |window: &mut Window, cx: &mut Context<HomePage>| HomePage::with_sources(Rc::new(sources), window, cx);
    let (mut visual, _) = open(cx, disk, "", rtl, build);
    on_explorer(&mut visual, |e, cx| e.refresh_drives(cx).detach());
    visual
}

fn tile(kind: &str, path: &str) -> ElementId {
    id_of("fg-home-tile", &format!("{kind}/{}", Location::parse(path).fold_key()))
}

fn part(name: &str) -> ElementId {
    id_of("fg-home-part", name)
}

fn click(visual: &mut VisualTestContext, id: ElementId) {
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    });
    frame(visual);
}

fn shown(visual: &mut VisualTestContext) -> String {
    visual.update(|_, cx| {
        let explorer = explorer(cx).read(cx);
        explorer
            .active_tab()
            .map(|tab| tab.location.text().into_owned())
            .unwrap_or_default()
    })
}

#[gpui_kit::test]
fn the_parts_come_in_files_order(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = home(cx, &disk(), false, false);
    let tops: Vec<_> = ["quick-access", "drives", "tags", "recent"]
        .into_iter()
        .map(|name| glint::by_id(&mut visual, part(name)).bounds().origin.y)
        .collect();
    assert!(tops.is_sorted(), "{tops:?}");
    assert!(
        !glint::has_id(&mut visual, part("network")),
        "no network drive, no part for them"
    );
}

/// The page is narrower then. It is as wide as the window here, so fewer tiles are wider ones.
#[gpui_kit::test]
fn fewer_tiles_stand_beside_each_other_with_the_tabs_at_the_side(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = home(cx, &disk(), false, false);
    visual.simulate_resize(size(px(900.), px(700.)));
    let mut width = |side: bool| {
        visual.update(|_, cx| choices::change(cx, |choices| choices.side_tabs = side));
        frame(&mut visual);
        glint::by_id(&mut visual, tile("pin", "C:\\x")).bounds().size.width
    };
    let (above, aside) = (width(false), width(true));
    assert!(aside > above, "{aside:?} {above:?}");
    width(false);
}

/// The small window in front has no sidebar, so its tiles have that room as well.
#[gpui_kit::test]
fn tiles_have_the_room_of_a_sidebar_that_isnt_there(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = home(cx, &disk(), false, false);
    visual.simulate_resize(size(px(520.), px(360.)));
    let mut beside = |left_out: fn(&App) -> bool| {
        visual.update(|window, cx| {
            sidebar::never_while(cx, left_out);
            window.refresh();
        });
        frame(&mut visual);
        let [first, second] = ["C:\\x", "D:\\"].map(|path| glint::by_id(&mut visual, tile("pin", path)).bounds().top());
        first == second
    };
    assert!(!beside(|_| false), "there is room for one beside the sidebar");
    assert!(beside(|_| true));
}

#[gpui_kit::test]
fn a_locked_drive_says_so_in_place_of_its_space(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let disk = disk();
    disk.set_drives(vec![Drive {
        total: 0,
        free: 0,
        locked: true,
        ..drive("D:\\", "", DriveKind::Removable)
    }]);
    let mut visual = home(cx, &disk, false, false);
    let tile = glint::by_id(&mut visual, tile("drive", "D:\\"));
    assert_eq!(tile.description(), Some("Locked"));
}

#[gpui_kit::test]
fn a_drive_tile_says_and_draws_how_full_it_is(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = home(cx, &disk(), false, false);
    let tile = glint::by_id(&mut visual, tile("drive", "C:\\"));
    assert_eq!(tile.label(), Some("System (C:)"));
    let said = tile.description().unwrap_or_default().to_string();
    assert!(said.contains("400") && said.contains("free of"), "{said}");
    let room = glint::by_id(&mut visual, id_of("fg-home-room", "C:\\"))
        .bounds()
        .size
        .width;
    let used = glint::by_id(&mut visual, id_of("fg-home-used", "C:\\"))
        .bounds()
        .size
        .width;
    assert!((used / room - 0.6).abs() < 0.02, "{used:?} of {room:?}");
}

#[gpui_kit::test]
fn a_press_on_a_tile_opens_its_place(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = home(cx, &disk(), false, false);
    click(&mut visual, tile("pin", "C:\\x"));
    assert_eq!(shown(&mut visual), "C:\\x");
    click(&mut visual, tile("drive", "D:\\"));
    assert_eq!(shown(&mut visual), "D:\\");
}

#[gpui_kit::test]
fn recent_files_that_never_come_hold_nothing_up(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = home(cx, &disk(), true, false);
    assert!(!glint::has_id(&mut visual, part("recent")));
    assert!(glint::has_id(&mut visual, tile("drive", "C:\\")));
}

#[gpui_kit::test]
fn a_drive_that_goes_away_leaves_the_page(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let disk = disk();
    let mut visual = home(cx, &disk, false, false);
    assert!(glint::has_id(&mut visual, tile("drive", "D:\\")));
    disk.set_drives(vec![drive("C:\\", "System", DriveKind::Fixed)]);
    on_explorer(&mut visual, |e, cx| e.refresh_drives(cx).detach());
    assert!(!glint::has_id(&mut visual, tile("drive", "D:\\")));
}

#[gpui_kit::test]
fn a_title_folds_its_part(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = home(cx, &disk(), false, false);
    click(&mut visual, id_of("fg-home-title", "drives"));
    assert!(!glint::has_id(&mut visual, tile("drive", "C:\\")));
    click(&mut visual, id_of("fg-home-title", "drives"));
    assert!(glint::has_id(&mut visual, tile("drive", "C:\\")));
}

#[gpui_kit::test]
fn the_page_mirrors_for_right_to_left(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut visual = home(cx, &disk(), false, true);
    let first = glint::by_id(&mut visual, tile("drive", "C:\\")).bounds();
    let second = glint::by_id(&mut visual, tile("drive", "D:\\")).bounds();
    let room = glint::by_id(&mut visual, id_of("fg-home-room", "C:\\")).bounds();
    let used = glint::by_id(&mut visual, id_of("fg-home-used", "C:\\")).bounds();
    glint::set_rtl(false);
    assert!(first.origin.x > second.origin.x, "{first:?} then {second:?}");
    assert!(
        (used.right() - room.right()).abs() < px(1.),
        "the bar fills from the right: {used:?} in {room:?}"
    );
}

#[gpui_kit::test]
fn a_press_on_a_label_searches_for_it(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, page) = open(cx, &disk(), "", false, |window, cx| {
        HomePage::with_sources(Rc::new(FakeSources::default()), window, cx)
    });
    // Folded at first.
    click(&mut visual, id_of("fg-home-title", "tags"));
    let asked = Rc::new(RefCell::new(None));
    let heard = asked.clone();
    let _hears = visual.update(|_, cx| {
        cx.subscribe(&page, move |_, event: &HomeEvent, _| {
            if let HomeEvent::Search(search) = event {
                *heard.borrow_mut() = Some(search.query.clone());
            }
        })
    });
    click(&mut visual, id_of("fg-home-label", "Red"));
    assert_eq!(asked.take().as_deref(), Some("tag:\"Red\""));
}

/// The home page on `sources`, and what it asked them for.
fn page_on(cx: &mut TestAppContext, mut sources: FakeSources) -> (VisualTestContext, Entity<HomePage>, Asked) {
    let disk = disk();
    sources.disk = disk.clone();
    let asked = sources.asked.clone();
    let (mut visual, page) = open(cx, &disk, "", false, |window, cx| {
        HomePage::with_sources(Rc::new(sources), window, cx)
    });
    on_explorer(&mut visual, |e, cx| e.refresh_drives(cx).detach());
    (visual, page, asked)
}

/// Two files used lately and one folder pinned.
fn used() -> FakeSources {
    FakeSources {
        pinned: Rc::new(RefCell::new(vec![Location::parse("C:\\x")])),
        recent: vec![file("C:\\x", "report.pdf", 10, 0), file("C:\\x", "plan.txt", 10, 0)],
        ..FakeSources::default()
    }
}

fn hide(cx: &mut TestAppContext, parts: &[&str]) {
    let parts = parts.iter().map(|part| (*part).to_string()).collect();
    cx.update(|cx| choices::change(cx, |choices| choices.hidden_parts = parts));
}

fn right_click(visual: &mut VisualTestContext, at: Point<Pixels>) {
    visual.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    visual.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    frame(visual);
}

/// The menu of the page, opened below all that is on it.
fn page_menu(visual: &mut VisualTestContext) {
    let page = glint::bounds_of(visual, "fg-home");
    right_click(visual, point(page.center().x, page.bottom() - px(10.)));
    assert!(glint::has(visual, "Home page menu"));
}

/// What the page asks of its window from now on.
fn listen(visual: &mut VisualTestContext, page: &Entity<HomePage>) -> Rc<RefCell<Vec<HomeEvent>>> {
    let heard = Rc::new(RefCell::new(Vec::new()));
    let events = heard.clone();
    visual.update(|_, cx| {
        cx.subscribe(page, move |_, event: &HomeEvent, _| {
            events.borrow_mut().push(event.clone());
        })
        .detach();
    });
    heard
}

#[gpui_kit::test]
fn a_part_switched_off_is_gone_and_isnt_read(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    hide(cx, &["quick-access", "recent"]);
    let (mut visual, _, asked) = page_on(cx, used());
    for gone in ["quick-access", "recent"] {
        assert!(!glint::has_id(&mut visual, part(gone)), "{gone}");
    }
    assert!(glint::has_id(&mut visual, part("drives")));
    assert_eq!(asked.borrow().len(), 0, "{asked:?}");
    // Back again, it is read.
    hide(&mut visual, &[]);
    frame(&mut visual);
    assert!(glint::has_id(&mut visual, part("quick-access")));
    assert!(glint::has_id(&mut visual, part("recent")));
}

#[gpui_kit::test]
fn with_every_part_off_the_page_says_how_to_get_them_back(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    hide(cx, &["quick-access", "drives", "network", "tags", "recent"]);
    let (mut visual, _, _) = page_on(cx, used());
    click(&mut visual, "fg-home-choose".into());
    assert!(glint::has(&mut visual, "Home page menu"));
    choose(&mut visual, "Drives");
    assert!(glint::has_id(&mut visual, part("drives")));
    assert!(!glint::has_id(&mut visual, "fg-home-choose"));
}

#[gpui_kit::test]
fn the_menu_on_the_empty_page_switches_parts(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, page, _) = page_on(cx, used());
    page_menu(&mut visual);
    choose(&mut visual, "Drives");
    assert!(!glint::has_id(&mut visual, part("drives")));
    visual.update(|_, cx| assert!(choices::choices(cx).hidden_parts.contains("drives")));
    // The keyboard has the page itself, and opens it too.
    visual.update(|window, cx| {
        let focus = page.read(cx).focus_handle().clone();
        window.focus(&focus, cx);
    });
    glint::press(&mut visual, "shift-f10");
    choose(&mut visual, "Drives");
    assert!(glint::has_id(&mut visual, part("drives")));
    let heard = listen(&mut visual, &page);
    page_menu(&mut visual);
    choose(&mut visual, "Settings");
    assert_eq!(heard.take(), [HomeEvent::Settings(None)]);
}

#[gpui_kit::test]
fn a_tiles_menu_is_the_places_and_not_the_pages(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, page, _) = page_on(cx, used());
    let heard = listen(&mut visual, &page);
    let at = glint::by_id(&mut visual, tile("pin", "C:\\x")).bounds().center();
    right_click(&mut visual, at);
    assert_eq!(heard.take(), [HomeEvent::ContextMenu(Location::parse("C:\\x"), at)]);
    assert!(!glint::has(&mut visual, "Home page menu"));
}

/// The menu of the recent file in line `at`.
fn file_menu(visual: &mut VisualTestContext, at: usize) {
    let line = glint::by_id(visual, ("fg-home-recent", at)).bounds().center();
    right_click(visual, line);
    assert!(glint::has(visual, "File menu"));
}

#[gpui_kit::test]
fn a_recent_file_has_files_menu(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _, _) = page_on(cx, used());
    file_menu(&mut visual, 0);
    let rows = [
        "Copy",
        "Open with…",
        "Remove from Recent",
        "Clear recent files…",
        "Open file location",
        "Move or copy to",
        "Properties",
    ];
    let tops: Vec<Pixels> = rows
        .iter()
        .map(|row| {
            let found = glint::element(&mut visual, row).unwrap_or_else(|| panic!("{row} is in the menu"));
            found.bounds().origin.y
        })
        .collect();
    assert!(tops.is_sorted(), "{tops:?}");
    assert!(!glint::has(&mut visual, "Home page menu"), "one menu");
}

#[gpui_kit::test]
fn removing_one_recent_file_leaves_the_others(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _, _) = page_on(cx, used());
    file_menu(&mut visual, 0);
    choose(&mut visual, "Remove from Recent");
    let left = glint::by_id(&mut visual, ("fg-home-recent", 0usize));
    assert_eq!(left.label(), Some("plan.txt"));
    assert!(!glint::has_id(&mut visual, ("fg-home-recent", 1usize)));
}

#[gpui_kit::test]
fn clearing_the_list_asks_first(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _, asked) = page_on(cx, used());
    let cleared = || asked.borrow().iter().any(|asked| asked == "clear");
    for answer in ["confirm-cancel", "confirm-ok"] {
        file_menu(&mut visual, 1);
        choose(&mut visual, "Clear recent files");
        assert!(!cleared(), "not before the answer");
        click(&mut visual, answer.into());
    }
    assert!(cleared());
    assert!(!glint::has_id(&mut visual, part("recent")));
}

/// Red has two files, the other tags none.
fn tagged() -> FakeSources {
    let red = Marked {
        entries: vec![file("C:\\x", "report.pdf", 10, 9), file("D:\\", "song.mp3", 10, 5)],
        complete: true,
    };
    FakeSources {
        marked: [("tag:\"Red\"".to_string(), red)].into(),
        ..FakeSources::default()
    }
}

#[gpui_kit::test]
fn files_are_under_their_tag_with_a_way_to_all(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, page, _) = page_on(cx, tagged());
    click(&mut visual, id_of("fg-home-title", "tags"));
    let card = glint::by_id(&mut visual, id_of("fg-home-tag", "Red")).bounds();
    for (at, name) in ["report.pdf", "song.mp3"].into_iter().enumerate() {
        let line = glint::by_id(&mut visual, id_of("fg-home-tagged", &format!("Red/{at}")));
        assert_eq!(line.label(), Some(name));
        assert!(card.contains(&line.bounds().center()));
    }
    let heard = listen(&mut visual, &page);
    click(&mut visual, id_of("fg-home-label-all", "Red"));
    let found = heard.take();
    assert!(
        matches!(&found[..], [HomeEvent::Search(search)] if search.query == "tag:\"Red\""),
        "{found:?}"
    );
    click(&mut visual, id_of("fg-home-label-open", "Red"));
    let found = heard.take();
    assert!(
        matches!(&found[..], [HomeEvent::OpenAll(search)] if search.query == "tag:\"Red\""),
        "{found:?}"
    );
    assert!(
        !glint::has_id(&mut visual, id_of("fg-home-label-all", "Blue")),
        "nothing to show all of"
    );
}

#[gpui_kit::test]
fn a_file_under_a_tag_isnt_taken_out_of_recent(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _, _) = page_on(cx, tagged());
    click(&mut visual, id_of("fg-home-title", "tags"));
    let line = glint::by_id(&mut visual, id_of("fg-home-tagged", "Red/0"))
        .bounds()
        .center();
    right_click(&mut visual, line);
    assert!(glint::has(&mut visual, "File menu"));
    assert!(glint::has(&mut visual, "Open file location"));
    assert!(!glint::has(&mut visual, "Remove from Recent"));
}

#[gpui_kit::test]
fn without_instant_search_the_tags_say_what_is_missing(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let sources = FakeSources {
        no_index: true,
        ..tagged()
    };
    let (mut visual, page, asked) = page_on(cx, sources);
    click(&mut visual, id_of("fg-home-title", "tags"));
    assert!(glint::has_id(&mut visual, "fg-home-tags-hint"));
    assert!(
        glint::has_id(&mut visual, id_of("fg-home-label", "Red")),
        "the tags stay"
    );
    let searches = asked.borrow().iter().filter(|asked| asked.starts_with("tag:")).count();
    assert_eq!(searches, 1, "asked once, not for every tag");
    let heard = listen(&mut visual, &page);
    click(&mut visual, "fg-home-tags-settings".into());
    assert_eq!(heard.take(), [HomeEvent::Settings(Some("instant-search"))]);
}

#[gpui_kit::test]
fn folded_tags_arent_searched(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _, asked) = page_on(cx, tagged());
    let searches = || asked.borrow().iter().filter(|asked| asked.starts_with("tag:")).count();
    assert_eq!(searches(), 0, "they start folded");
    click(&mut visual, id_of("fg-home-title", "tags"));
    let once = searches();
    assert!(once > 0);
    click(&mut visual, id_of("fg-home-title", "tags"));
    assert_eq!(searches(), once);
}

/// A file that just got a tag is there without asking for it.
#[gpui_kit::test]
fn a_changed_tag_is_looked_for_again(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _, asked) = page_on(cx, tagged());
    let searches = || asked.borrow().iter().filter(|asked| asked.starts_with("tag:")).count();
    click(&mut visual, id_of("fg-home-title", "tags"));
    let once = searches();
    visual.update(|_, cx| {
        let paths = vec!["C:\\x\\plan.txt".to_string()];
        tags::hub(cx).update(cx, |_, cx| cx.emit(TagsChanged { paths }));
    });
    frame(&mut visual);
    assert_eq!(searches(), 2 * once);
}

/// As the search behind "Show all" does.
#[gpui_kit::test]
fn what_searches_leave_out_isnt_under_a_tag(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _, asked) = page_on(cx, tagged());
    click(&mut visual, id_of("fg-home-title", "tags"));
    let asked_without = |words: &str| asked.borrow().iter().any(|asked| asked == words);
    assert!(asked_without("without node_modules, .git, $Recycle.Bin"));
    visual.update(|_, cx| state::update(cx, |s| s.find_exclusions = vec!["old".into()]));
    frame(&mut visual);
    assert!(asked_without("without old, $Recycle.Bin"), "asked again");
}

#[gpui_kit::test]
fn a_page_whose_widgets_have_nothing_to_show_says_so(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let but_recent = ["quick-access", "drives", "network", "tags"];
    hide(cx, &but_recent);
    // Whether there is something isn't known yet.
    let silent = FakeSources {
        silent: true,
        ..FakeSources::default()
    };
    let (mut visual, _, _) = page_on(cx, silent);
    assert!(!glint::has_id(&mut visual, "fg-home-choose"));
    hide(cx, &but_recent);
    let (mut visual, _, _) = page_on(cx, FakeSources::default());
    assert!(
        glint::has_id(&mut visual, "fg-home-choose"),
        "with the way to the other widgets"
    );
    hide(cx, &but_recent);
    let (mut visual, _, _) = page_on(cx, used());
    assert!(!glint::has_id(&mut visual, "fg-home-choose"));
}

#[gpui_kit::test]
fn only_a_drive_that_can_be_ejected_has_the_button_for_it(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let disk = disk();
    let mut visual = home(cx, &disk, false, false);
    let button = |path: &str| id_of("fg-eject", &format!("home/{path}"));
    let there = ["C:\\", "D:\\"].map(|path| {
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.try_find(button(path)).is_some()
        })
    });
    assert_eq!(there, [false, true]);
    click(&mut visual, button("D:\\"));
    assert_eq!(disk.ejected(), ["D:\\"]);
    assert_eq!(shown(&mut visual), "", "the drive wasn't opened");
}
