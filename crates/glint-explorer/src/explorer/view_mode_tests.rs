//! Headless tests of list, grid and columns (`view_mode.rs`): a list or a grid is the folder's while each folder keeps
//! its own view, and the tab's otherwise.

use super::fake::*;
use super::*;
use crate::testing;
use glint_model::columns::{ColumnId, FolderKind};
use glint_model::entries::{Folders, Sort, SortKey, Then};
use glint_model::grid::TileSize;
use glint_model::habits::{FirstLayout, Habits, habits, set_habits};
use glint_model::location::Location;
use glint_model::paths::{GALLERY, THIS_PC};
use glint_model::store::{AppState, FolderView, Session, SessionPane, Workspace};
use gpui_kit::{Entity, TestAppContext};
use std::cell::RefCell;
use std::rc::Rc;

const A: &str = "C:\\a";
const B: &str = "C:\\b";
const C: &str = "C:\\c";

struct Rig {
    explorer: Entity<Explorer>,
    events: Rc<RefCell<Vec<ExplorerEvent>>>,
}

impl ExplorerRig for Rig {
    fn explorer(&self) -> &Entity<Explorer> {
        &self.explorer
    }
}

impl EventRig for Rig {
    fn event_log(&self) -> &Rc<RefCell<Vec<ExplorerEvent>>> {
        &self.events
    }
}

impl GoAsserts for Rig {}

/// `C:\` with the folders `a`, `b` and `c`, a file in each, and a Gallery with one picture.
fn rig(cx: &mut TestAppContext) -> Rig {
    let (explorer, disk, events) = explorer_on_disk(cx);
    disk.folder(
        "C:\\",
        vec![folder("C:\\", "a"), folder("C:\\", "b"), folder("C:\\", "c")],
    );
    disk.folder(A, vec![file(A, "one.txt", 1, 1)]);
    disk.folder(B, vec![file(B, "two.txt", 1, 1)]);
    disk.folder(C, vec![file(C, "three.txt", 1, 1)]);
    disk.folder(GALLERY, vec![file(A, "photo.jpg", 1, 1)]);
    Rig { explorer, events }
}

/// [`rig`], its window opened again on last time's tabs: one pane with a tab on each of `tabs`, shown so.
fn rig_restored(cx: &mut TestAppContext, tabs: &[(&str, ViewMode)]) -> Rig {
    let r = rig(cx);
    let session = Session {
        dual: false,
        active_pane: 0,
        mosaic: None,
        panes: vec![SessionPane {
            paths: tabs.iter().map(|(path, _)| Location::parse(path)).collect(),
            active: 0,
            views: Some(tabs.iter().map(|(_, view)| *view).collect()),
            tiles: None,
            sets: None,
            ..SessionPane::default()
        }],
    };
    r.run(cx, |e, cx| {
        let saved = AppState {
            session: Some(session),
            ..Default::default()
        };
        e.set_memory(Memory::from_app_state(saved), cx);
    });
    r.task(cx, |e, cx| e.init_explorer(Vec::new(), cx));
    r
}

impl Rig {
    fn choose(&self, cx: &mut TestAppContext, view: ViewMode) {
        self.run(cx, |e, cx| e.set_view(view, None, cx));
    }

    /// How the active tab shows its items.
    fn shown(&self, cx: &TestAppContext) -> ViewMode {
        self.read(cx, |e| e.active_tab().expect("a tab").view)
    }

    /// Opens `path` in the active tab, and says how it is shown.
    fn opened(&self, cx: &mut TestAppContext, path: &str) -> ViewMode {
        self.go(cx, path);
        self.shown(cx)
    }

    /// Goes a place back, and says how it is shown.
    fn back(&self, cx: &mut TestAppContext) -> ViewMode {
        assert!(self.task(cx, Explorer::go_back));
        self.shown(cx)
    }

    /// The list or grid kept for `path`.
    fn kept(&self, cx: &TestAppContext, path: &str) -> Option<ViewMode> {
        self.read(cx, |e| {
            e.memory().folder_view(&Location::parse(path)).and_then(|own| own.view)
        })
    }

    /// Searches the active tab's folder by name.
    fn find(&self, cx: &mut TestAppContext, query: &str) {
        self.task(cx, |e, cx| {
            e.set_filter(query, None, cx);
            e.run_find(query, &Wider::default(), cx)
        });
        assert!(self.run_of(cx).is_some(), "the results are shown");
    }

