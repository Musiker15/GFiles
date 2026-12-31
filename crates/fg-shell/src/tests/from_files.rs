//! Taking over tags and settings from Files: what the dialog says, what it takes, and its Undo.

use super::*;
use crate::from_files::{self, Reader, words};
use fg_import::{FolderLayout, Set, Source, Tag, Tagged};
use glint_core::host::ipc::Channel;
use glint_core::marks::import::Became;
use glint_core::marks::{ImportOptions, ImportPlan, ImportReport, Marks, Progress};
use glint_explorer::state;
use glint_model::habits::SWITCHES;
use glint_model::store::{FolderView, FolderViewPatch, MAX_FOLDER_VIEWS, Settings, Theme, ViewMode};
use glint_views::dialogs::action_run::{CoreError, Fut as Call};
use glint_views::dialogs::marks_import::Backend;
use glint_win::window::Hwnd;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const GARDEN: &str = "11111111-aaaa-4aaa-8aaa-111111111111";
const BILLS: &str = "22222222-bbbb-4bbb-8bbb-222222222222";

/// What the dialog reads, made by hand, and what it was asked.
#[derive(Default)]
struct Fake {
    /// The Files of this PC.
    files: Option<Source>,
    /// What is in an exported file.
    archive: Option<Source>,
    /// The exported file someone chooses.
    picked: Option<String>,
    /// Holds the reading until the test sends on its other end.
    gate: Option<async_channel::Receiver<()>>,
    archives: Mutex<Vec<String>>,
    /// How often it was asked whether there is a Files.
    finds: AtomicUsize,
}

impl Reader for Fake {
    fn find(&self) -> Call<bool, CoreError> {
        self.finds.fetch_add(1, Ordering::Relaxed);
        Box::pin(std::future::ready(Ok(self.files.is_some())))
    }

    fn read(&self) -> Call<Option<Source>, CoreError> {
        let (files, gate) = (self.files.clone(), self.gate.clone());
        Box::pin(async move {
            if let Some(gate) = gate {
                let _ = gate.recv().await;
            }
            Ok(files)
        })
    }

    fn read_archive(&self, path: String) -> Call<Source, CoreError> {
        self.archives.lock().unwrap().push(path);
        let archive = self.archive.clone().ok_or_else(|| CoreError::failed("not an export"));
        Box::pin(std::future::ready(archive))
    }

    fn pick_archive(&self, _: Option<Hwnd>) -> Call<Option<String>, CoreError> {
        Box::pin(std::future::ready(Ok(self.picked.clone())))
    }
}

/// Glint's import without its writing: every item was marked.
#[derive(Default)]
struct Marker {
    applied: Mutex<Vec<ImportPlan>>,
}

impl Backend for Marker {
    fn pick(&self, _: Option<Hwnd>) -> Call<Option<String>, CoreError> {
        Box::pin(std::future::ready(Ok(None)))
    }
    fn pick_folder(&self, _: Option<Hwnd>) -> Call<Option<String>, CoreError> {
        Box::pin(std::future::ready(Ok(None)))
    }
    fn plan(&self, _: String, _: ImportOptions) -> Call<ImportPlan, CoreError> {
        Box::pin(std::future::ready(Err(CoreError::NotRunning)))
    }
    fn apply(&self, plan: ImportPlan, _: Channel<Progress>) -> Call<ImportReport, CoreError> {
        let paths = || plan.items.iter().map(|item| item.path.clone());
        let report = ImportReport {
            marked: plan.items.len().try_into().unwrap(),
            befores: paths().map(|path| (path, Marks::default())).collect(),
            items: paths().map(|path| (path, Became::Marked)).collect(),
            ..ImportReport::default()
        };
        self.applied.lock().unwrap().push(plan);
        Box::pin(std::future::ready(Ok(report)))
    }
}

/// A file of the test's own that Files tagged [`GARDEN`], gone when it ends.
struct Own(PathBuf);

