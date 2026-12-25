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