    /// What the session keeps of how each tab of the first pane shows folders.
    fn session(&self, cx: &TestAppContext) -> Vec<ViewMode> {
        self.read(cx, |e| e.workspace_layout().0.panes[0].views.clone())
            .expect("the tabs' views")
    }
}

fn per_folder(cx: &mut TestAppContext, on: bool) {
    cx.update(|cx| crate::state::update(cx, |settings| settings.folder.per_folder_views = on));
    cx.run_until_parked();
}

const PHOTOS: &str = "C:\\photos";

/// [`rig`] with a folder of five files named `one.<ext>` for each of `kinds`, and every layout offered.
fn rig_of(cx: &mut TestAppContext, first_layout: FirstLayout, kinds: &[(&str, &str)]) -> (Rig, FakeDisk) {
    let (explorer, disk, events) = explorer_on_disk(cx);
    disk.folder(A, vec![file(A, "one.txt", 1, 1)]);
    disk.folder(B, vec![file(B, "two.txt", 1, 1)]);
    for (path, ext) in kinds {
        fill(&disk, path, ext, 5);
    }
    set_habits(Habits {
        all_layouts: true,
        first_layout,
        ..habits()
    });
    (Rig { explorer, events }, disk)
}

/// Puts `count` files that end in `ext` into `path`, and nothing else.
fn fill(disk: &FakeDisk, path: &str, ext: &str, count: usize) {
    let files = (0..count).map(|n| file(path, &format!("{n}.{ext}"), 1, 1));
    disk.folder(path, files.collect());
}

#[gpui_kit::test]
fn a_folder_of_pictures_opens_as_a_grid(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (r, _) = rig_of(cx, FirstLayout::Adaptive, &[(PHOTOS, "jpg")]);
    assert_eq!(r.opened(cx, PHOTOS), ViewMode::Grid);
    assert!(r.explorer.read_with(cx, |e, cx| e.follows_the_folder(None, cx)));
    assert_eq!(r.opened(cx, A), ViewMode::List, "and the next as suits that one");
    assert_eq!(r.back(cx), ViewMode::Grid);
    assert_eq!(r.kept(cx, PHOTOS), None, "nobody chose it");
}

#[gpui_kit::test]
fn music_and_videos_too_and_text_not(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let kinds = [("C:\\songs", "mp3"), ("C:\\films", "mp4"), ("C:\\notes", "txt")];
    let (r, disk) = rig_of(cx, FirstLayout::Adaptive, &kinds);
    assert_eq!(r.opened(cx, "C:\\songs"), ViewMode::Grid);
    assert_eq!(r.opened(cx, "C:\\films"), ViewMode::Grid);
    assert_eq!(r.opened(cx, "C:\\notes"), ViewMode::List);
    fill(&disk, "C:\\few", "jpg", 4);
    assert_eq!(r.opened(cx, "C:\\few"), ViewMode::List, "four files say too little");
}

#[gpui_kit::test]
fn a_layout_someone_chose_stays(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (r, _) = rig_of(cx, FirstLayout::Adaptive, &[(PHOTOS, "jpg")]);
    r.go(cx, PHOTOS);
    r.choose(cx, ViewMode::Cards);
    assert!(!r.explorer.read_with(cx, |e, cx| e.follows_the_folder(None, cx)));
    r.go(cx, A);
    assert_eq!(r.back(cx), ViewMode::Cards);
    // In columns a tab stays until something else is chosen.
    r.go(cx, A);
    r.choose(cx, ViewMode::Columns);
    assert_eq!(r.opened(cx, PHOTOS), ViewMode::Columns);
}

/// The grid it is shown as already, but from now on whatever comes into the folder.
#[gpui_kit::test]
fn choosing_the_layout_it_has_already_keeps_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (r, disk) = rig_of(cx, FirstLayout::Adaptive, &[(PHOTOS, "jpg")]);
    r.go(cx, PHOTOS);
    r.events.borrow_mut().clear();
    r.choose(cx, ViewMode::Grid);
    let tab = r.read(cx, Explorer::active_tab_id);
    assert!(
        r.events.borrow().contains(&ExplorerEvent::TabChanged(tab)),
        "the button says so"
    );
    assert!(!r.explorer.read_with(cx, |e, cx| e.follows_the_folder(None, cx)));
    fill(&disk, PHOTOS, "txt", 9);
    r.go(cx, A);
    assert_eq!(r.back(cx), ViewMode::Grid);
}

