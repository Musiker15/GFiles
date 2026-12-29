//! The views of a pane: the list, the tiles, the columns, the disk map and Time Machine, and what goes from one to
//! the next.

use super::commands::choose_in_palette;
use super::pairs::act;
use super::*;
use fg_views::layout_menu::row_size;
use glint_core::thumbs::Thumbnail;
use glint_explorer::core_bridge::CallError;
use glint_model::entries::Folders;
use glint_model::grid::{TileSize, cards_size, names_size};
use glint_model::groups::{DateUnit, GroupBy};
use glint_model::store::ViewMode;
use glint_views::components::file_grid::thumbnail::Ask;
use glint_views::components::shown::{Shown, shown_in};
use gpui_kit::{InputEvent as _, ScrollEvent};
use std::cell::Cell;

fn view(visual: &mut VisualTestContext) -> Option<Shown> {
    visual.update(|_, cx| shown_in(0, cx))
}

/// The names selected in the active tab.
fn chosen(visual: &mut VisualTestContext) -> Vec<String> {
    read(visual, |e| {
        let tab = e.active_tab().expect("a tab");
        let chosen = tab.rows.chosen(&tab.selection);
        chosen.into_iter().map(|entry| entry.name.clone()).collect()
    })
}

/// Ctrl and `lines` of the wheel over the element `id`.
fn zoom(visual: &mut VisualTestContext, id: (&'static str, usize), lines: f32) {
    wheel(visual, id, lines, Modifiers::control());
}

fn wheel(visual: &mut VisualTestContext, id: (&'static str, usize), lines: f32, modifiers: Modifiers) {
    // How large the pictures are is read on another thread, and moves the tiles.
    testing::settle(visual, "it is drawn", |visual| testing::has_id(visual, id));
    visual.update(|window, cx| {
        window.render_frame(cx);
        let at = window.find(id).bounds().center();
        let event = ScrollEvent {
            position: at,
            delta: ScrollDelta::Lines(point(0., lines)),
            modifiers,
            ..Default::default()
        };
        window.dispatch_event(event.to_platform_input(), cx);
    });
    frame(visual);
}

#[gpui_kit::test]
fn each_layout_draws_its_view(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    for (key, shown, id) in [
        ("ctrl-shift-4", Shown::Grid, ("file-grid-tile", 0usize)),
        ("ctrl-shift-5", Shown::Columns, ("file-row", 0)),
        ("ctrl-shift-1", Shown::List, ("file-row", 0)),
    ] {
        press(&mut visual, key);
        assert_eq!(view(&mut visual), Some(shown), "{key}");
        assert!(testing::has_id(&mut visual, id), "{key} draws {id:?}");
        assert!(
            testing::has_id(&mut visual, ("fg-status", 0usize)),
            "{key} keeps the status line"
        );
        assert_eq!(
            testing::has_id(&mut visual, "columns-parent-header"),
            shown == Shown::Columns,
            "{key}: the folder above stands beside the columns only"
        );
    }
}

#[gpui_kit::test]
fn ctrl_shift_2_shows_the_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "ctrl-shift-2");
    assert_eq!(view(&mut visual), Some(Shown::Grid));
    let view = read(&mut visual, |e| e.active_tab().expect("a tab").view);
    assert_eq!(view, ViewMode::Names);
    assert!(testing::has_id(&mut visual, ("file-grid-picture", 0usize)));
    press(&mut visual, "home");
    press(&mut visual, "down");
    assert_eq!(chosen(&mut visual), ["alpha.txt"], "the names have the keyboard");
}

#[gpui_kit::test]
fn ctrl_shift_3_shows_the_cards(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "ctrl-shift-3");
    let view = read(&mut visual, |e| e.active_tab().expect("a tab").view);
    assert_eq!(view, ViewMode::Cards);
    assert!(testing::has_id(&mut visual, ("file-grid-kind", 0usize)));
    press(&mut visual, "home");
    press(&mut visual, "right");
    assert_eq!(chosen(&mut visual), ["alpha.txt"], "the cards have the keyboard");
}

