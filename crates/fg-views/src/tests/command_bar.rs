//! The command bar: its buttons follow the selection and the folder, and send Glint's actions to the window.

use crate::choices;
use crate::command_bar::FilesCommandBar;
use crate::commands::Command;
use crate::layout_menu::{LayoutChoice, row_size, set_row_size};
use crate::sort_menu::Pick;
use crate::testing::{frame, greyed, on_explorer, open};
use fg_import::{Stands, ToolItem};
use glint_explorer::explorer::fake::{FakeDisk, file, folder};
use glint_explorer::explorer::{self, NavOptions};
use glint_explorer::state;
use glint_kit::actions;
use glint_kit::kit::prelude::*;
use glint_model::columns::ColumnId;
use glint_model::english;
use glint_model::entries::{Folders, Sort, SortKey};
use glint_model::groups::{DateUnit, GroupBy, Grouping};
use glint_model::location::Location;
use glint_model::store::ViewMode;
use glint_views::components::arrange::Arranged;
use glint_views::components::file_list::row_height;
use glint_views::components::menus::Node;
use glint_views::testing as glint;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::cell::Cell;

/// The bar in a window that hears what it sends, as the shell's root does.
struct Heard {
    bar: Entity<FilesCommandBar>,
    focus: FocusHandle,
    sent: Vec<&'static str>,
}

impl Heard {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            bar: cx.new(|cx| FilesCommandBar::new(window, cx)),
            focus,
            sent: Vec::new(),
        }
    }
}

impl Render for Heard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &actions::Copy, _, _| this.sent.push("copy")))
            .on_action(cx.listener(|this, _: &actions::NewFolder, _, _| this.sent.push("new folder")))
            .child(self.bar.clone())
    }
}

fn window(cx: &mut TestAppContext) -> (VisualTestContext, Entity<Heard>) {
    window_on(cx, "C:\\x", false)
}

fn window_on(cx: &mut TestAppContext, path: &str, rtl: bool) -> (VisualTestContext, Entity<Heard>) {
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\x",
        vec![file("C:\\x", "a.txt", 1, 0), file("C:\\x", "b.txt", 1, 0)],
    );
    disk.folder("C:\\y", vec![folder("C:\\y", "z")]);
    crate::commands::offer(COMMANDS);
    cx.update(|cx| crate::commands::set_rule(cx, can));
    open(cx, &disk, path, rtl, Heard::new)
}

macro_rules! command {
    ($code:literal, $what:literal, $action:ident) => {
        Command {
            code: $code,
            what: english!($what),
            sign: IconName::File,
            action: || Box::new(actions::$action),
        }
    };
}

/// A few of those the app has.
static COMMANDS: &[Command] = &[
    command!("CreateFolder", "New folder", NewFolder),
    command!("CutItem", "Cut", Cut),
    command!("CopyItem", "Copy", Copy),
    command!("PasteItem", "Paste", Paste),
    command!("Rename", "Rename", Rename),
    command!("DeleteItem", "Delete", Delete),
    command!("RotateLeft", "Rotate left", FreezeOrder),
    command!("FlatView", "Flat view", FlatView),
];

thread_local! {
    /// How often it was asked.
    static ASKED: Cell<usize> = const { Cell::new(0) };
}

/// "b.txt" is a picture here.
fn can(commands: &[&Command], cx: &App) -> Vec<bool> {
    ASKED.set(ASKED.get() + 1);
    let tab = explorer::explorer(cx).read(cx).active_tab();
    let chosen = tab.map(|tab| tab.rows.chosen(&tab.selection)).unwrap_or_default();
    let can = |command: &&Command| match command.code {
        "CreateFolder" | "PasteItem" | "FlatView" => true,
        "RotateLeft" => chosen.iter().any(|entry| entry.name == "b.txt"),
        _ => !chosen.is_empty(),
    };
    commands.iter().map(can).collect()
}

/// The buttons of the bar's first part, in their order.
fn tools(visual: &mut VisualTestContext) -> Vec<&'static str> {
    let mut all: Vec<(Pixels, &str)> = Vec::new();
    for id in [
        "fg-tool-NewItem",
        "fg-tool-CutItem",
        "fg-tool-CopyItem",
        "fg-tool-PasteItem",
        "fg-tool-Rename",
        "fg-tool-DeleteItem",
        "fg-tool-RotateLeft",
        "fg-tool-FlatView",
        "fg-tool-CreateFolder",
    ] {
        if glint::has_id(visual, id) {
            all.push((glint::bounds_of(visual, id).left(), id.trim_start_matches("fg-tool-")));
        }
    }
    all.sort_by_key(|(left, _)| *left);
    all.into_iter().map(|(_, id)| id).collect()
}

