//! What the pointer does in the list and among the tiles, in each of them: both follow the same habits.

use super::SELECTS_AFTER;
use crate::components::file_grid::FileGrid;
use crate::components::file_grid::thumbnail::tests::Fake;
use crate::components::file_grid::thumbnail::{self, ThumbSource};
use crate::components::file_list::FileList;
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::explorer::{self, Choosing, Explorer, ExplorerEvent, NavOptions, Notice, ViewMode};
use crate::kit::prelude::*;
use crate::testing;
use glint_model::entries::attr;
use glint_model::file_dialog::FileKind;
use glint_model::habits::{Habits, set_habits};
use glint_model::location::Location;
use gpui_kit::test::{TestEventExt as _, TestWindowExt};
use gpui_kit::{InputEvent as _, Modifiers, TestAppContext, VisualTestContext};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

pub(in crate::components) const VIEWS: [ViewMode; 2] = [ViewMode::List, ViewMode::Grid];

pub(in crate::components) struct Ui {
    pub(in crate::components) visual: VisualTestContext,
    pub(in crate::components) explorer: Entity<Explorer>,
    /// The files that were opened, by name: no app opens any of them, and each says so once.
    opened: Rc<RefCell<Vec<String>>>,
    pub(in crate::components) grid: bool,
}

/// `C:\x\in` with the folder `deep` first, then two files and an archive; `deep` begins with a folder too.
fn disk() -> FakeDisk {
    let disk = FakeDisk::new();
    let at = "C:\\x\\in";
    disk.folder("C:\\x", vec![folder("C:\\x", "in"), folder("C:\\x", "other")]);
    disk.folder(
        at,
        vec![
            folder(at, "deep"),
            file(at, "one.txt", 1, 0),
            file(at, "two.txt", 1, 0),
            file(at, "zip.zip", 1, 0),
        ],
    );
    disk.folder("C:\\x\\in\\deep", vec![folder("C:\\x\\in\\deep", "deeper")]);
    disk.folder("C:\\x\\in\\deep\\deeper", vec![]);
    let mut deleted = file("C:\\$Recycle.Bin", "old.txt", 5, 1_000);
    deleted.attrs |= attr::RECYCLED;
    disk.folder("shell:RecycleBinFolder", vec![deleted]);
    disk
}

/// A window with the view `mode` on `path`, clicks and resting as `habits` say.
pub(in crate::components) fn open(cx: &mut TestAppContext, mode: ViewMode, path: &str, habits: Habits) -> Ui {
    let disk = disk();
    cx.update(testing::init);
    set_habits(habits);
    cx.update(|cx| explorer::init_with(cx, disk.source()));
    cx.update(|cx| {
        let pictures: Rc<dyn ThumbSource> = Rc::new(Rc::new(Fake::default()));
        thumbnail::init_with(cx, pictures);
    });
    let explorer = cx.update(|cx| explorer::explorer(cx));
    let task = explorer.update(cx, |e, cx| {
        e.navigate_task(Location::parse(path), NavOptions::default(), cx)
    });
    cx.foreground_executor().block_test(task);
    explorer.update(cx, |e, cx| e.set_view(mode, None, cx));
    let grid = mode == ViewMode::Grid;
    let visual = if grid {
        testing::open_window(cx, |window, cx| cx.new(|cx| FileGrid::new(0, window, cx))).0
    } else {
        testing::open_window(cx, |window, cx| cx.new(|cx| FileList::new(0, window, cx))).0
    };
    let opened = Rc::new(RefCell::new(Vec::new()));
    let sink = opened.clone();
    cx.update(|cx| {
        cx.subscribe(&explorer, move |_, event: &ExplorerEvent, _| {
            if let ExplorerEvent::Notice(Notice::CouldNotOpenFile { path, .. }) = event {
                sink.borrow_mut().push(testing::name_of(Path::new(path)));
            }
        })
        .detach();
    });
    let mut ui = Ui {
        visual,
        explorer,
        opened,
        grid,
    };
    ui.visual.update(|window, _| window.activate_window());
    ui.frame();
    ui
}

impl Ui {
    pub(in crate::components) fn frame(&mut self) {
        self.visual.run_until_parked();
        self.visual.update(TestWindowExt::render_frame);
    }