#[gpui_kit::test]
fn ctrl_shift_o_shows_the_photos(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "ctrl-shift-o");
    let view = read(&mut visual, |e| e.active_tab().expect("a tab").view);
    assert_eq!(view, ViewMode::Photos);
    assert!(testing::has_id(&mut visual, ("file-grid-tile", 0usize)));
    press(&mut visual, "home");
    press(&mut visual, "right");
    assert_eq!(chosen(&mut visual), ["alpha.txt"], "the photos have the keyboard");
    // They have the grid's sizes.
    let before = sizes(&mut visual).3;
    press(&mut visual, "ctrl-=");
    assert_ne!(sizes(&mut visual).3, before);
    press(&mut visual, "ctrl-0");
    assert_eq!(sizes(&mut visual).3, TileSize::Medium);
}

#[gpui_kit::test]
fn the_keyboard_follows_the_view(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "home");
    assert_eq!(chosen(&mut visual), ["docs"]);
    press(&mut visual, "ctrl-shift-4");
    press(&mut visual, "right");
    assert_eq!(chosen(&mut visual), ["alpha.txt"], "the tiles have it");
    press(&mut visual, "ctrl-shift-1");
    press(&mut visual, "down");
    assert_eq!(chosen(&mut visual), ["beta.md"], "the rows have it again");
}

#[gpui_kit::test]
fn the_grid_opens_a_folder_and_goes_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "ctrl-shift-4");
    press(&mut visual, "home");
    press(&mut visual, "enter");
    assert_eq!(shown(&mut visual), "C:\\x\\docs");
    press(&mut visual, "alt-left");
    assert_eq!(shown(&mut visual), "C:\\x");
    assert_eq!(view(&mut visual), Some(Shown::Grid));
}

/// Files' zoom: one step out of the smallest tiles is the list, one step into the list the smallest tiles, and what
/// the pointer is over stays under it.
#[gpui_kit::test]
fn the_zoom_goes_from_the_list_to_the_tiles_and_back_at_the_same_item(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let names = (0..400).map(|n| format!("{n:04}.bin"));
    disk.folder("C:\\x", names.map(|name| file("C:\\x", &name, 1, 0)).collect());
    let mut visual = open(cx, &disk, "C:\\x");
    press(&mut visual, "end");
    zoom(&mut visual, ("file-row", 399), 3.);
    assert_eq!(view(&mut visual), Some(Shown::Grid));
    assert_eq!(
        visual.update(|_, cx| explorer::explorer(cx).read(cx).tile_size(None, cx)),
        TileSize::Small
    );
    assert!(
        testing::has_id(&mut visual, ("file-grid-tile", 399usize)),
        "still in view"
    );
    // Up at the top, which the list has never shown since it was sent to its end.
    wheel(&mut visual, ("file-grid-tile", 399), 1000., Modifiers::none());
    zoom(&mut visual, ("file-grid-tile", 1), -3.);
    assert_eq!(view(&mut visual), Some(Shown::List));
    assert!(testing::has_id(&mut visual, ("file-row", 1usize)), "still in view");
}

/// A notch too far out of the photos is the list, and a notch back the photos again, not the grid. In another folder the
/// tiles are the grid's.
#[gpui_kit::test]
fn the_zoom_goes_back_to_the_photos_it_came_from(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    for dir in ["C:\\x", "C:\\y"] {
        let names = (0..9).map(|n| format!("{n}.jpg"));
        disk.folder(dir, names.map(|name| file(dir, &name, 1, 0)).collect());
    }
    let mut visual = open(cx, &disk, "C:\\x");
    let mode = |visual: &mut VisualTestContext| read(visual, |e| e.active_tab().expect("a tab").view);
    act(&mut visual, |e, cx| {
        e.set_tile_size(TileSize::Small, None, cx);
        e.set_view(ViewMode::Photos, None, cx);
    });
    zoom(&mut visual, ("file-grid-tile", 1), -3.);
    assert_eq!(mode(&mut visual), ViewMode::List);
    zoom(&mut visual, ("file-row", 1), 3.);
    assert_eq!(mode(&mut visual), ViewMode::Photos);
    zoom(&mut visual, ("file-grid-tile", 1), -3.);
    act(&mut visual, |e, cx| {
        e.navigate(Location::parse("C:\\y"), NavOptions::default(), cx);
    });
    act(&mut visual, |e, cx| e.set_view(ViewMode::List, None, cx));
    zoom(&mut visual, ("file-row", 1), 3.);
    assert_eq!(mode(&mut visual), ViewMode::Grid);
}