impl Own {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("fg-from-files-{}-{name}.txt", std::process::id()));
        std::fs::write(&path, "x").unwrap();
        let mut stream = path.clone().into_os_string();
        stream.push(":files");
        std::fs::write(stream, GARDEN).unwrap();
        Self(path)
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Two tags, and `file` with the first. Dark, hidden files shown, a wide sidebar, and two settings GFiles hasn't.
fn source(file: &Own) -> Source {
    let tag = |uid: &str, name: &str, color| Tag {
        uid: uid.into(),
        name: name.into(),
        color,
    };
    let Value::Object(settings) = json!({
        "AppThemeMode": "Dark",
        "ShowHiddenItems": true,
        "SidebarWidth": 320,
        "AreAlternateStreamsVisible": true,
        "SomethingNew": "yes",
    }) else {
        unreachable!()
    };
    Source {
        from: PathBuf::from("C:\\files\\filetags.json"),
        tags: vec![tag(GARDEN, "Garden", 0x0000_72BD), tag(BILLS, "Bills", 0x00D9_5319)],
        tagged: Ok(vec![Tagged {
            path: file.0.clone(),
            id: None,
            uids: vec![GARDEN.into()],
        }]),
        layouts: Ok(Vec::new()),
        settings: Some(settings),
    }
}

/// The window with the dialog open on `reader`, once it has read.
struct Rig {
    visual: VisualTestContext,
    marker: Arc<Marker>,
    reader: Arc<Fake>,
}

impl Rig {
    fn new(cx: &mut TestAppContext, reader: Fake) -> Self {
        let rig = Self::reading(cx, reader);
        rig.read()
    }

    /// Not waiting for what is read.
    fn reading(cx: &mut TestAppContext, reader: Fake) -> Self {
        Self::in_window(open(cx, &disk(), "C:\\x"), reader)
    }

    fn in_window(mut visual: VisualTestContext, reader: Fake) -> Self {
        let (marker, reader) = (Arc::new(Marker::default()), Arc::new(reader));
        let (read, mark) = (reader.clone(), marker.clone());
        visual.update(|window, cx| from_files::open_with(window, cx, read, mark));
        frame(&mut visual);
        Self { visual, marker, reader }
    }

    fn read(mut self) -> Self {
        testing::settle(&mut self.visual, "the dialog has read", |cx| {
            !testing::has_id(cx, "from-files-reading")
        });
        self
    }

    fn click(&mut self, id: &'static str) {
        testing::click(&mut self.visual, id);
        frame(&mut self.visual);
    }

    fn point_at(&mut self, id: &'static str) {
        let at = testing::bounds_of(&mut self.visual, id).center();
        self.visual.simulate_mouse_move(at, None, Modifiers::default());
        self.visual.executor().advance_clock(Duration::from_millis(500));
        frame(&mut self.visual);
    }

    fn has(&mut self, id: &'static str) -> bool {
        testing::has_id(&mut self.visual, id)
    }

    fn label(&mut self, id: &'static str) -> String {
        testing::by_id(&mut self.visual, id)
            .label()
            .unwrap_or_default()
            .to_string()
    }

    fn settings(&mut self) -> Settings {
        self.visual.update(|_, cx| state::settings(cx).clone())
    }

    fn sidebar(&mut self) -> f32 {
        self.visual.update(|_, cx| f32::from(fg_views::sidebar::width(cx)))
    }

    fn labels(&mut self) -> Vec<String> {
        self.settings().labels.into_iter().map(|label| label.name).collect()
    }

    fn applied(&self) -> usize {
        self.marker.applied.lock().unwrap().len()
    }

    /// Takes over what is ticked, and lets the marks arrive.
    fn take_over(&mut self) {
        self.click("from-files-apply");
        self.visual.executor().advance_clock(Duration::from_millis(500));
        frame(&mut self.visual);
    }
}

fn of(file: &Own) -> Fake {
    Fake {
        files: Some(source(file)),
        ..Fake::default()
    }
}

/// [`of`] with the first tag alone.
fn of_one_tag(file: &Own) -> Fake {
    let mut fake = of(file);
    fake.files.as_mut().unwrap().tags.truncate(1);
    fake
}

