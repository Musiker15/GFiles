//! The list as a tree: the arrow, the keys, and what a row says of itself.

use super::*;

/// `C:\x` with `docs` (a file and a folder `sub` in it), `music` and a file, shown as a tree.
fn tree(cx: &mut TestAppContext) -> Ui {
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\x",
        vec![
            folder("C:\\x", "docs"),
            folder("C:\\x", "music"),
            file("C:\\x", "alpha.txt", 100, 0),
        ],
    );
    disk.folder(
        "C:\\x\\docs",
        vec![folder("C:\\x\\docs", "music"), file("C:\\x\\docs", "inner.txt", 1, 0)],
    );
    disk.folder("C:\\x\\docs\\music", vec![]);
    let mut ui = open(cx, &disk, "C:\\x");
    let explorer = ui.explorer.clone();
    ui.visual
        .update(|_, cx| explorer.update(cx, |e, cx| e.set_view(ViewMode::Tree, None, cx)));
    ui.frame();
    ui
}

impl Ui {
    /// Each row's name after a dot for every folder it is in, and whether it says it is open.
    fn items(&mut self) -> Vec<String> {
        let rows = self.explorer.read_with(&self.visual, |e, _| {
            e.active_tab().map(|tab| tab.rows.clone()).unwrap_or_default()
        });
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            let items = window.find_all_by_role(Role::TreeItem);
            let said = items.iter().enumerate().map(|(i, item)| {
                let open = match item.expanded() {
                    Some(true) => " -",
                    Some(false) => " +",
                    None => "",
                };
                format!(
                    "{}{}{open}",
                    ".".repeat(rows.depth(i)),
                    item.label().unwrap_or_default()
                )
            });
            said.collect()
        })
    }

    fn arrow(&mut self, i: usize) {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.click(("file-list-branch", i), cx);
        });
        self.frame();
    }
}

#[gpui_kit::test]
fn the_arrow_opens_a_folder_in_place_and_selects_nothing(cx: &mut TestAppContext) {
    let mut ui = tree(cx);
    assert_eq!(ui.items(), ["docs +", "music +", "alpha.txt"]);
    ui.arrow(0);
    assert_eq!(ui.items(), ["docs -", ".music +", ".inner.txt", "music +", "alpha.txt"]);
    assert_eq!(ui.selected(), Vec::<String>::new());
    // Pressed twice in a row it closes again, and goes nowhere.
    ui.arrow(0);
    assert_eq!(ui.items(), ["docs +", "music +", "alpha.txt"]);
    assert_eq!(ui.path(), "C:\\x");
}

#[gpui_kit::test]
fn right_and_left_open_close_and_walk_the_tree(cx: &mut TestAppContext) {
    let mut ui = tree(cx);
    ui.click(0);
    ui.press("right");
    assert_eq!(ui.items(), ["docs -", ".music +", ".inner.txt", "music +", "alpha.txt"]);
    assert_eq!(ui.focused().as_deref(), Some("docs"));
    ui.press("right");
    assert_eq!(ui.focused().as_deref(), Some("music"));
    ui.press("down");
    ui.press("left");
    assert_eq!(ui.focused().as_deref(), Some("docs"));
    ui.press("left");
    assert_eq!(ui.items(), ["docs +", "music +", "alpha.txt"]);
    // At the top there is nowhere further out, and the folder shown stays.
    ui.press("left");
    assert_eq!(ui.path(), "C:\\x");
}

#[gpui_kit::test]
fn a_folder_further_down_does_not_take_the_size_of_its_namesake(cx: &mut TestAppContext) {
    let mut ui = tree(cx);
    ui.arrow(0);
    let measured = HashMap::from([("music".to_owned(), 7_u64)]);
    let frame = ui.list.read_with(&ui.visual, |list, _| list.frame.clone());
    let with = Frame {
        sizes: Some(Sizes {
            by_name: Arc::new(measured),
            measuring: false,
        }),
        rows: frame.rows.clone(),
        tree: frame.tree.clone(),
        ..ui.visual.update(|_, cx| Frame::blank(cx))
    };
    let size = |i: usize| {
        let entry = with.rows.get(i).expect("a row");
        with.sizes_for(entry).and_then(|sizes| sizes.get(&entry.name).copied())
    };
    assert_eq!((size(1), size(3)), (None, Some(7)));
}

#[gpui_kit::test]
fn a_file_let_go_on_a_row_beside_it_stays_in_its_folder(cx: &mut TestAppContext) {
    let mut ui = tree(cx);
    ui.arrow(0);
    // docs, .music, .inner.txt, music, alpha.txt
    let list = ui.list.clone();
    let mut dest = |row: usize, dragged: &str| {
        ui.visual.update(|window, cx| {
            window.render_frame(cx);
            let at = window.find(("file-row", row)).bounds().center();
            let dragged = [PathBuf::from(dragged)];
            list.read(cx).drop_dest(at, &dragged, window, cx).map(|(_, dest)| dest)
        })
    };
    let (inner, alpha) = ("C:\\x\\docs\\inner.txt", "C:\\x\\alpha.txt");
    assert_eq!(dest(2, inner), None, "it is there already");
    assert_eq!(dest(2, alpha), Some("C:\\x\\docs".into()));
    assert_eq!(dest(1, alpha), Some("C:\\x\\docs\\music".into()));
    assert_eq!(dest(4, inner), Some("C:\\x".into()), "out of the folder");
}

#[gpui_kit::test]
fn opening_a_folder_leaves_the_list_where_it_is_scrolled(cx: &mut TestAppContext) {
    let disk = FakeDisk::new();
    let many = |folder: &str| {
        (0..300)
            .map(|i| file(folder, &format!("{i:03}.txt"), 1, 0))
            .collect::<Vec<_>>()
    };
    disk.folder("C:\\x", [vec![folder("C:\\x", "docs")], many("C:\\x")].concat());
    disk.folder("C:\\x\\docs", many("C:\\x\\docs"));
    let mut ui = open(cx, &disk, "C:\\x");
    let explorer = ui.explorer.clone();
    ui.visual.update(|_, cx| {
        explorer.update(cx, |e, cx| {
            e.set_view(ViewMode::Tree, None, cx);
            e.select_only(Some(Path::new("C:\\x\\250.txt")), cx);
        });
    });
    ui.frame();
    let top = |ui: &Ui| ui.list.read_with(&ui.visual, |list, _| list.scroll_top());
    assert!(top(&ui) > 0., "it goes to what is selected");
    ui.list
        .read_with(&ui.visual, |list, _| list.scroll.scroll_to_item(0, ScrollStrategy::Top));
    ui.frame();
    assert_eq!(top(&ui), 0.);
    ui.arrow(0);
    assert_eq!(top(&ui), 0.);
}