    /// The middle of item `i`.
    pub(in crate::components) fn item(&mut self, i: usize) -> Point<Pixels> {
        let id = if self.grid { "file-grid-tile" } else { "file-row" };
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.find((id, i)).bounds().center()
        })
    }

    /// A place below the items.
    pub(in crate::components) fn blank(&mut self) -> Point<Pixels> {
        let id = if self.grid { "file-grid-body" } else { "file-list-area" };
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            let body = window.find(id).bounds();
            point(body.center().x, body.bottom() - px(12.))
        })
    }

    /// The button goes down at `at`, for the `count`th time there.
    pub(in crate::components) fn down(&mut self, at: Point<Pixels>, count: usize) {
        self.visual.update(|window, cx| {
            window.pointer_move(at, None, cx);
            let press = MouseDownEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: window.modifiers(),
                click_count: count,
                first_mouse: false,
            };
            window.dispatch_event(press.to_platform_input(), cx);
        });
        self.frame();
    }

    pub(in crate::components) fn up(&mut self, at: Point<Pixels>) {
        self.visual
            .update(|window, cx| window.pointer_up(at, MouseButton::Left, cx));
        self.frame();
    }

    pub(in crate::components) fn drag_to(&mut self, at: Point<Pixels>) {
        self.visual
            .update(|window, cx| window.pointer_move(at, Some(MouseButton::Left), cx));
        self.frame();
    }

    pub(in crate::components) fn click(&mut self, at: Point<Pixels>, count: usize) {
        self.down(at, count);
        self.up(at);
    }

    pub(in crate::components) fn hold(&mut self, modifiers: Modifiers) {
        self.visual.update(|window, cx| window.change_modifiers(modifiers, cx));
    }

    pub(in crate::components) fn rest_on(&mut self, i: usize) {
        let at = self.item(i);
        self.visual.update(|window, cx| window.pointer_move(at, None, cx));
        self.frame();
    }

    pub(in crate::components) fn wait(&mut self, time: Duration) {
        self.visual.executor().advance_clock(time);
        self.frame();
    }

    pub(in crate::components) fn path(&self) -> String {
        self.explorer.read_with(&self.visual, |e, _| {
            e.current_location().to_path_buf().display().to_string()
        })
    }

    pub(in crate::components) fn selected(&self) -> Vec<String> {
        self.explorer.read_with(&self.visual, |e, _| {
            let mut names: Vec<String> = e
                .active_tab()
                .map(|tab| tab.selection.iter().map(testing::name_of).collect())
                .unwrap_or_default();
            names.sort();
            names
        })
    }

    pub(in crate::components) fn opened(&self) -> Vec<String> {
        self.opened.borrow().clone()
    }
    /// Begins to rename `path`.
    pub(in crate::components) fn rename(&mut self, path: &str) {
        let explorer = self.explorer.clone();
        self.visual.update(|_, cx| {
            explorer.update(cx, |e, cx| {
                e.select_only(Some(Path::new(path)), cx);
                e.begin_rename(Some(Path::new(path)), cx);
            });
        });
        self.frame();
    }
}

pub(in crate::components) const ONE_CLICK: Habits = Habits {
    click_opens_files: true,
    click_opens_folders: true,
    ..GLINT
};

const GOES_UP: Habits = Habits {
    blank_goes_up: true,
    ..GLINT
};

const RESTS: Habits = Habits {
    hover_selects: true,
    ..GLINT
};

const GLINT: Habits = Habits::GLINT;

#[gpui_kit::test]
fn one_click_opens_once_let_go(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for view in VIEWS {
        let mut ui = open(cx, view, "C:\\x\\in", ONE_CLICK);
        let file = ui.item(1);
        ui.down(file, 1);
        assert_eq!(ui.opened(), Vec::<String>::new(), "{view:?}: only pressed");
        ui.up(file);
        assert_eq!(ui.opened(), ["one.txt"], "{view:?}");
        // The second press of a double click by habit opens it no second time.
        ui.click(file, 2);
        assert_eq!(ui.opened(), ["one.txt"], "{view:?}");
        let folder = ui.item(0);
        ui.click(folder, 1);
        assert_eq!(ui.path(), "C:\\x\\in\\deep", "{view:?}");

        // Only what the habit says: folders with one click, files with two.
        let folders = Habits {
            click_opens_files: false,
            ..ONE_CLICK
        };
        let mut ui = open(cx, view, "C:\\x\\in", folders);
        let file = ui.item(1);
        ui.click(file, 1);
        assert_eq!(ui.opened(), Vec::<String>::new(), "{view:?}");
        ui.click(file, 2);
        assert_eq!(ui.opened(), ["one.txt"], "{view:?}");
        let archive = ui.item(3);
        ui.click(archive, 1);
        assert_eq!(ui.path(), "C:\\x\\in", "{view:?}: an archive is a file");
    }
}