#[gpui_kit::test]
fn adaptive_shows_pictures_and_videos_as_photos_when_asked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let kinds = [(PHOTOS, "jpg"), (B, "mp4"), (C, "mp3")];
    let (r, _) = rig_of(cx, FirstLayout::Adaptive, &kinds);
    set_habits(Habits {
        adaptive_photos: true,
        ..habits()
    });
    assert_eq!(r.opened(cx, PHOTOS), ViewMode::Photos);
    assert!(r.explorer.read_with(cx, |e, cx| e.follows_the_folder(None, cx)));
    assert_eq!(r.opened(cx, B), ViewMode::Photos);
    // Songs are told apart by their covers, which are square.
    assert_eq!(r.opened(cx, C), ViewMode::Grid);
    assert_eq!(r.opened(cx, A), ViewMode::List);
    // A folder's own choice counts more.
    r.go(cx, PHOTOS);
    r.choose(cx, ViewMode::Grid);
    r.go(cx, A);
    assert_eq!(r.back(cx), ViewMode::Grid);
    // As before without the setting.
    set_habits(Habits {
        adaptive_photos: false,
        ..habits()
    });
    assert_eq!(r.opened(cx, B), ViewMode::Grid);
}

#[gpui_kit::test]
fn photos_are_a_layout_a_folder_keeps(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (r, _) = rig_of(cx, FirstLayout::Details, &[(PHOTOS, "jpg")]);
    r.go(cx, PHOTOS);
    r.choose(cx, ViewMode::Photos);
    assert_eq!(r.opened(cx, A), ViewMode::List);
    assert_eq!(r.back(cx), ViewMode::Photos);
}

#[gpui_kit::test]
fn a_tab_that_comes_back_on_pictures_is_a_grid(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (r, _) = rig_of(cx, FirstLayout::Adaptive, &[(PHOTOS, "jpg")]);
    let there = LaunchTarget {
        path: Location::parse(PHOTOS),
        select: None,
    };
    r.task(cx, |e, cx| e.init_explorer(vec![there], cx));
    assert_eq!(r.shown(cx), ViewMode::Grid);
}

#[gpui_kit::test]
fn adaptive_takes_the_choice_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for first in [FirstLayout::Adaptive, FirstLayout::Names] {
        let (r, _) = rig_of(cx, first, &[(PHOTOS, "jpg")]);
        for chosen in [ViewMode::List, ViewMode::Columns] {
            r.go(cx, PHOTOS);
            r.choose(cx, chosen);
            r.run(cx, |e, cx| e.follow_the_folder(None, cx));
            assert_eq!(r.shown(cx), ViewMode::Grid, "{first:?}, {chosen:?}");
            assert!(r.explorer.read_with(cx, |e, cx| e.follows_the_folder(None, cx)));
            r.go(cx, A);
            assert_eq!(r.back(cx), ViewMode::Grid, "and from then on");
        }
    }
}

#[gpui_kit::test]
fn files_that_come_later_dont_turn_the_layout(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (r, disk) = rig_of(cx, FirstLayout::Adaptive, &[(PHOTOS, "jpg")]);
    r.go(cx, PHOTOS);
    fill(&disk, PHOTOS, "txt", 9);
    r.task(cx, |e, cx| e.reload(None, cx));
    assert_eq!(r.read(cx, |e| e.active_tab().expect("a tab").rows.len()), 9);
    assert_eq!(r.shown(cx), ViewMode::Grid);
    // A search and its end are no opening either.
    r.find(cx, "3");
    r.run(cx, Explorer::clear_find);
    assert_eq!(r.shown(cx), ViewMode::Grid);
    r.go(cx, A);
    assert_eq!(
        r.back(cx),
        ViewMode::List,
        "the next time it opens it is a folder of texts"
    );
}

#[gpui_kit::test]
fn with_one_layout_for_all_there_is_no_adaptive(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (r, _) = rig_of(cx, FirstLayout::Adaptive, &[(PHOTOS, "jpg")]);
    per_folder(cx, false);
    assert_eq!(r.opened(cx, PHOTOS), ViewMode::List);
    assert!(!r.explorer.read_with(cx, |e, cx| e.can_follow_the_folder(None, cx)));
    r.run(cx, |e, cx| e.follow_the_folder(None, cx));
    assert_eq!(r.shown(cx), ViewMode::List);
    per_folder(cx, true);
}

#[gpui_kit::test]
fn glint_opens_folders_as_before(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (r, _) = rig_of(cx, FirstLayout::AsLeft, &[(PHOTOS, "jpg")]);
    assert_eq!(r.opened(cx, PHOTOS), ViewMode::List);
    assert!(!r.explorer.read_with(cx, |e, cx| e.follows_the_folder(None, cx)));
}