#[gpui_kit::test]
fn the_dialog_says_what_it_found(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let file = Own::new("says");
    let mut rig = Rig::new(cx, of(&file));
    assert_eq!(rig.label("from-files-tags-found"), "2 tags · 1 item");
    assert!(rig.has("from-files-pinned"));
    assert!(!rig.has("from-files-layouts"), "there are none to speak of");
    assert!(!rig.has("from-files-change-0"), "a group is folded at first");
    rig.click("from-files-more-look");
    assert_eq!(rig.label("from-files-change-0"), "Theme: now System, then Dark");
    assert!(!rig.has("from-files-without-0"));
    rig.click("from-files-more-without");
    assert_eq!(rig.label("from-files-without-0"), "Show alternate data streams: On");
    assert_eq!(rig.label("from-files-without-1"), "SomethingNew: yes");
}

#[gpui_kit::test]
fn only_ticked_groups_are_taken(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let file = Own::new("ticked");
    let mut rig = Rig::new(cx, of(&file));
    let before = rig.labels();
    rig.click("from-files-tags");
    rig.click("from-files-group-look");
    rig.take_over();
    let now = rig.settings();
    assert_eq!(now.theme, Theme::System, "its group isn't ticked");
    assert!(now.show_hidden);
    assert!((rig.sidebar() - 320.).abs() < 1.);
    assert_eq!(rig.labels(), before);
    assert_eq!(rig.applied(), 0);
    assert!(!rig.has("from-files"), "the dialog is closed");
}

#[gpui_kit::test]
fn undo_puts_back_the_settings_and_keeps_the_labels(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let file = Own::new("undo");
    let mut rig = Rig::new(cx, of(&file));
    let (before, width) = (rig.settings(), rig.sidebar());
    rig.take_over();
    assert_eq!(rig.applied(), 1);
    let taken = rig.settings();
    assert!(taken.show_hidden && taken.theme == Theme::Dark);
    assert!(rig.labels().ends_with(&["Garden".into(), "Bills".into()]));

    // The marks' notice lies over this one until the pointer is on them.
    rig.point_at("marks-import-what");
    rig.click("from-files-undo");
    let now = rig.settings();
    assert!((rig.sidebar() - width).abs() < 1.);
    let labels = now.labels.clone();
    assert_eq!(labels, taken.labels, "the labels have an Undo of their own");
    assert_eq!(Settings { labels, ..before }, now);
}

#[gpui_kit::test]
fn undo_leaves_what_was_changed_since(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let file = Own::new("since");
    let mut rig = Rig::new(cx, of(&file));
    rig.click("from-files-tags");
    rig.take_over();
    rig.visual
        .update(|_, cx| state::update(cx, |settings| settings.theme = Theme::Light));
    // The notice has gone by now. The settings still know.
    rig.visual.update(|_, cx| {
        assert!(from_files::can_take_back(cx));
        from_files::take_back(cx);
        assert!(!from_files::can_take_back(cx), "that is done once");
    });
    let now = rig.settings();
    assert_eq!(now.theme, Theme::Light);
    assert!(!now.show_hidden);
}

#[gpui_kit::test]
fn without_the_tag_list_the_settings_still_come(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let file = Own::new("no-list");
    let mut from = source(&file);
    from.tagged = Err("no list".into());
    let mut rig = Rig::new(
        cx,
        Fake {
            files: Some(from),
            ..Fake::default()
        },
    );
    assert!(rig.has("from-files-no-list"), "it says how to get them");
    rig.take_over();
    assert!(rig.settings().show_hidden);
    assert!(rig.labels().contains(&"Garden".to_string()), "the tags themselves come");
}

#[gpui_kit::test]
fn an_export_file_can_be_chosen_instead(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let file = Own::new("export");
    let mut rig = Rig::new(
        cx,
        Fake {
            archive: Some(source(&file)),
            picked: Some("C:\\files\\Files.zip".into()),
            ..Fake::default()
        },
    );
    assert!(rig.has("from-files-nothing"), "there is no Files on this PC");
    assert!(!rig.has("from-files-apply"));
    rig.click("from-files-archive");
    let mut rig = rig.read();
    assert_eq!(*rig.reader.archives.lock().unwrap(), ["C:\\files\\Files.zip"]);
    rig.take_over();
    assert!(rig.settings().show_hidden);
}