#[gpui_kit::test]
fn a_drag_that_began_on_a_file_doesnt_open_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for view in VIEWS {
        let mut ui = open(cx, view, "C:\\x\\in", ONE_CLICK);
        let file = ui.item(1);
        let away = point(file.x + px(20.), file.y);
        ui.down(file, 1);
        ui.drag_to(away);
        ui.drag_to(file);
        ui.up(file);
        assert_eq!(ui.opened(), Vec::<String>::new(), "{view:?}");
    }
}

#[gpui_kit::test]
fn ctrl_and_shift_still_select(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for view in VIEWS {
        let mut ui = open(cx, view, "C:\\x\\in", ONE_CLICK);
        let (one, two) = (ui.item(1), ui.item(2));
        ui.hold(Modifiers::control());
        ui.click(one, 1);
        ui.click(two, 1);
        assert_eq!(ui.selected(), ["one.txt", "two.txt"], "{view:?}");
        ui.hold(Modifiers::shift());
        let last = ui.item(3);
        ui.click(last, 1);
        assert_eq!(ui.selected(), ["two.txt", "zip.zip"], "{view:?}");
        ui.hold(Modifiers::default());
        assert_eq!(ui.opened(), Vec::<String>::new(), "{view:?}");
        // Without them, the one that is clicked of several opens alone.
        ui.click(two, 1);
        assert_eq!(ui.opened(), ["two.txt"], "{view:?}");
        assert_eq!(ui.selected(), ["two.txt"], "{view:?}");
    }
}

#[gpui_kit::test]
fn a_double_click_with_one_click_on_opens_once_and_nothing_in_the_new_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let habits = Habits {
        blank_goes_up: true,
        ..ONE_CLICK
    };
    for view in VIEWS {
        let mut ui = open(cx, view, "C:\\x\\in", habits);
        let first = ui.item(0);
        ui.click(first, 1);
        assert_eq!(ui.path(), "C:\\x\\in\\deep", "{view:?}");
        ui.click(first, 2);
        assert_eq!(ui.path(), "C:\\x\\in\\deep", "{view:?}: on its first folder");
        // A click of its own there counts again. The folder it opens is empty: the second press is on nothing.
        ui.click(first, 1);
        assert_eq!(ui.path(), "C:\\x\\in\\deep\\deeper", "{view:?}");
        ui.click(first, 2);
        assert_eq!(ui.path(), "C:\\x\\in\\deep\\deeper", "{view:?}: on the empty part");
    }
}

#[gpui_kit::test]
fn the_third_press_of_a_triple_click_opens_nothing_in_the_folder_the_second_opened(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for view in VIEWS {
        let mut ui = open(cx, view, "C:\\x\\in", GOES_UP);
        let first = ui.item(0);
        ui.click(first, 1);
        ui.click(first, 2);
        assert_eq!(ui.path(), "C:\\x\\in\\deep", "{view:?}");
        ui.click(first, 3);
        assert_eq!(ui.path(), "C:\\x\\in\\deep", "{view:?}");
    }
}

#[gpui_kit::test]
fn a_third_click_does_nothing_in_the_folder_it_opened(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    // Folders open with one click and files with two, and two on empty space go up.
    let habits = Habits {
        click_opens_folders: true,
        blank_goes_up: true,
        ..GLINT
    };
    for view in VIEWS {
        let mut ui = open(cx, view, "C:\\x\\in", habits);
        let first = ui.item(0);
        ui.click(first, 1);
        assert_eq!(ui.path(), "C:\\x\\in\\deep", "{view:?}");
        for count in 2..5 {
            ui.click(first, count);
            assert_eq!(ui.path(), "C:\\x\\in\\deep", "{view:?}: click {count}");
            assert_eq!(ui.selected(), [] as [String; 0], "{view:?}: click {count}");
        }
        // A new sequence counts. The folder it opens is empty, and its empty part would go up.
        ui.click(first, 1);
        assert_eq!(ui.path(), "C:\\x\\in\\deep\\deeper", "{view:?}");
        for count in 2..5 {
            ui.click(first, count);
            assert_eq!(ui.path(), "C:\\x\\in\\deep\\deeper", "{view:?}: click {count}");
        }
        ui.click(first, 1);
        ui.click(first, 2);
        assert_eq!(ui.path(), "C:\\x\\in\\deep", "{view:?}: two of its own go up");
    }
}