#[gpui_kit::test]
fn a_fixed_default_is_what_new_folders_open_as(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for (first, view) in [
        (FirstLayout::Details, ViewMode::List),
        (FirstLayout::Names, ViewMode::Names),
        (FirstLayout::Cards, ViewMode::Cards),
        (FirstLayout::Grid, ViewMode::Grid),
        (FirstLayout::Columns, ViewMode::Columns),
    ] {
        let (r, _) = rig_of(cx, first, &[(PHOTOS, "jpg")]);
        assert_eq!(r.opened(cx, PHOTOS), view);
        assert_eq!(r.opened(cx, A), view);
        let other = if view == ViewMode::Cards {
            ViewMode::List
        } else {
            ViewMode::Cards
        };
        r.choose(cx, other);
        assert_eq!(r.opened(cx, B), view, "a choice in one folder is that folder's");
        assert_eq!(r.back(cx), other);
    }
}

#[gpui_kit::test]
fn the_setting_works_at_the_next_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (r, _) = rig_of(cx, FirstLayout::Adaptive, &[(PHOTOS, "jpg")]);
    r.go(cx, PHOTOS);
    set_habits(Habits {
        first_layout: FirstLayout::Names,
        ..habits()
    });
    cx.update(|cx| crate::state::update(cx, |_| {}));
    cx.run_until_parked();
    assert_eq!(r.shown(cx), ViewMode::Grid, "what is open stays as it is");
    assert_eq!(r.opened(cx, A), ViewMode::Names);
}

/// The switches in Settings did nothing while each folder kept its own, and so were greyed out.
#[gpui_kit::test]
fn folders_begin_with_the_columns_of_the_settings(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (r, _) = rig_of(cx, FirstLayout::Details, &[(PHOTOS, "jpg")]);
    let columns = |cx: &TestAppContext| r.read(cx, |e| e.active_tab().expect("a tab").columns.clone());
    let choose = |cx: &mut TestAppContext, list: &[ColumnId]| {
        let list = list.to_vec();
        cx.update(|cx| crate::state::update(cx, |settings| settings.list_columns = list));
        cx.run_until_parked();
    };
    r.go(cx, A);
    choose(cx, &[ColumnId::Tags, ColumnId::Size]);
    assert_eq!(columns(cx), [ColumnId::Tags, ColumnId::Size], "at once");
    r.go(cx, PHOTOS);
    assert!(columns(cx).contains(&ColumnId::Taken), "what suits pictures stays");
    r.go(cx, B);
    r.run(cx, |e, cx| e.set_columns(vec![ColumnId::Type], cx));
    choose(cx, &[ColumnId::Modified]);
    assert_eq!(columns(cx), [ColumnId::Type], "and so does what someone chose there");
    r.go(cx, A);
    assert_eq!(columns(cx), [ColumnId::Modified]);
    // In Glint the settings count only while all folders are alike.
    set_habits(Habits::default());
    choose(cx, &[ColumnId::Size]);
    assert_eq!(columns(cx), FolderKind::General.def().columns);
}

/// Issue 57: choosing a grid or a list changed the tab, so the last choice was how every folder showed.
#[gpui_kit::test]
fn a_folder_keeps_the_list_or_grid_chosen_in_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    r.choose(cx, ViewMode::Grid);
    assert_eq!(r.kept(cx, A), Some(ViewMode::Grid));
    assert_eq!(
        r.opened(cx, B),
        ViewMode::List,
        "a grid in one folder is not one in the next"
    );
    r.choose(cx, ViewMode::List);
    assert_eq!(r.opened(cx, A), ViewMode::Grid);
    assert_eq!(r.opened(cx, B), ViewMode::List);
    assert_eq!(r.back(cx), ViewMode::Grid);
    assert_eq!(r.opened(cx, C), ViewMode::List, "one that was never set");
    assert_eq!(r.kept(cx, C), None, "opening it chooses nothing");
    // In any tab.
    r.run(cx, |e, cx| e.new_tab(Some(Location::parse(A)), cx));
    assert_eq!(r.shown(cx), ViewMode::Grid);
    r.choose(cx, ViewMode::List);
    assert_eq!(r.opened(cx, B), ViewMode::List);
    assert_eq!(r.opened(cx, A), ViewMode::List, "as last chosen");
}