fn choose_toolbar(visual: &mut VisualTestContext, toolbar: &[(&str, &[&str])]) {
    let item = |name: &&str| {
        ToolItem::new(match *name {
            "|" => Stands::Line,
            "New" => Stands::Group("NewItem".into()),
            code => Stands::Command(code.into()),
        })
    };
    let toolbar = toolbar
        .iter()
        .map(|(occasion, names)| ((*occasion).to_owned(), names.iter().map(item).collect()))
        .collect();
    visual.update(|_, cx| choices::change(cx, |choices| choices.toolbar_items = Some(toolbar)));
    frame(visual);
}

fn click(visual: &mut VisualTestContext, id: &'static str) {
    glint::click(visual, id);
    frame(visual);
}

/// Opens the menu of the button `id` and chooses the row named `row`.
fn choose(visual: &mut VisualTestContext, id: &'static str, row: &str) {
    click(visual, id);
    glint::click_label(visual, row);
    frame(visual);
}

fn tab<T>(visual: &mut VisualTestContext, what: impl FnOnce(&explorer::Tab) -> T) -> T {
    visual.update(|_, cx| what(explorer::explorer(cx).read(cx).active_tab().expect("a tab")))
}

fn selected(visual: &mut VisualTestContext) -> Vec<String> {
    tab(visual, |tab| {
        let chosen = tab.rows.chosen(&tab.selection);
        chosen.into_iter().map(|entry| entry.name.clone()).collect()
    })
}

#[gpui_kit::test]
fn copy_is_greyed_out_without_a_selection_and_sends_glints_action_with_one(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, heard) = window(cx);
    for id in [
        "fg-tool-CutItem",
        "fg-tool-CopyItem",
        "fg-tool-Rename",
        "fg-tool-DeleteItem",
    ] {
        assert!(greyed(&mut visual, id), "{id} without a selection");
    }
    assert!(!greyed(&mut visual, "fg-tool-NewItem"));
    on_explorer(&mut visual, |e, cx| {
        let rows = e.active_tab().map(|tab| tab.rows.clone()).unwrap_or_default();
        e.select_all(&rows, cx);
    });
    for id in [
        "fg-tool-CutItem",
        "fg-tool-CopyItem",
        "fg-tool-Rename",
        "fg-tool-DeleteItem",
    ] {
        assert!(!greyed(&mut visual, id), "{id} with a selection");
    }
    visual.update(|window, cx| window.click("fg-tool-CopyItem", cx));
    choose(&mut visual, "fg-tool-NewItem", "New folder");
    assert_eq!(
        heard.read_with(&visual, |heard, _| heard.sent.clone()),
        ["copy", "new folder"]
    );
}

#[gpui_kit::test]
fn the_bar_has_what_was_chosen_in_that_order(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = window(cx);
    let all = ["|", "DeleteItem", "|", "|", "Tomorrow", "CutItem", "New", "|"];
    choose_toolbar(&mut visual, &[("AlwaysVisible", &all)]);
    assert_eq!(tools(&mut visual), ["DeleteItem", "CutItem", "NewItem"]);
    choose_toolbar(&mut visual, &[]);
    assert_eq!(tools(&mut visual), [""; 0], "an empty bar stays, with its end");
    assert!(glint::has_id(&mut visual, "fg-layout") && !glint::has_id(&mut visual, "fg-more"));
    visual.update(|_, cx| choices::change(cx, |choices| choices.toolbar_items = None));
    frame(&mut visual);
    let first = ["NewItem", "CutItem", "CopyItem", "PasteItem", "Rename", "DeleteItem"];
    assert_eq!(tools(&mut visual), first);
}