#[gpui_kit::test]
fn what_is_only_looked_at_or_handed_over_takes_a_double_click(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for view in VIEWS {
        let mut ui = open(cx, view, "shell:RecycleBinFolder", ONE_CLICK);
        let deleted = ui.item(0);
        ui.click(deleted, 1);
        let looks = |ui: &Ui| ui.explorer.read_with(&ui.visual, |e, _| e.quick_look());
        assert!(!looks(&ui), "{view:?}");
        ui.click(deleted, 2);
        assert!(looks(&ui), "{view:?}");

        let mut ui = open(cx, view, "C:\\x\\in", ONE_CLICK);
        let explorer = ui.explorer.clone();
        ui.visual.update(|_, cx| {
            explorer.update(cx, |e, cx| e.set_choosing(Choosing::Files(FileKind::default()), cx));
        });
        let first = ui.item(0);
        ui.click(first, 1);
        assert_eq!(ui.path(), "C:\\x\\in", "{view:?}");
        ui.click(first, 2);
        assert_eq!(ui.path(), "C:\\x\\in\\deep", "{view:?}");
    }
}

#[gpui_kit::test]
fn a_double_click_on_empty_space_goes_up(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for view in VIEWS {
        let mut ui = open(cx, view, "C:\\x\\in\\deep", GOES_UP);
        let blank = ui.blank();
        ui.click(blank, 1);
        assert_eq!(ui.path(), "C:\\x\\in\\deep", "{view:?}");
        ui.click(blank, 2);
        assert_eq!(ui.path(), "C:\\x\\in", "{view:?}");
        // The third is the first in the folder above.
        ui.click(blank, 3);
        assert_eq!(ui.path(), "C:\\x\\in", "{view:?}");
        for held in [Modifiers::control(), Modifiers::shift()] {
            ui.hold(held);
            ui.click(blank, 1);
            ui.click(blank, 2);
            assert_eq!(ui.path(), "C:\\x\\in", "{view:?} with {held:?}");
        }

        // An empty folder is empty space.
        let mut ui = open(cx, view, "C:\\x\\in\\deep\\deeper", GOES_UP);
        let blank = ui.blank();
        ui.click(blank, 1);
        ui.click(blank, 2);
        assert_eq!(ui.path(), "C:\\x\\in\\deep", "{view:?}");

        let mut ui = open(cx, view, "C:\\x\\in", GLINT);
        let blank = ui.blank();
        ui.click(blank, 1);
        ui.click(blank, 2);
        assert_eq!(ui.path(), "C:\\x\\in", "{view:?}: not the habit");
    }
}

#[gpui_kit::test]
fn one_press_on_a_row_and_one_beside_it_dont_go_up(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for view in VIEWS {
        let mut ui = open(cx, view, "C:\\x\\in", GOES_UP);
        let (item, other, blank) = (ui.item(1), ui.item(2), ui.blank());
        ui.click(item, 1);
        ui.click(blank, 2);
        assert_eq!(ui.path(), "C:\\x\\in", "{view:?}");
        ui.click(blank, 1);
        ui.click(item, 2);
        ui.click(other, 2);
        assert_eq!(ui.opened(), Vec::<String>::new(), "{view:?}");
    }
}

#[gpui_kit::test]
fn a_marquee_between_two_clicks_doesnt_go_up(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for view in VIEWS {
        let mut ui = open(cx, view, "C:\\x\\in", GOES_UP);
        let (blank, item) = (ui.blank(), ui.item(1));
        ui.down(blank, 1);
        ui.drag_to(item);
        ui.drag_to(blank);
        ui.up(blank);
        ui.click(blank, 2);
        assert_eq!(ui.path(), "C:\\x\\in", "{view:?}");
    }
}