#[gpui_kit::test]
fn a_file_that_is_something_else_changes_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(
        cx,
        Fake {
            picked: Some("C:\\files\\other.zip".into()),
            ..Fake::default()
        },
    );
    rig.click("from-files-archive");
    let mut rig = rig.read();
    assert_eq!(rig.label("from-files-error"), "not an export");
    assert!(rig.has("from-files-archive"), "another one can be chosen");
}

#[gpui_kit::test]
fn nothing_happens_until_take_over_is_pressed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let file = Own::new("cancel");
    let mut rig = Rig::new(cx, of(&file));
    let (before, width) = (rig.settings(), rig.sidebar());
    rig.click("from-files-cancel");
    assert!(!rig.has("from-files"));
    assert_eq!(rig.settings(), before);
    assert!((rig.sidebar() - width).abs() < 1.);
    assert_eq!((rig.applied(), testing::notices(&mut rig.visual)), (0, 0));
}

#[gpui_kit::test]
fn closing_while_it_reads_leaves_everything(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let file = Own::new("closing");
    let (open, gate) = async_channel::bounded(1);
    let mut reader = of(&file);
    reader.gate = Some(gate);
    let mut rig = Rig::reading(cx, reader);
    assert!(rig.has("from-files-reading"));
    let before = rig.settings();
    press(&mut rig.visual, "escape");
    assert!(!rig.has("from-files"));
    open.try_send(()).unwrap();
    frame(&mut rig.visual);
    assert!(!rig.has("from-files"));
    assert_eq!(rig.settings(), before);
    assert_eq!((rig.applied(), testing::notices(&mut rig.visual)), (0, 0));
}

#[gpui_kit::test]
fn every_control_has_a_name(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let file = Own::new("names");
    let mut rig = Rig::new(cx, of(&file));
    for id in [
        "from-files",
        "from-files-tags",
        "from-files-group-look",
        "from-files-group-files",
        "from-files-group-layout",
        "from-files-group-sidebar",
        "from-files-group-start",
        "from-files-more-look",
        "from-files-more-without",
        "from-files-archive",
        "from-files-cancel",
        "from-files-apply",
    ] {
        assert!(!rig.label(id).is_empty(), "{id}");
    }
}

/// The sidebar and the home page fold by these words, and the import writes them.
#[test]
fn the_import_knows_the_words_of_the_sections() {
    let mapped = |open: bool| {
        let Value::Object(files) = json!({
            "IsPinnedSectionExpanded": open, "IsDriveSectionExpanded": open, "IsCloudDriveSectionExpanded": open,
            "IsLibrarySectionExpanded": open, "IsNetworkSectionExpanded": open, "IsWslSectionExpanded": open, "IsFileTagsSectionExpanded": open,
            "FoldersWidgetExpanded": open, "DrivesWidgetExpanded": open, "NetworkLocationsWidgetExpanded": open,
            "FileTagsWidgetExpanded": open, "RecentFilesWidgetExpanded": open,
        }) else {
            unreachable!()
        };
        let mut settings = Settings::default();
        let mut look = fg_import::WindowLook::default();
        for change in fg_import::map(&files, &settings.clone(), &look, crate::commands::TAKES).changes {
            change.apply(&mut settings, &mut look);
        }
        settings.sidebar_folded
    };
    let folds = [fg_views::sidebar::folds(), fg_views::home::folds()].concat();
    let mut ours: Vec<String> = folds.into_iter().map(|(word, _)| word).collect();
    // Files saves no searches.
    ours.retain(|word| word != "files:searches");
    ours.sort();
    let mut theirs = [mapped(true), mapped(false)].concat();
    theirs.sort();
    assert_eq!(theirs, ours);
}

/// A start of the app, in the tray or not: whether it offers the import, and whether it looked for Files.
fn start(visual: &mut VisualTestContext, tray: bool, reader: Fake) -> (bool, bool) {
    let reader = Arc::new(reader);
    let asked = reader.clone();
    visual.update(|window, cx| from_files::offer(tray, window, cx, asked));
    frame(visual);
    let looked = reader.finds.load(Ordering::Relaxed) > 0;
    (testing::has_id(visual, "from-files-offer"), looked)
}