#[gpui_kit::test]
fn a_choice_is_told_once_and_one_that_stands_already_not_at_all(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    let told = |r: &Rig, event: &ExplorerEvent| r.events().iter().filter(|e| *e == event).count();
    r.event_log().borrow_mut().clear();
    r.choose(cx, ViewMode::Grid);
    let tab = r.read(cx, Explorer::active_tab_id);
    assert_eq!(told(&r, &ExplorerEvent::MemoryChanged), 1);
    assert_eq!(told(&r, &ExplorerEvent::ViewChanged(tab)), 1);
    r.event_log().borrow_mut().clear();
    r.choose(cx, ViewMode::Grid);
    assert!(r.events().is_empty(), "{:?}", r.events());
}

/// The other pane on the folder stays as it is, whichever way its files are read again.
#[gpui_kit::test]
fn a_folder_shown_in_both_panes_changes_only_where_it_was_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    r.run(cx, Explorer::toggle_dual);
    let panes = |r: &Rig, cx: &TestAppContext| r.read(cx, |e| [0, 1].map(|pane| e.pane_tab(pane).expect("a tab").view));
    r.choose(cx, ViewMode::Grid);
    assert_eq!(panes(&r, cx), [ViewMode::List, ViewMode::Grid]);
    let left = r.read(cx, |e| e.pane_tab_id(0));
    r.task(cx, |e, cx| e.reload(Some(left), cx));
    assert_eq!(panes(&r, cx), [ViewMode::List, ViewMode::Grid]);
    // Opened there again, it is as it is kept.
    r.run(cx, |e, cx| e.focus_pane(0, cx));
    r.go(cx, B);
    r.go(cx, A);
    assert_eq!(panes(&r, cx), [ViewMode::Grid, ViewMode::Grid]);
}

#[gpui_kit::test]
fn the_gallery_is_a_grid_until_it_is_made_a_list_and_leaves_other_folders_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    assert_eq!(r.opened(cx, GALLERY), ViewMode::Grid);
    assert_eq!(
        r.opened(cx, B),
        ViewMode::List,
        "the folder after it is no grid for that"
    );
    r.go(cx, GALLERY);
    r.choose(cx, ViewMode::List);
    r.go(cx, B);
    assert_eq!(r.opened(cx, GALLERY), ViewMode::List);
}

#[gpui_kit::test]
fn columns_stay_from_folder_to_folder_until_a_list_or_a_grid_is_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, B);
    r.choose(cx, ViewMode::Grid);
    r.go(cx, A);
    r.choose(cx, ViewMode::Columns);
    assert_eq!(r.kept(cx, A), None, "they are the tab's");
    assert_eq!(r.opened(cx, C), ViewMode::Columns);
    assert_eq!(r.opened(cx, B), ViewMode::Columns, "a folder kept as a grid too");
    assert_eq!(r.opened(cx, GALLERY), ViewMode::Grid, "a wall of pictures");
    assert_eq!(r.opened(cx, C), ViewMode::Columns, "and on in columns after it");
    assert_eq!(r.session(cx), [ViewMode::Columns]);
    r.run(cx, |e, cx| e.new_tab(Some(Location::parse(A)), cx));
    assert_eq!(r.shown(cx), ViewMode::Columns, "a tab made from it");
    // A list in one folder ends them for the tab.
    r.choose(cx, ViewMode::List);
    assert_eq!(r.kept(cx, A), Some(ViewMode::List));
    assert_eq!(r.opened(cx, C), ViewMode::List);
    assert_eq!(r.opened(cx, B), ViewMode::Grid, "kept all along");
    assert_eq!(r.session(cx), [ViewMode::Columns, ViewMode::List]);
}

#[gpui_kit::test]
fn a_saved_view_comes_back_as_it_was(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let tabs = ViewMode::ALL.map(|view| (A, view));
    let r = rig_restored(cx, &tabs);
    assert_eq!(r.session(cx), ViewMode::ALL);
    let tabs = r.read(cx, |e| e.panes()[0].tabs.clone());
    for (tab, view) in tabs.into_iter().zip(ViewMode::ALL) {
        r.run(cx, |e, cx| e.activate_tab(tab, cx));
        assert_eq!(r.shown(cx), view);
    }
}

#[gpui_kit::test]
fn each_folder_keeps_names_and_cards(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    for (folder, view) in [(A, ViewMode::Names), (B, ViewMode::Cards)] {
        r.go(cx, folder);
        r.choose(cx, view);
        assert_eq!(r.kept(cx, folder), Some(view));
    }
    assert_eq!(r.opened(cx, C), ViewMode::List, "one that was never set");
    assert_eq!(r.opened(cx, A), ViewMode::Names);
    assert_eq!(r.opened(cx, B), ViewMode::Cards);
}