#[gpui_kit::test]
fn resting_selects_after_a_second_and_leaves_several_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for view in VIEWS {
        let mut ui = open(cx, view, "C:\\x\\in", RESTS);
        ui.rest_on(1);
        ui.wait(SELECTS_AFTER / 2);
        assert_eq!(ui.selected(), Vec::<String>::new(), "{view:?}");
        ui.wait(SELECTS_AFTER);
        assert_eq!(ui.selected(), ["one.txt"], "{view:?}");
        // Another takes its place; passing over one selects nothing.
        ui.rest_on(3);
        ui.rest_on(2);
        ui.wait(SELECTS_AFTER);
        assert_eq!(ui.selected(), ["two.txt"], "{view:?}");
        // On to the next one: that hears of the pointer before the one it left does.
        ui.rest_on(0);
        ui.rest_on(1);
        ui.wait(SELECTS_AFTER);
        assert_eq!(ui.selected(), ["one.txt"], "{view:?}: further on");
        ui.rest_on(2);
        ui.wait(SELECTS_AFTER);
        assert_eq!(ui.selected(), ["two.txt"], "{view:?}: and further");
        ui.hold(Modifiers::control());
        ui.rest_on(0);
        ui.wait(SELECTS_AFTER);
        assert_eq!(ui.selected(), ["deep", "two.txt"], "{view:?}");
        // What Ctrl added stays when the pointer rests on it again.
        ui.rest_on(1);
        ui.rest_on(0);
        ui.wait(SELECTS_AFTER);
        assert_eq!(ui.selected(), ["deep", "two.txt"], "{view:?}");
        ui.hold(Modifiers::default());
        ui.rest_on(3);
        ui.wait(SELECTS_AFTER);
        assert_eq!(ui.selected(), ["deep", "two.txt"], "{view:?}: several stay");
        ui.hold(Modifiers::shift());
        ui.rest_on(1);
        ui.wait(SELECTS_AFTER);
        assert_eq!(ui.selected(), ["deep", "one.txt"], "{view:?}: from the anchor");
        ui.hold(Modifiers::default());

        let mut ui = open(cx, view, "C:\\x\\in", GLINT);
        ui.rest_on(1);
        ui.wait(SELECTS_AFTER);
        assert_eq!(ui.selected(), Vec::<String>::new(), "{view:?}: not the habit");
    }
}

#[gpui_kit::test]
fn resting_selects_nothing_while_a_name_is_typed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for view in VIEWS {
        let mut ui = open(cx, view, "C:\\x\\in", RESTS);
        ui.rename("C:\\x\\in\\one.txt");
        ui.rest_on(2);
        ui.wait(SELECTS_AFTER);
        assert_eq!(ui.selected(), ["one.txt"], "{view:?}");
        // Nor while a rectangle is drawn or a button is held.
        let mut ui = open(cx, view, "C:\\x\\in", RESTS);
        ui.rest_on(1);
        let blank = ui.blank();
        ui.down(blank, 1);
        ui.wait(SELECTS_AFTER);
        ui.up(blank);
        assert_eq!(ui.selected(), Vec::<String>::new(), "{view:?}");
    }
}

/// The pointer always rests on an item before it is clicked, so there no click on a name is a second one.
#[gpui_kit::test]
fn where_resting_selects_a_click_on_the_name_renames_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let habits = Habits {
        slow_click_renames: true,
        ..RESTS
    };
    let mut ui = open(cx, ViewMode::List, "C:\\x\\in", habits);
    let blank = ui.blank();
    ui.click(blank, 1);
    ui.wait(SELECTS_AFTER);
    ui.rest_on(1);
    ui.wait(SELECTS_AFTER);
    assert_eq!(ui.selected(), ["one.txt"]);
    let name = ui.visual.update(|window, _| {
        let row = window.find(("file-row", 1_usize)).bounds();
        point(row.left() + px(50.), row.center().y)
    });
    ui.click(name, 1);
    ui.wait(Duration::from_secs(1));
    let renaming = ui
        .explorer
        .read_with(&ui.visual, |e, _| e.active_tab().and_then(|tab| tab.renaming.clone()));
    assert_eq!(renaming, None);
}