/// Counts what it is asked for, and answers nothing.
#[derive(Clone, Default)]
struct Counting {
    asked: Rc<Cell<usize>>,
    cancelled: Rc<Cell<usize>>,
}

impl ThumbSource for Counting {
    fn thumbnail(&self, _: Ask) -> Pin<Box<dyn Future<Output = Result<Thumbnail, CallError>> + Send>> {
        self.asked.set(self.asked.get() + 1);
        Box::pin(std::future::pending())
    }

    fn cancel(&self, _: &str, _: Option<Vec<String>>, _: u32) {
        self.cancelled.set(self.cancelled.get() + 1);
    }
}

#[gpui_kit::test]
fn a_hidden_view_holds_no_thumbnails(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let names = (0..100_000).map(|n| format!("{n:06}.jpg"));
    disk.folder("C:\\x", names.map(|name| file("C:\\x", &name, 1, 1)).collect());
    let source = Counting::default();
    let thumbs: Rc<dyn ThumbSource> = Rc::new(source.clone());
    THUMBS.with(|slot| slot.replace(Some(thumbs)));
    let mut visual = open(cx, &disk, "C:\\x");
    press(&mut visual, "ctrl-shift-4");
    visual.executor().advance_clock(std::time::Duration::from_secs(1));
    frame(&mut visual);
    let (asked, before) = (source.asked.get(), source.cancelled.get());
    assert!((1..500).contains(&asked), "a screenful or two of 100,000: {asked}");
    press(&mut visual, "ctrl-shift-1");
    assert!(source.cancelled.get() > before, "the tiles' pictures are called off");
}

#[gpui_kit::test]
fn the_disk_map_and_time_machine_take_the_page_and_escape_leaves_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let action = |visual: &mut VisualTestContext, action: Box<dyn Action>| {
        visual.update(|window, cx| window.dispatch_action(action, cx));
        frame(visual);
    };
    action(&mut visual, Box::new(glint_kit::actions::DiskUsage));
    assert_eq!(view(&mut visual), Some(Shown::DiskUsage));
    action(&mut visual, Box::new(glint_kit::actions::ToggleTimeMachine));
    assert_eq!(
        view(&mut visual),
        Some(Shown::TimeMachine),
        "one gives way to the other"
    );
    press(&mut visual, "escape");
    assert_eq!(view(&mut visual), Some(Shown::List));
    action(&mut visual, Box::new(glint_kit::actions::DiskUsage));
    press(&mut visual, "escape");
    assert_eq!(view(&mut visual), Some(Shown::List));
}

#[gpui_kit::test]
fn the_groups_go_from_layout_to_layout(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| e.set_group(GroupBy::Kind, cx));
    });
    for (key, heads) in [
        ("ctrl-shift-1", true),
        ("ctrl-shift-2", true),
        ("ctrl-shift-3", true),
        ("ctrl-shift-4", true),
        ("ctrl-shift-o", true),
        ("ctrl-shift-5", false),
    ] {
        press(&mut visual, key);
        assert_eq!(testing::has_id(&mut visual, ("file-group", 0usize)), heads, "{key}");
    }
}

#[gpui_kit::test]
fn the_key_for_the_adaptive_layout_turns_it_on_and_off(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let photos = (0..6).map(|n| file("C:\\photos", &format!("{n}.jpg"), 1, 0));
    disk.folder("C:\\photos", photos.collect());
    let mut visual = open(cx, &disk, "C:\\photos");
    let follows = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| explorer::explorer(cx).read(cx).follows_the_folder(None, cx))
    };
    assert_eq!(view(&mut visual), Some(Shown::Grid), "as in Files before anyone chose");
    assert!(follows(&mut visual));
    press(&mut visual, "ctrl-shift-1");
    assert_eq!(view(&mut visual), Some(Shown::List));
    press(&mut visual, "ctrl-shift-6");
    assert_eq!(view(&mut visual), Some(Shown::Grid));
    // Again, the grid stays and is the folder's own.
    press(&mut visual, "ctrl-shift-6");
    assert_eq!(view(&mut visual), Some(Shown::Grid));
    assert!(!follows(&mut visual));
}