#[gpui_kit::test]
fn the_offer_comes_once_and_only_with_files_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let file = Own::new("offer");
    let mut visual = open(cx, &disk(), "C:\\x");
    assert_eq!(
        start(&mut visual, false, Fake::default()),
        (false, true),
        "there is no Files"
    );
    assert_eq!(start(&mut visual, false, of(&file)), (true, true));
    testing::click(&mut visual, "from-files-not-now");
    visual.executor().advance_clock(Duration::from_secs(1));
    frame(&mut visual);
    assert_eq!(start(&mut visual, false, of(&file)), (false, false), "it was said");
}

#[gpui_kit::test]
fn the_offer_opens_the_dialog(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let file = Own::new("look");
    let mut visual = open(cx, &disk(), "C:\\x");
    start(&mut visual, false, of(&file));
    testing::click(&mut visual, "from-files-look");
    testing::settle(&mut visual, "the dialog has read", |cx| {
        testing::has_id(cx, "from-files-tags-found")
    });
}

#[gpui_kit::test]
fn a_start_in_the_tray_keeps_the_offer_for_later(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let file = Own::new("tray");
    let mut visual = open(cx, &disk(), "C:\\x");
    assert_eq!(start(&mut visual, true, of(&file)), (false, false));
    assert_eq!(start(&mut visual, false, of(&file)), (true, true));
}

#[gpui_kit::test]
fn a_measured_start_does_not_look_for_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let file = Own::new("measured");
    let mut visual = open(cx, &disk(), "C:\\x");
    TestAppContext::update(&visual, |cx| crate::keep_nothing(false, cx));
    assert_eq!(start(&mut visual, false, of(&file)), (false, false));
}

#[gpui_kit::test]
fn another_windows_process_does_not_look_for_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let file = Own::new("secondary");
    let mut visual = open(cx, &disk(), "C:\\x");
    let _secondary = secondary::as_secondary(secondary::window_on("C:\\x"));
    assert_eq!(start(&mut visual, false, of(&file)), (false, false));
}

/// What the item has in GFiles stays, so what Files has for it doesn't come: that isn't "here already".
#[gpui_kit::test]
fn an_item_that_keeps_its_own_label_is_said(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let file = Own::new("own label");
    let label = |name: &str| {
        let mut stream = file.0.clone().into_os_string();
        stream.push(":glint.label");
        std::fs::write(stream, name).unwrap();
    };
    let gone = file.0.with_extension("gone");
    let mut reader = of_one_tag(&file);
    let source = reader.files.as_mut().unwrap();
    source.tagged.as_mut().unwrap().push(Tagged {
        path: gone,
        id: None,
        uids: vec![GARDEN.into()],
    });
    let garden = glint_model::marks::Label {
        name: "Garden".into(),
        color: 0,
        was: Vec::new(),
    };
    let mut visual = open(cx, &disk(), "C:\\x");
    visual.update(|_, cx| state::update(cx, |settings| settings.labels.push(garden)));
    label("Red");
    let mut rig = Rig::in_window(visual, reader).read();
    assert_eq!(
        rig.label("from-files-tags-own"),
        "With another label, which they keep: 1"
    );
    assert_eq!(rig.label("from-files-tags-gone"), "Not found, so left out: 1");
    assert!(!rig.has("from-files-tags-says"));

    rig.click("from-files-cancel");
    label("Garden");
    let Rig { visual, .. } = rig;
    let mut rig = Rig::in_window(visual, of_one_tag(&file)).read();
    assert_eq!(rig.label("from-files-tags-says"), "All of it is here already.");
}

/// The bar lies over what scrolls and takes the clicks there.
#[gpui_kit::test]
fn the_scrollbar_has_room_beside_the_groups(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let file = Own::new("scrollbar");
    let mut rig = Rig::reading(cx, of(&file)).read();
    rig.click("from-files-more-without");
    let more = testing::bounds_of(&mut rig.visual, "from-files-more-without");
    let edge = testing::bounds_of(&mut rig.visual, "from-files-apply");
    assert!(more.right() + px(12.) <= edge.right(), "{more:?} {edge:?}");
}