/// What a tab showed was every folder's until now: one that was all grids goes on so.
#[gpui_kit::test]
fn a_tab_of_grids_from_before_goes_on_with_them_until_a_list_is_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig_restored(cx, &[(A, ViewMode::Grid), (B, ViewMode::List)]);
    assert_eq!(r.shown(cx), ViewMode::Grid);
    assert_eq!(r.opened(cx, B), ViewMode::Grid);
    r.choose(cx, ViewMode::Grid);
    assert_eq!(r.opened(cx, C), ViewMode::Grid, "a grid chosen here is no end of them");
    assert_eq!(r.session(cx), [ViewMode::Grid, ViewMode::List]);
    // Neither are columns.
    r.choose(cx, ViewMode::Columns);
    r.choose(cx, ViewMode::Grid);
    assert_eq!(r.opened(cx, A), ViewMode::Grid);
    r.run(cx, |e, cx| e.new_tab(Some(Location::parse("C:\\")), cx));
    assert_eq!(r.shown(cx), ViewMode::Grid, "a tab made from it");
    r.choose(cx, ViewMode::List);
    assert_eq!(r.opened(cx, A), ViewMode::List);
    assert_eq!(r.opened(cx, B), ViewMode::Grid, "kept for it");
    // The first tab has its grids still.
    r.run(cx, |e, cx| {
        let first = e.panes()[0].tabs[0];
        e.activate_tab(first, cx);
    });
    assert_eq!(r.shown(cx), ViewMode::Grid);
    // A list ends them there too, and the folder before it comes back as it was left.
    r.go(cx, "C:\\");
    r.choose(cx, ViewMode::List);
    assert_eq!(r.back(cx), ViewMode::Grid);
    assert_eq!(r.kept(cx, A), None);
    r.go(cx, B);
    assert_eq!(r.opened(cx, A), ViewMode::List, "opened anew, it is like the others");
}

#[gpui_kit::test]
fn results_are_shown_as_chosen_for_them_and_the_folder_as_before(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\");
    r.go(cx, A);
    r.find(cx, "one");
    assert_eq!(r.shown(cx), ViewMode::List, "as the folder was");
    r.choose(cx, ViewMode::Grid);
    assert_eq!(r.shown(cx), ViewMode::Grid);
    assert_eq!(r.kept(cx, A), None, "the results are not the folder");
    // Left for a folder and back: as they were left, and so is the folder before them.
    assert_eq!(r.opened(cx, B), ViewMode::List);
    assert_eq!(r.back(cx), ViewMode::Grid);
    assert!(r.run_of(cx).is_some());
    assert_eq!(r.back(cx), ViewMode::List);
    assert!(r.run_of(cx).is_none());
    assert!(r.task(cx, Explorer::go_forward));
    assert_eq!(r.shown(cx), ViewMode::Grid);
    // Escape.
    r.run(cx, Explorer::clear_find);
    assert_eq!(r.shown(cx), ViewMode::List);
    // A folder that is a grid shows what is found in it as one.
    r.choose(cx, ViewMode::Grid);
    r.find(cx, "one");
    assert_eq!(r.shown(cx), ViewMode::Grid);
}

/// New folder leaves the results for the folder too, and by a way of its own.
#[gpui_kit::test]
fn a_new_folder_made_from_the_results_is_seen_in_the_folder_as_it_is_kept(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    r.find(cx, "one");
    r.choose(cx, ViewMode::Grid);
    r.task(cx, |e, cx| e.new_item(NewItem::Folder, cx));
    assert!(r.run_of(cx).is_none(), "the results are left");
    assert_eq!(r.shown(cx), ViewMode::List);
}

#[gpui_kit::test]
fn a_folder_made_like_the_others_again_is_shown_as_they_are_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    r.choose(cx, ViewMode::Grid);
    r.run(cx, Explorer::toggle_dual);
    let shown = |r: &Rig, cx: &TestAppContext| r.read(cx, |e| [0, 1].map(|pane| e.pane_tab(pane).expect("a tab").view));
    assert_eq!(
        shown(&r, cx),
        [ViewMode::Grid, ViewMode::Grid],
        "a second pane on it too"
    );
    r.run(cx, |e, cx| e.reset_folder_view(&Location::parse(A), cx));
    assert_eq!(shown(&r, cx), [ViewMode::List, ViewMode::List]);
    assert_eq!(r.kept(cx, A), None);
}