#[gpui_kit::test]
fn what_suits_the_selection_comes_after_the_rest(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = window(cx);
    choose_toolbar(
        &mut visual,
        &[
            ("AlwaysVisible", &["CopyItem"]),
            ("ImageFiles", &["RotateLeft", "Rename"]),
            ("OtherContexts", &["FlatView"]),
        ],
    );
    assert_eq!(tools(&mut visual), ["CopyItem", "FlatView"], "nothing special");
    for (name, wanted) in [
        ("a.txt", ["CopyItem", "FlatView"].as_slice()),
        ("b.txt", &["CopyItem", "RotateLeft", "Rename"]),
    ] {
        let path = format!("C:\\x\\{name}");
        on_explorer(&mut visual, |e, cx| e.select_only(Some(path.as_ref()), cx));
        assert_eq!(tools(&mut visual), wanted, "{name}");
    }
}

#[gpui_kit::test]
fn what_is_selected_is_looked_at_only_when_something_changed(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = window(cx);
    choose_toolbar(&mut visual, &[("AlwaysVisible", &["CopyItem"])]);
    let before = ASKED.get();
    for _ in 0..5 {
        frame(&mut visual);
    }
    assert_eq!(ASKED.get(), before, "drawn again, and nothing asked");
    assert!(greyed(&mut visual, "fg-tool-CopyItem"));
    on_explorer(&mut visual, |e, cx| e.select_only(Some("C:\\x\\a.txt".as_ref()), cx));
    assert!(!greyed(&mut visual, "fg-tool-CopyItem"));
}

#[gpui_kit::test]
fn one_command_can_be_there_twice(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = window(cx);
    choose_toolbar(&mut visual, &[("AlwaysVisible", &["CopyItem", "CutItem", "CopyItem"])]);
    let [first, second] = ["fg-tool-CopyItem", "fg-tool-CopyItem-1"].map(|id| glint::bounds_of(&mut visual, id));
    assert!(first.right() <= second.left());
}

#[gpui_kit::test]
fn a_full_bar_keeps_the_rest_in_its_menu(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    for rtl in [false, true] {
        let (mut visual, _) = window_on(cx, "C:\\x", rtl);
        let many = ["CutItem", "CopyItem"].repeat(30);
        choose_toolbar(&mut visual, &[("AlwaysVisible", &many)]);
        visual.simulate_resize(size(px(900.), px(600.)));
        frame(&mut visual);
        for id in ["fg-more", "fg-layout"] {
            let button = glint::bounds_of(&mut visual, id);
            assert!(
                button.left() >= px(0.) && button.right() <= px(900.),
                "{id}: {button:?}"
            );
        }
        glint::set_rtl(false);
    }
}

#[gpui_kit::test]
fn the_dialog_changes_the_bar_once_it_is_saved(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = window(cx);
    choose_toolbar(&mut visual, &[("AlwaysVisible", &["CutItem", "CopyItem"])]);
    let open = |visual: &mut VisualTestContext| {
        let view = visual.update(crate::toolbar::open_with);
        frame(visual);
        visual.simulate_input("flat");
        frame(visual);
        view
    };
    let _view = open(&mut visual);
    for label in ["Add Flat view", "Move Flat view up", "Move Cut down", "Remove Copy"] {
        glint::click_label(&mut visual, label);
        frame(&mut visual);
    }
    assert!(
        greyed(&mut visual, ("fg-toolbar-icon", 0usize)),
        "a picture or a name has to be there"
    );
    click(&mut visual, "fg-toolbar-cancel");
    assert_eq!(tools(&mut visual), ["CutItem", "CopyItem"], "nothing was kept");

    let _view = open(&mut visual);
    for label in [
        "Add Flat view",
        "Move Flat view up",
        "Remove Copy",
        "Show the name of Cut",
    ] {
        glint::click_label(&mut visual, label);
        frame(&mut visual);
    }
    click(&mut visual, "fg-toolbar-save");
    assert_eq!(tools(&mut visual), ["CutItem", "FlatView"]);
    let label = |cx: &App| {
        choices::choices(cx)
            .toolbar_items
            .as_ref()
            .map(|all| all["AlwaysVisible"][0].label)
    };
    assert_eq!(visual.update(|_, cx| label(cx)), Some(true));

    let _view = open(&mut visual);
    click(&mut visual, "fg-toolbar-first");
    click(&mut visual, "fg-toolbar-save");
    let kept = visual.update(|_, cx| choices::choices(cx).toolbar_items.clone());
    assert_eq!(
        kept, None,
        "Files' own aren't kept, so that a later version can have others"
    );
}