/// The import brings these over by their words, which the settings name.
#[test]
fn every_switch_and_menu_entry_has_a_name_of_its_own() {
    let habits = SWITCHES.map(|(key, _)| Set::Habit { key, on: true });
    let menu = fg_views::settings::menu_entries();
    let entries = menu.iter().map(|(key, _)| Set::MenuEntry { key, shown: false });
    let mut names = std::collections::HashSet::new();
    for set in habits.into_iter().chain(entries) {
        let name = words::name(&set);
        assert!(
            !name.contains('_') && !name.starts_with(' '),
            "{set:?} is called {name:?}"
        );
        assert!(names.insert(name), "{set:?}");
        assert_ne!(words::value(&set), "");
    }
    // The import knows every entry of the menus that Files has.
    let Value::Object(files) = json!({
        "ShowOpenInNewTab": false, "ShowOpenInNewWindow": false, "ShowOpenInNewPane": false, "ShowCopyPath": false,
        "ShowPinToSideBar": false, "ShowCompressionOptions": false, "ShowSendToMenu": false, "ShowOpenTerminal": false,
        "ShowEditTagsMenu": false, "ShowCreateShortcut": false, "ShowCreateFolderWithSelection": false,
        "ShowPinToStart": false, "ShowFlattenOptions": false, "ShowCreateAlternateDataStream": false,
    }) else {
        unreachable!()
    };
    let (mut settings, mut look) = (Settings::default(), fg_import::WindowLook::default());
    for change in fg_import::map(&files, &settings.clone(), &look, crate::commands::TAKES).changes {
        change.apply(&mut settings, &mut look);
    }
    // Files converts and duplicates nothing, has no folders with a password or with rules, and leaves packages to Windows.
    let files_has = menu
        .iter()
        .filter(|(key, _)| !matches!(*key, "convert" | "duplicate" | "packages" | "protect" | "rules"));
    let all: std::collections::BTreeSet<_> = files_has.map(|(key, _)| (*key).to_string()).collect();
    assert_eq!(look.choices.menu_left_out, all);
}

/// Folders of the test's own, gone when it ends.
struct Folders(PathBuf);

impl Folders {
    fn new(name: &str, folders: &[&str]) -> Self {
        let root = std::env::temp_dir().join(format!("fg-from-files-{}-{name}", std::process::id()));
        for folder in folders {
            std::fs::create_dir_all(root.join(folder)).unwrap();
        }
        Self(root)
    }

    fn place(&self, name: &str) -> Location {
        Location::from_path(self.0.join(name))
    }

    /// A Files that shows each of `folders` as cards, and has no tags and no settings.
    fn as_cards(&self, folders: &[&str]) -> Fake {
        let layouts = folders.iter().map(|name| FolderLayout {
            path: self.0.join(name),
            id: None,
            view: cards(),
        });
        Fake {
            files: Some(Source {
                from: PathBuf::from("C:\\files\\filetags.json"),
                tags: Vec::new(),
                tagged: Ok(Vec::new()),
                layouts: Ok(layouts.collect()),
                settings: None,
            }),
            ..Fake::default()
        }
    }
}

impl Drop for Folders {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn cards() -> FolderView {
    FolderView {
        view: Some(ViewMode::Cards),
        ..FolderView::default()
    }
}

/// The layout kept for `place`.
fn kept(visual: &mut VisualTestContext, place: &Location) -> Option<ViewMode> {
    read(visual, |e| e.memory().folder_view(place).and_then(|own| own.view))
}

/// Someone shows these folders as a grid.
fn as_grid(visual: &mut VisualTestContext, places: impl IntoIterator<Item = Location>) {
    let view = FolderView {
        view: Some(ViewMode::Grid),
        at: 5,
        ..FolderView::default()
    };
    let views = places.into_iter().map(|place| (place, Some(view.clone()))).collect();
    visual.update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| e.put_folder_views(views, cx)));
}