#[gpui_kit::test]
fn without_the_setting_a_tab_shows_every_folder_one_way(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    per_folder(cx, false);
    r.go(cx, A);
    r.choose(cx, ViewMode::Grid);
    assert_eq!(r.kept(cx, A), None);
    assert_eq!(r.opened(cx, B), ViewMode::Grid);
    assert_eq!(r.session(cx), [ViewMode::Grid]);
    r.run(cx, |e, cx| e.new_tab(Some(Location::parse(C)), cx));
    assert_eq!(r.shown(cx), ViewMode::Grid, "a tab made from it");
    r.choose(cx, ViewMode::List);
    assert_eq!(r.opened(cx, GALLERY), ViewMode::List);
    // Results are the tab's too.
    r.go(cx, A);
    r.find(cx, "one");
    r.choose(cx, ViewMode::Grid);
    r.run(cx, Explorer::clear_find);
    assert_eq!(r.shown(cx), ViewMode::Grid);
    r.run(cx, |e, cx| {
        let first = e.panes()[0].tabs[0];
        e.activate_tab(first, cx);
    });
    assert_eq!(r.shown(cx), ViewMode::Grid, "each tab its own way");
}

#[gpui_kit::test]
fn switching_the_setting_is_seen_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    r.choose(cx, ViewMode::Grid);
    // Off: the tab goes on as it is, now everywhere.
    per_folder(cx, false);
    assert_eq!(r.shown(cx), ViewMode::Grid);
    assert_eq!(r.opened(cx, B), ViewMode::Grid);
    r.choose(cx, ViewMode::List);
    assert_eq!(r.opened(cx, A), ViewMode::List);
    // On: the folder is as it was kept.
    per_folder(cx, true);
    assert_eq!(r.shown(cx), ViewMode::Grid);
    assert_eq!(r.opened(cx, B), ViewMode::List);
}

/// This PC keeps no view, so what is chosen there is for the folders that have none.
#[gpui_kit::test]
fn a_choice_on_this_pc_is_the_tabs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    r.choose(cx, ViewMode::List);
    r.go(cx, THIS_PC);
    r.choose(cx, ViewMode::Grid);
    assert_eq!(r.opened(cx, B), ViewMode::Grid);
    assert_eq!(r.opened(cx, A), ViewMode::List, "kept for it");
}

/// What a tab hands on is how it shows folders, not the view that the one it is in keeps.
#[gpui_kit::test]
fn a_tab_made_from_another_takes_over_its_way_and_not_its_folders(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    r.choose(cx, ViewMode::Grid);
    assert_eq!(r.session(cx), [ViewMode::List]);
    r.run(cx, |e, cx| e.new_tab(Some(Location::parse(B)), cx));
    assert_eq!(r.shown(cx), ViewMode::List);
    let first = r.read(cx, |e| e.panes()[0].tabs[0]);
    r.run(cx, |e, cx| e.duplicate_tab(first, cx));
    assert_eq!((r.path(cx).as_str(), r.shown(cx)), (A, ViewMode::Grid));
    r.run(cx, |e, cx| e.close_tab(None, cx));
    r.run(cx, Explorer::reopen_closed_tab);
    assert_eq!((r.path(cx).as_str(), r.shown(cx)), (A, ViewMode::Grid), "brought back");
    assert_eq!(r.opened(cx, C), ViewMode::List);
}

/// A tab that opens on a folder kept as a grid is one from its first frame, not an empty list until it is read.
#[gpui_kit::test]
fn a_new_tab_is_shown_as_its_folder_is_kept_before_that_is_read(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    r.choose(cx, ViewMode::Grid);
    r.go(cx, B);
    let before = |r: &Rig, cx: &mut TestAppContext, path: &str| {
        let shown = r.explorer.update(cx, |e, cx| {
            e.new_tab(Some(Location::parse(path)), cx);
            let tab = e.active_tab().expect("a tab");
            assert!(tab.listing.is_none());
            tab.view
        });
        cx.run_until_parked();
        shown
    };
    assert_eq!(before(&r, cx, A), ViewMode::Grid);
    assert_eq!(before(&r, cx, GALLERY), ViewMode::Grid);
    assert_eq!(before(&r, cx, C), ViewMode::List);
}