#[gpui_kit::test]
fn a_key_is_added_by_pressing_it(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, heard) = window(cx);
    let chosen =
        |visual: &mut VisualTestContext, id: &str| visual.update(|_, cx| choices::choices(cx).keys.get(id).cloned());
    visual.update(|window, cx| {
        actions::init(cx);
        crate::keys::open("CopyItem".into(), "Copy", window, cx);
    });
    frame(&mut visual);
    glint::press(&mut visual, "ctrl-alt-q");
    assert_eq!(chosen(&mut visual, "CopyItem"), None, "nobody asked for a key yet");
    click(&mut visual, "fg-keys-add");
    glint::press(&mut visual, "ctrl-alt-q");
    let copy = ["ctrl-c", "ctrl-alt-q"].map(String::from).to_vec();
    assert_eq!(chosen(&mut visual, "CopyItem"), Some(copy.clone()));
    for (key, why) in [
        (
            "x",
            "X types or moves something. Hold Ctrl or Alt as well, or take a function key.",
        ),
        ("alt-f4", "Alt+F4 belongs to Windows."),
        ("ctrl-3", "Ctrl+3 does “Go to a tab”, and that can't be changed."),
    ] {
        click(&mut visual, "fg-keys-add");
        glint::press(&mut visual, key);
        assert!(glint::has(&mut visual, why), "{key}");
        assert_eq!(chosen(&mut visual, "CopyItem"), Some(copy.clone()), "{key}");
    }
    // One that does something else: only after a yes.
    click(&mut visual, "fg-keys-add");
    glint::press(&mut visual, "ctrl-x");
    assert!(glint::has_id(&mut visual, "fg-keys-asked"));
    click(&mut visual, "fg-keys-keep");
    assert_eq!(chosen(&mut visual, "CutItem"), None);
    click(&mut visual, "fg-keys-add");
    glint::press(&mut visual, "ctrl-x");
    click(&mut visual, "fg-keys-give");
    assert_eq!(chosen(&mut visual, "CutItem"), Some(Vec::new()));
    // Escape gives up the key, not the dialog.
    click(&mut visual, "fg-keys-add");
    glint::press(&mut visual, "escape");
    assert!(glint::has_id(&mut visual, "fg-keys"));
    click(&mut visual, "fg-keys-reset");
    assert_eq!(chosen(&mut visual, "CopyItem"), None);
    assert!(
        heard.read_with(&visual, |heard, _| heard.sent.is_empty()),
        "none of them did anything"
    );
    visual.update(|_, cx| choices::change(cx, |choices| choices.keys.clear()));
}

#[gpui_kit::test]
fn the_layout_button_shows_the_view_it_is_on(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = window(cx);
    for (choice, name) in [
        (LayoutChoice::Grid, "Layout: Grid"),
        (LayoutChoice::DiskMap, "Layout: Disk usage"),
        (LayoutChoice::Columns, "Layout: Columns"),
        (LayoutChoice::Tree, "Layout: Tree"),
        (LayoutChoice::List, "Layout: List"),
        (LayoutChoice::Details, "Layout: Details"),
    ] {
        visual.update(|_, cx| choice.choose(cx));
        frame(&mut visual);
        assert_eq!(visual.update(|_, cx| LayoutChoice::of(cx)), choice);
        assert!(glint::has(&mut visual, name), "{name}");
    }
}

#[gpui_kit::test]
fn the_flyout_offers_the_layout_that_suits_the_folder(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = window(cx);
    visual.update(|_, cx| LayoutChoice::Grid.choose(cx));
    frame(&mut visual);
    click(&mut visual, "fg-layout");
    click(&mut visual, "fg-layout-adaptive");
    assert_eq!(tab(&mut visual, |tab| tab.view), ViewMode::List, "texts in rows");
    assert_eq!(visual.update(|_, cx| LayoutChoice::of(cx)), LayoutChoice::Adaptive);
    assert!(glint::has(&mut visual, "Layout: Adaptive"));
    // The slider is that of the layout it came to.
    click(&mut visual, "fg-layout");
    assert!(glint::has_id(&mut visual, "fg-layout-size"));
    click(&mut visual, "fg-layout-details");
    assert_eq!(visual.update(|_, cx| LayoutChoice::of(cx)), LayoutChoice::Details);
    assert!(glint::has(&mut visual, "Layout: Details"));
    // With one layout for all there is nothing to go by.
    visual.update(|_, cx| state::update(cx, |settings| settings.folder.per_folder_views = false));
    frame(&mut visual);
    click(&mut visual, "fg-layout");
    assert!(greyed(&mut visual, "fg-layout-adaptive"));
}