#[gpui_kit::test]
fn single_folders_get_their_layouts_and_lose_them_with_undo(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let folders = Folders::new("come", &["a", "b", "c"]);
    let mut visual = open(cx, &disk(), "C:\\x");
    let [a, b, c] = ["a", "b", "c"].map(|name| folders.place(name));
    as_grid(&mut visual, [c.clone()]);
    let mut rig = Rig::in_window(visual, folders.as_cards(&["a", "b", "c", "gone"])).read();
    assert_eq!(rig.label("from-files-layouts-found"), "2 folders");
    assert_eq!(
        rig.label("from-files-layouts-own"),
        "With another layout here, which they keep: 1"
    );
    assert_eq!(rig.label("from-files-layouts-gone"), "Not found, so left out: 1");
    assert_eq!(kept(&mut rig.visual, &a), None, "nothing happens before Take over");
    rig.take_over();
    let now = |rig: &mut Rig| [&a, &b, &c].map(|place| kept(&mut rig.visual, place));
    assert_eq!(
        now(&mut rig),
        [Some(ViewMode::Cards), Some(ViewMode::Cards), Some(ViewMode::Grid)],
        "a layout someone chose here stays"
    );
    // Someone changes one of them since.
    as_grid(&mut rig.visual, [b.clone()]);
    rig.click("from-files-undo");
    assert_eq!(now(&mut rig), [None, Some(ViewMode::Grid), Some(ViewMode::Grid)]);
}

#[gpui_kit::test]
fn unticked_the_layouts_stay_behind(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let folders = Folders::new("unticked", &["a"]);
    let mut rig = Rig::new(cx, folders.as_cards(&["a"]));
    rig.click("from-files-layouts");
    assert!(
        testing::by_id(&mut rig.visual, "from-files-apply")
            .disabled()
            .unwrap_or(false)
    );
    rig.click("from-files-layouts");
    rig.click("from-files-layouts");
    rig.click("from-files-apply");
    assert_eq!(kept(&mut rig.visual, &folders.place("a")), None);
}

#[gpui_kit::test]
fn layouts_files_doesnt_use_any_more_are_not_ticked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let folders = Folders::new("alike", &["a"]);
    let mut fake = folders.as_cards(&["a"]);
    let Value::Object(settings) = json!({ "SyncFolderPreferencesAcrossDirectories": true }) else {
        unreachable!()
    };
    fake.files.as_mut().unwrap().settings = Some(settings);
    let mut rig = Rig::new(cx, fake);
    rig.click("from-files-apply");
    assert_eq!(kept(&mut rig.visual, &folders.place("a")), None);
}

#[gpui_kit::test]
fn the_oldest_of_ours_isnt_pushed_out(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let folders = Folders::new("room", &["a", "b", "c"]);
    let mut visual = open(cx, &disk(), "C:\\x");
    let ours = (0..MAX_FOLDER_VIEWS - 2).map(|n| Location::parse(&format!("C:\\ours\\{n}")));
    as_grid(&mut visual, ours.clone());
    let mut rig = Rig::in_window(visual, folders.as_cards(&["a", "b", "c"])).read();
    assert_eq!(rig.label("from-files-layouts-found"), "2 folders");
    assert_eq!(rig.label("from-files-layouts-no-room"), "More than GFiles remembers: 1");
    rig.take_over();
    let all = |visual: &mut VisualTestContext| ours.clone().all(|place| kept(visual, &place).is_some());
    assert!(all(&mut rig.visual));
    // The next one chosen here takes the room of one that came along.
    rig.visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            let mut app = e.memory().app().clone();
            let grid = FolderViewPatch {
                view: Some(ViewMode::Grid),
                ..FolderViewPatch::default()
            };
            app.set_folder_view(&Location::parse("C:\\new"), Some(grid), 9);
            e.set_memory(explorer::Memory::from_app_state(app), cx);
        });
    });
    assert!(all(&mut rig.visual));
}

#[gpui_kit::test]
fn layouts_that_couldnt_be_read_are_said(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let folders = Folders::new("unread", &[]);
    let mut fake = folders.as_cards(&[]);
    fake.files.as_mut().unwrap().layouts = Err("no".into());
    let mut rig = Rig::new(cx, fake);
    assert!(rig.has("from-files-layouts-unread"));
}