#[gpui_kit::test]
fn a_workspace_keeps_each_tabs_way_and_the_folders_keep_theirs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    r.choose(cx, ViewMode::Grid);
    r.run(cx, |e, cx| e.new_tab(Some(Location::parse(B)), cx));
    r.choose(cx, ViewMode::Columns);
    assert_eq!(r.session(cx), [ViewMode::List, ViewMode::Columns]);
    let (session, scrolls) = r.read(cx, Explorer::workspace_layout);
    let kept = Workspace {
        session,
        scrolls,
        ..Workspace::default()
    };
    r.choose(cx, ViewMode::List);
    r.run(cx, |e, cx| e.set_tile_size(TileSize::Huge, None, cx));
    // The tab that is on the folder already is the one that stays, in columns again.
    assert!(r.run(cx, |e, cx| e.apply_workspace(&kept, cx)));
    assert_eq!((r.path(cx).as_str(), r.shown(cx)), (B, ViewMode::Columns));
    r.run(cx, |e, cx| e.select_tab(1, cx));
    assert_eq!((r.path(cx).as_str(), r.shown(cx)), (A, ViewMode::Grid));
}

#[gpui_kit::test]
fn views_that_come_with_an_import_show_at_once_and_go_with_its_undo(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    per_folder(cx, true);
    r.go(cx, A);
    assert_eq!(r.shown(cx), ViewMode::List);
    let cards = FolderView {
        view: Some(ViewMode::Cards),
        folders: Some(Folders::Last),
        ..FolderView::default()
    };
    let had = r.explorer.update(cx, |e, cx| {
        let views = vec![
            (Location::parse(A), Some(cards.clone())),
            (Location::parse(B), Some(cards.clone())),
        ];
        e.put_folder_views(views, cx)
    });
    let shown = |cx: &mut TestAppContext| {
        (
            r.shown(cx),
            r.explorer.read_with(cx, |e, _| e.active_tab().map(|t| t.folders)),
        )
    };
    assert_eq!(shown(cx), (ViewMode::Cards, Some(Folders::Last)));
    r.explorer.update(cx, |e, cx| e.put_folder_views(had, cx));
    assert_eq!(shown(cx), (ViewMode::List, Some(Folders::First)));
    r.go(cx, B);
    assert_eq!(shown(cx), (ViewMode::List, Some(Folders::First)));
}

/// A list by type and by date, the newest first.
fn two_sorts() -> (Sort, Then) {
    let sort = |key, desc| Sort { key, desc };
    let then = Then::new([sort(SortKey::Modified, true)]);
    (sort(SortKey::Type, false), then)
}

fn sorts_of(r: &Rig, cx: &TestAppContext) -> (Sort, Then) {
    r.read(cx, |e| {
        let tab = e.active_tab().expect("a tab");
        (tab.sort, tab.then)
    })
}

#[gpui_kit::test]
fn all_folders_share_the_further_sorts_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    per_folder(cx, false);
    r.go(cx, A);
    let (sort, then) = two_sorts();
    r.run(cx, |e, cx| e.set_sorts(sort, then, cx));
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| crate::state::settings(cx).then), then, "it is a setting");
    r.go(cx, B);
    assert_eq!(sorts_of(&r, cx), (sort, then));
    per_folder(cx, true);
}

#[gpui_kit::test]
fn the_results_of_a_search_keep_their_further_sorts(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (r, _) = rig_of(cx, FirstLayout::Details, &[(PHOTOS, "jpg")]);
    set_habits(Habits {
        all_columns: true,
        ..habits()
    });
    r.go(cx, PHOTOS);
    r.find(cx, "one");
    let (sort, then) = two_sorts();
    r.run(cx, |e, cx| e.set_sorts(sort, then, cx));
    assert_eq!(sorts_of(&r, cx), (sort, then));
    r.go(cx, A);
    assert_ne!(sorts_of(&r, cx), (sort, then));
    assert!(r.task(cx, Explorer::go_back));
    assert!(r.run_of(cx).is_some(), "the results are back");
    assert_eq!(sorts_of(&r, cx), (sort, then));
}

#[gpui_kit::test]
fn a_size_for_tiles_leaves_photos_as_they_are(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    for (from, to) in [
        (ViewMode::Photos, ViewMode::Photos),
        (ViewMode::Grid, ViewMode::Grid),
        (ViewMode::List, ViewMode::Grid),
    ] {
        r.run(cx, |e, cx| {
            e.set_view(from, None, cx);
            e.set_tile_size(TileSize::Small, None, cx);
            e.show_tiles(TileSize::Large, cx);
        });
        let now = r.read(cx, |e| e.active_tab().expect("a tab").view);
        assert_eq!(now, to, "from {from:?}");
        assert_eq!(cx.update(|cx| r.explorer.read(cx).tile_size(None, cx)), TileSize::Large);
    }
}