#[gpui_kit::test]
fn choosing_a_layout_changes_only_this_tab_and_closes_the_flyout(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = window(cx);
    let first = tab(&mut visual, |tab| tab.id);
    on_explorer(&mut visual, |e, cx| {
        e.new_tab(None, cx);
        e.navigate(Location::parse("C:\\y"), NavOptions::default(), cx);
    });
    click(&mut visual, "fg-layout");
    assert!(glint::has_id(&mut visual, "fg-layout-menu"));
    click(&mut visual, "fg-layout-grid");
    assert!(!glint::has_id(&mut visual, "fg-layout-menu"));
    assert_eq!(tab(&mut visual, |tab| tab.view), ViewMode::Grid);
    let other = visual.update(|_, cx| explorer::explorer(cx).read(cx).tab(first).map(|tab| tab.view));
    assert_eq!(other, Some(ViewMode::List));
}

#[gpui_kit::test]
fn the_size_slider_sets_the_row_height(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = window(cx);
    let height = |visual: &mut VisualTestContext| {
        visual.update(|window, _| f32::from(row_height().to_pixels(window.rem_size())))
    };
    // As the app starts (`fg_shell::init`).
    visual.update(|_, cx| set_row_size(cx, 2));
    click(&mut visual, "fg-layout");
    let slider = glint::bounds_of(&mut visual, "fg-layout-size");
    let middle = slider.center().y;
    glint::press_at(&mut visual, point(slider.left() + px(2.), middle), 1);
    assert_eq!(height(&mut visual).round(), 28., "the first of Files' five");
    glint::press_at(&mut visual, point(slider.right() - px(2.), middle), 1);
    assert_eq!(height(&mut visual).round(), 48., "the last");
    assert!(glint::has_id(&mut visual, "fg-layout-menu"), "it stays for another try");
    visual.update(|_, cx| set_row_size(cx, 2));
    assert_eq!(height(&mut visual).round(), 36., "the usual one");
}

#[gpui_kit::test]
fn the_slider_sets_the_size_of_the_list_and_of_the_cards(cx: &mut TestAppContext) {
    use glint_model::grid::{cards_size, names_size};
    let _guard = glint::lock();
    let (mut visual, _) = window(cx);
    let rows = visual.update(|_, cx| row_size(cx));
    for (layout, size, steps) in [
        (LayoutChoice::List, names_size as fn() -> usize, 5),
        (LayoutChoice::Cards, cards_size, 4),
    ] {
        visual.update(|_, cx| layout.choose(cx));
        frame(&mut visual);
        click(&mut visual, "fg-layout");
        let slider = glint::bounds_of(&mut visual, "fg-layout-size");
        for (x, wanted) in [(slider.right() - px(2.), steps), (slider.left() + px(2.), 1)] {
            glint::press_at(&mut visual, point(x, slider.center().y), 1);
            assert_eq!(size(), wanted, "{layout:?}");
        }
        glint::press(&mut visual, "escape");
    }
    assert_eq!(visual.update(|_, cx| row_size(cx)), rows, "the rows keep theirs");
}

#[gpui_kit::test]
fn the_flyouts_words_start_where_reading_does(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    for rtl in [false, true] {
        let (mut visual, _) = window_on(cx, "C:\\x", rtl);
        click(&mut visual, "fg-layout");
        let menu = glint::bounds_of(&mut visual, "fg-layout-menu");
        let heads = ["fg-layout-title", "fg-layout-size-title"].map(|id| glint::bounds_of(&mut visual, id));
        glint::set_rtl(false);
        for head in heads {
            assert_eq!(head.center().x > menu.center().x, rtl, "{head:?} in {menu:?}");
        }
    }
}

#[gpui_kit::test]
fn the_flyout_says_what_of_names_shows(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = window(cx);
    click(&mut visual, "fg-layout");
    for id in ["fg-layout-dots", "fg-layout-extensions"] {
        click(&mut visual, id);
        assert!(glint::has_id(&mut visual, "fg-layout-menu"), "{id} leaves it open");
    }
    let habits = glint_model::habits::habits();
    assert!(!habits.dot_files && !habits.extensions);
}