/// The sizes there are now: of the rows, the names, the cards and the tiles.
fn sizes(visual: &mut VisualTestContext) -> (usize, usize, usize, TileSize) {
    visual.update(|_, cx| {
        let tiles = explorer::explorer(cx).read(cx).tile_size(None, cx);
        (row_size(cx), names_size(), cards_size(), tiles)
    })
}

#[gpui_kit::test]
fn the_keys_resize_the_layout_that_shows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let begin = (2, 2, 1, TileSize::Medium);
    assert_eq!(sizes(&mut visual), begin);
    for (layout, bigger) in [
        ("ctrl-shift-1", (3, 2, 1, TileSize::Medium)),
        ("ctrl-shift-2", (2, 3, 1, TileSize::Medium)),
        ("ctrl-shift-3", (2, 2, 2, TileSize::Medium)),
        ("ctrl-shift-4", (2, 2, 1, TileSize::Large)),
        ("ctrl-shift-5", (3, 2, 1, TileSize::Medium)),
        // Texts, so it comes to the rows.
        ("ctrl-shift-6", (3, 2, 1, TileSize::Medium)),
    ] {
        press(&mut visual, layout);
        for larger in ["ctrl-=", "ctrl-+"] {
            press(&mut visual, larger);
            assert_eq!(sizes(&mut visual), bigger, "{layout} {larger}");
            press(&mut visual, "ctrl--");
            assert_eq!(sizes(&mut visual), begin, "{layout} and back");
        }
        press(&mut visual, "ctrl-=");
        press(&mut visual, "ctrl-0");
        assert_eq!(sizes(&mut visual), begin, "{layout} as usual");
    }
}

#[gpui_kit::test]
fn the_smallest_and_the_biggest_stay(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    for (layout, steps) in [("ctrl-shift-1", 5), ("ctrl-shift-2", 5), ("ctrl-shift-3", 4)] {
        press(&mut visual, layout);
        let size = |visual: &mut VisualTestContext| {
            let (rows, names, cards, _) = sizes(visual);
            match layout {
                "ctrl-shift-1" => rows,
                "ctrl-shift-2" => names,
                _ => cards,
            }
        };
        for (key, end) in [("ctrl-=", steps), ("ctrl--", 1)] {
            for _ in 0..7 {
                press(&mut visual, key);
            }
            assert_eq!(size(&mut visual), end, "{layout} {key}");
        }
    }
}

#[gpui_kit::test]
fn where_no_files_show_the_keys_resize_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let begin = sizes(&mut visual);
    visual.update(|window, cx| window.dispatch_action(Box::new(glint_kit::actions::DiskUsage), cx));
    frame(&mut visual);
    press(&mut visual, "ctrl-=");
    assert_eq!(sizes(&mut visual), begin, "on the disk map");
    press(&mut visual, "escape");
    press(&mut visual, "ctrl-t");
    assert_eq!(view(&mut visual), Some(Shown::ThisPc));
    press(&mut visual, "ctrl-=");
    assert_eq!(sizes(&mut visual), begin, "on the home page");
    press(&mut visual, "ctrl-w");
    press(&mut visual, "ctrl-,");
    press(&mut visual, "ctrl-=");
    assert_eq!(sizes(&mut visual), begin, "in the settings");
}

#[gpui_kit::test]
fn a_view_is_kept_for_each_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "ctrl-shift-4");
    press(&mut visual, "ctrl-t");
    assert_eq!(view(&mut visual), Some(Shown::ThisPc));
    press(&mut visual, "ctrl-w");
    assert_eq!(view(&mut visual), Some(Shown::Grid));
    assert_eq!(
        read(&mut visual, |e| e.active_tab().map(|tab| tab.view)),
        Some(ViewMode::Grid)
    );
}