#[gpui_kit::test]
fn the_slider_sets_the_size_of_the_grid_and_of_the_photos(cx: &mut TestAppContext) {
    use glint_model::grid::TileSize;
    let _guard = glint::lock();
    let (mut visual, _) = window(cx);
    for layout in [LayoutChoice::Grid, LayoutChoice::Photos] {
        visual.update(|_, cx| layout.choose(cx));
        frame(&mut visual);
        click(&mut visual, "fg-layout");
        let slider = glint::bounds_of(&mut visual, "fg-layout-size");
        let ends = [
            (slider.right() - px(2.), TileSize::Gigantic),
            (slider.left() + px(2.), TileSize::Small),
        ];
        for (x, wanted) in ends {
            glint::press_at(&mut visual, point(x, slider.center().y), 1);
            let size = visual.update(|_, cx| explorer::explorer(cx).read(cx).tile_size(None, cx));
            assert_eq!(size, wanted, "{layout:?}");
        }
        glint::press(&mut visual, "escape");
        assert_eq!(
            visual.update(|_, cx| LayoutChoice::shown(cx)),
            layout,
            "it stays the layout"
        );
    }
}

#[gpui_kit::test]
fn the_slider_moves_with_the_arrow_keys(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = window(cx);
    let step = |visual: &mut VisualTestContext| visual.update(|_, cx| row_size(cx));
    click(&mut visual, "fg-layout");
    let slider = glint::bounds_of(&mut visual, "fg-layout-size");
    glint::press_at(&mut visual, slider.center(), 1);
    assert_eq!(step(&mut visual), 3);
    for (key, wanted) in [
        ("right", 4),
        ("left", 3),
        ("down", 2),
        ("end", 5),
        ("up", 5),
        ("home", 1),
        ("left", 1),
    ] {
        glint::press(&mut visual, key);
        assert_eq!(step(&mut visual), wanted, "{key}");
    }
    glint::press(&mut visual, "escape");
    assert!(!glint::has_id(&mut visual, "fg-layout-menu"));
}

#[gpui_kit::test]
fn sorting_by_another_key_or_the_same_keeps_the_direction(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = window(cx);
    let sorted = |visual: &mut VisualTestContext| tab(visual, |tab| tab.sort);
    choose(&mut visual, "fg-sort", "Descending");
    for (row, key) in [
        ("Size", SortKey::Size),
        ("Size", SortKey::Size),
        ("Name", SortKey::Name),
    ] {
        choose(&mut visual, "fg-sort", row);
        assert_eq!(sorted(&mut visual), Sort { key, desc: true }, "{row}");
    }
}

/// Chooses the row that `path` leads to in the menu for sorting, through its menus.
fn arrange(visual: &mut VisualTestContext, path: &[&str]) {
    let rows = visual.update(|_, cx| {
        let e = explorer::explorer(cx).read(cx);
        let arranged = e.active_tab().and_then(|tab| Arranged::of(tab, cx));
        crate::sort_menu::sort_rows(&arranged.expect("a list"))
    });
    let (last, menus) = path.split_last().expect("a row");
    let inside = menus.iter().fold(rows, |rows, name| {
        let menu = rows.into_iter().find_map(|node| match node {
            Node::Menu { label, items, .. } if label == *name => Some(items),
            _ => None,
        });
        menu.unwrap_or_else(|| panic!("no menu {name}"))
    });
    let pick = inside.into_iter().find_map(|node| match node {
        Node::Item(entry) if entry.label == *last => entry.run.picked::<Pick>().copied(),
        _ => None,
    });
    let pick = pick.unwrap_or_else(|| panic!("no row {last}"));
    visual.update(|_, cx| pick.run(cx));
    frame(visual);
}

#[gpui_kit::test]
fn the_sort_menu_places_the_folders_and_turns_the_groups(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = window(cx);
    choose(&mut visual, "fg-sort", "Files first");
    assert_eq!(tab(&mut visual, |tab| tab.folders), Folders::Last);
    choose(&mut visual, "fg-sort", "Files and folders together");
    assert_eq!(tab(&mut visual, |tab| tab.folders), Folders::Mixed);
    arrange(&mut visual, &["Group by", "Date modified"]);
    arrange(&mut visual, &["Group by", "Day"]);
    arrange(&mut visual, &["Group by", "Ascending"]);
    let wanted = Grouping {
        by: GroupBy::Date,
        unit: DateUnit::Day,
        desc: Some(false),
    };
    assert_eq!(tab(&mut visual, |tab| tab.group), wanted);
    arrange(&mut visual, &["Group by", "More", "Path"]);
    assert_eq!(tab(&mut visual, |tab| tab.group.by), GroupBy::Column(ColumnId::Path));
    arrange(&mut visual, &["More", "Date created"]);
    assert_eq!(tab(&mut visual, |tab| tab.sort.key), SortKey::Created);
}

#[gpui_kit::test]
fn the_selection_menu_takes_all_the_others_or_none(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = window(cx);
    on_explorer(&mut visual, |e, cx| e.select_only(Some("C:\\x\\a.txt".as_ref()), cx));
    choose(&mut visual, "fg-selection", "Invert selection");
    assert_eq!(selected(&mut visual), ["b.txt"]);
    choose(&mut visual, "fg-selection", "Select all");
    assert_eq!(selected(&mut visual), ["a.txt", "b.txt"]);
    choose(&mut visual, "fg-selection", "Clear selection");
    assert_eq!(selected(&mut visual), [""; 0]);
}

#[gpui_kit::test]
fn on_the_home_page_layout_and_sort_are_off(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = window_on(cx, "", false);
    for id in ["fg-selection", "fg-sort", "fg-layout"] {
        assert!(greyed(&mut visual, id), "{id}");
    }
}

#[gpui_kit::test]
fn a_narrow_window_keeps_every_button_reachable(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, heard) = window(cx);
    let commands = [
        ("fg-tool-NewItem", "New"),
        ("fg-tool-CutItem", "Cut"),
        ("fg-tool-CopyItem", "Copy"),
        ("fg-tool-PasteItem", "Paste"),
        ("fg-tool-Rename", "Rename"),
        ("fg-tool-DeleteItem", "Delete"),
    ];
    let ends = ["fg-selection", "fg-sort", "fg-layout", "fg-info-pane"];
    let mut folded = Vec::new();
    for width in [1000., 500., 400., 260.] {
        visual.simulate_resize(size(px(width), px(600.)));
        frame(&mut visual);
        for id in ends {
            let button = glint::bounds_of(&mut visual, id);
            assert!(
                button.left() >= px(0.) && button.right() <= px(width),
                "{id} at {width}: {button:?}"
            );
        }
        let gone: Vec<&str> = commands
            .into_iter()
            .filter(|&(id, _)| !glint::has_id(&mut visual, id))
            .map(|(_, name)| name)
            .collect();
        assert_eq!(glint::has_id(&mut visual, "fg-more"), !gone.is_empty(), "at {width}");
        if !gone.is_empty() {
            click(&mut visual, "fg-more");
            for name in &gone {
                assert!(glint::has(&mut visual, name), "{name} is in the menu at {width}");
            }
            glint::press(&mut visual, "escape");
        }
        folded.push(gone.len());
    }
    assert_eq!((folded[0], folded[3]), (0, 6), "{folded:?}");
    on_explorer(&mut visual, |e, cx| e.select_only(Some("C:\\x\\a.txt".as_ref()), cx));
    choose(&mut visual, "fg-more", "Copy");
    assert_eq!(heard.read_with(&visual, |heard, _| heard.sent.clone()), ["copy"]);
}

#[gpui_kit::test]
fn the_bar_and_its_flyout_mirror_right_to_left(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = window_on(cx, "C:\\x", true);
    let [new, layout, info] =
        ["fg-tool-NewItem", "fg-layout", "fg-info-pane"].map(|id| glint::bounds_of(&mut visual, id));
    assert!(info.right() <= layout.left() && layout.right() <= new.left());
    click(&mut visual, "fg-layout");
    let details = glint::bounds_of(&mut visual, "fg-layout-details");
    let map = glint::bounds_of(&mut visual, "fg-layout-map");
    assert!(map.right() <= details.left(), "{map:?} {details:?}");
    let slider = glint::bounds_of(&mut visual, "fg-layout-size");
    glint::press_at(&mut visual, point(slider.right() - px(2.), slider.center().y), 1);
    assert_eq!(visual.update(|_, cx| row_size(cx)), 1, "it starts at the right");
}