/// The commands for sorting and grouping that Files has and Glint doesn't.
#[gpui_kit::test]
fn the_palette_turns_the_groups_and_turns_them_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let group = |visual: &mut VisualTestContext| read(visual, |e| e.active_tab().expect("a tab").group);
    let sort = |visual: &mut VisualTestContext| read(visual, |e| e.active_tab().expect("a tab").sort);
    choose_in_palette(&mut visual, "Group by Date modified");
    assert_eq!(group(&mut visual).by, GroupBy::Date);
    // The newest dates come first until then.
    for wanted in [false, true] {
        choose_in_palette(&mut visual, "Groups the other way round");
        assert_eq!(group(&mut visual).desc, Some(wanted));
    }
    for wanted in [DateUnit::Month, DateUnit::Day, DateUnit::Year] {
        choose_in_palette(&mut visual, "Switch between groups by year, month and day");
        assert_eq!(group(&mut visual).unit, wanted);
    }
    for wanted in [true, false] {
        choose_in_palette(&mut visual, "Sort the other way round");
        assert_eq!(sort(&mut visual).desc, wanted);
    }
    choose_in_palette(&mut visual, "Sort files first");
    let folders = read(&mut visual, |e| e.active_tab().expect("a tab").folders);
    assert_eq!(folders, Folders::Last);
}

/// Both reach the list and the window, wherever the palette had the keyboard.
#[gpui_kit::test]
fn the_palette_fits_the_columns_and_opens_the_dialog_with_all_of_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let kept =
        |visual: &mut VisualTestContext| visual.update(|_, cx| glint_explorer::state::settings(cx).columns.clone());
    let before = kept(&mut visual);
    choose_in_palette(&mut visual, "Fit all columns");
    assert_ne!(kept(&mut visual), before);
    choose_in_palette(&mut visual, "Choose columns…");
    assert!(testing::has(&mut visual, "Choose columns"));
}

#[gpui_kit::test]
fn what_a_search_found_is_said_over_it_with_the_way_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let bar = ("pane-search-bar", 0usize);
    assert!(!testing::has_id(&mut visual, bar));
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            e.run_find("alpha", &explorer::Wider::default(), cx).detach();
        });
    });
    frame(&mut visual);
    assert!(testing::has_id(&mut visual, bar));
    press(&mut visual, "escape");
    assert!(!testing::has_id(&mut visual, bar));
}

#[gpui_kit::test]
fn a_folder_has_a_head_and_its_readme_where_they_are_wanted(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    // The card reads the file itself.
    let dir = std::env::temp_dir().join(format!("fg-readme-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("README.md"), "# About these").unwrap();
    let place = dir.to_str().unwrap();
    let disk = disk();
    disk.folder(
        place,
        vec![file(place, "README.md", 1024, 0), file(place, "photo.jpg", 2048, 0)],
    );
    let mut visual = open(cx, &disk, place);
    let there = |visual: &mut VisualTestContext| {
        [
            testing::has_id(visual, "pane-head-title"),
            testing::has_id(visual, "readme-card"),
        ]
    };
    let turn = |visual: &mut VisualTestContext, on: bool| {
        visual.update(|_, cx| {
            choices::change(cx, |choices| choices.folder_head = on);
            glint_explorer::state::update(cx, |s| s.folder.show_readme = on);
        });
        frame(visual);
    };
    turn(&mut visual, false);
    assert_eq!(there(&mut visual), [false, false]);
    turn(&mut visual, true);
    testing::until(&mut visual, "both", frame, |visual| there(visual) == [true, true]);
    std::fs::remove_dir_all(&dir).unwrap();
    // The home page has neither, nor has a folder without the file.
    press(&mut visual, "ctrl-t");
    assert_eq!(there(&mut visual), [false, false]);
    press(&mut visual, "ctrl-w");
    act(&mut visual, |e, cx| {
        e.navigate(Location::parse("C:\\one"), NavOptions::default(), cx);
    });
    frame(&mut visual);
    assert_eq!(there(&mut visual), [true, false]);
}
