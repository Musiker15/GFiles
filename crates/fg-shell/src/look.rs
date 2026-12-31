//! What GFiles keeps of its look that Glint has no place for: how wide the sidebar is and whether it shows, how big the
//! items of each layout are, whether the bars show, how lists behave, and what is chosen for the home page, the sidebar and the start. It
//! is a file beside Glint's saved state, read before the first frame and written once nothing has changed for a moment.

use crate::window::FilesWindow;
use crate::{NAME, keeps};
use fg_import::{OCCASIONS, Toolbar, free_name, read_toolbar, write_toolbar};
use fg_views::aliases;
use fg_views::choices::{self, Choices, Chosen, Coloring, Material, NewTab, PinGroup, Theme, choices};
use fg_views::layout_menu::{row_size, set_row_size};
use fg_views::pin_groups;
use fg_views::sidebar;
use fg_views::tab_column;
use glint_explorer::persistence;
use glint_explorer::platform::{launch, secondary};
use glint_kit::kit::prelude::*;
use glint_model::aliases::Alias;
use glint_model::grid::{cards_size, names_size, set_cards_size, set_names_size};
use glint_model::habits::{Dates, FirstLayout, Habits, SWITCHES, Sizes};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The file, beside `state.json`.
const FILE: &str = "gfiles.json";
/// How long nothing has to change before it is written, so dragging the sidebar's edge writes once.
const QUIET: Duration = Duration::from_millis(500);
/// How long a later window waits for the first one's file to have what it told it.
const KEPT_WITHIN: Duration = Duration::from_secs(5);

/// The most of these that are read. Nobody makes so many, and a file that says so would keep the start waiting.
const MOST_THEMES: usize = 200;
const MOST_ALIASES: usize = 500;
const MOST_PAGES: usize = 50;

/// What is kept.
pub(crate) use fg_import::WindowLook as Look;

/// The look as it was read or last written, and where it goes.
struct Kept {
    look: Look,
    /// What a newer version has in the file: it stays there.
    others: Map<String, Value>,
    /// None where nothing may be written: another window's process, or a measured run.
    file: Option<PathBuf>,
    /// The look now, where it is another one than was written.
    waiting: Option<Look>,
    /// Writes it soon.
    soon: Option<Task<()>>,
}

impl Global for Kept {}

/// What `bytes` say, each part on its own: one that is missing or makes no sense is Files' own.
pub(crate) fn parse(bytes: &[u8]) -> Look {
    let read: Value = serde_json::from_slice(bytes).unwrap_or_default();
    let own = Look::default();
    let flag = |key: &str, own: bool| read.get(key).and_then(Value::as_bool).unwrap_or(own);
    let width = |key: &str, own: f32| {
        let width = read
            .get(key)
            .and_then(|value| serde_json::from_value::<f32>(value.clone()).ok());
        width.filter(|width| width.is_finite()).unwrap_or(own)
    };
    let step = |key: &str, own: usize| {
        let step = read.get(key).and_then(Value::as_u64);
        step.and_then(|step| usize::try_from(step).ok()).unwrap_or(own)
    };
    Look {
        sidebar_width: width("sidebar_width", own.sidebar_width),
        tabs_width: width("tabs_width", own.tabs_width),
        sidebar_open: flag("sidebar_open", own.sidebar_open),
        row_size: step("row_size", own.row_size),
        names_size: step("names_size", own.names_size),
        cards_size: step("cards_size", own.cards_size),
        choices: Choices {
            hidden_parts: words(&read, "hidden_parts").map_or(own.choices.hidden_parts, BTreeSet::from_iter),
            hidden_sections: words(&read, "hidden_sections").map_or(own.choices.hidden_sections, BTreeSet::from_iter),
            toolbar: flag("toolbar_shown", own.choices.toolbar),
            status_bar: flag("status_bar", own.choices.status_bar),
            start_pages: words(&read, "start_pages").map_or(own.choices.start_pages, |mut pages| {
                pages.truncate(MOST_PAGES);
                pages
            }),
            habits: habits_in(&read, own.choices.habits),
            files_and_folders: flag("files_and_folders", own.choices.files_and_folders),
            menu_left_out: words(&read, "menu_left_out").map_or(own.choices.menu_left_out, BTreeSet::from_iter),
            language: language(&read),
            git: flag("git", own.choices.git),
            editor: read.get("editor").and_then(Value::as_str).map(String::from),
            editor_everywhere: flag("editor_everywhere", own.choices.editor_everywhere),
            keys: keys_in(&read),
            toolbar_items: read.get("toolbar_items").and_then(read_toolbar),
            filter_bar: flag("filter_bar", own.choices.filter_bar),
            folder_head: flag("folder_head", own.choices.folder_head),
            material: read["material"].as_str().and_then(Material::of).unwrap_or_default(),
            coloring: Coloring::read(read["coloring"].as_str().unwrap_or_default()),
            themes: themes_in(&read),
            section_order: words(&read, "section_order").unwrap_or_default(),
            aliases: aliases_in(&read),
            shelf: flag("shelf", own.choices.shelf),
            shelf_button: flag("shelf_button", own.choices.shelf_button),
            tab_actions: flag("tab_actions", own.choices.tab_actions),
            side_tabs: flag("side_tabs", own.choices.side_tabs),
            status_center: flag("status_center", own.choices.status_center),
            new_tab: read["new_tab"].as_str().and_then(NewTab::of).unwrap_or_default(),
            new_tab_folder: read["new_tab_folder"].as_str().unwrap_or_default().to_string(),
            two_panes: flag("two_panes", own.choices.two_panes),
            panes_over: flag("panes_over", own.choices.panes_over),
            pdf_tools: flag("pdf_tools", own.choices.pdf_tools),
            quick_programs: flag("quick_programs", own.choices.quick_programs),
            quick_settings: flag("quick_settings", own.choices.quick_settings),
            quick_bookmarks: flag("quick_bookmarks", own.choices.quick_bookmarks),
            quick_sums: flag("quick_sums", own.choices.quick_sums),
            own_index: flag("own_index", own.choices.own_index),
            own_index_kept: flag("own_index_kept", own.choices.own_index_kept),
            same_desktop: flag("same_desktop", own.choices.same_desktop),
            dialog_keys: match read.get("dialog_keys") {
                None => own.choices.dialog_keys,
                // An empty one for none, as a file that says null says nothing.
                Some(keys) => keys.as_str().filter(|keys| !keys.is_empty()).map(String::from),
            },
            pin_groups: groups_in(&read),
        },
    }
}

/// The language that was chosen, if one was. Before anything else of the app: the first text drawn is in it already.
#[must_use]
pub fn language_of_start() -> Option<String> {
    language_in(&persistence::state_path()?.with_file_name(FILE))
}

/// The language that `file` has.
pub(crate) fn language_in(file: &Path) -> Option<String> {
    language(&serde_json::from_slice(&std::fs::read(file).ok()?).ok()?)
}

fn language(read: &Value) -> Option<String> {
    read.get("language").and_then(Value::as_str).map(String::from)
}

/// How lists behave by what `read` says, and by `own` where it says nothing.
fn habits_in(read: &Value, own: Habits) -> Habits {
    let read = &read["habits"];
    let mut habits = own;
    for (key, switch) in SWITCHES {
        if let Some(on) = read[key].as_bool() {
            *switch(&mut habits) = on;
        }
    }
    habits.dates = read["dates"].as_str().and_then(Dates::of_key).unwrap_or(own.dates);
    habits.sizes = read["sizes"].as_str().and_then(Sizes::of_key).unwrap_or(own.sizes);
    let first_layout = read["first_layout"].as_str().and_then(FirstLayout::of_key);
    habits.first_layout = first_layout.unwrap_or(own.first_layout);
    habits
}

/// `habits` as they are kept, beside what else a newer version `had` there.
fn habits_out(mut habits: Habits, had: Option<&Value>) -> Value {
    let mut all = had.and_then(Value::as_object).cloned().unwrap_or_default();
    for (key, switch) in SWITCHES {
        all.insert(key.into(), (*switch(&mut habits)).into());
    }
    all.insert("dates".into(), habits.dates.key().into());
    all.insert("sizes".into(), habits.sizes.key().into());
    all.insert("first_layout".into(), habits.first_layout.key().into());
    Value::Object(all)
}

/// The keys that were changed, by the names of their commands.
fn keys_in(read: &Value) -> BTreeMap<String, Vec<String>> {
    let all = read["keys"].as_object().into_iter().flatten();
    all.filter_map(|(id, _)| Some((id.clone(), words(&read["keys"], id)?)))
        .collect()
}

/// The toolbar as it is kept, beside the occasions a newer version `had` there.
fn toolbar_out(items: Option<&Toolbar>, had: Option<&Value>) -> Option<Value> {
    let mut all = had.and_then(Value::as_object).cloned().unwrap_or_default();
    all.retain(|occasion, _| !OCCASIONS.contains(&occasion.as_str()));
    if let Value::Object(ours) = write_toolbar(items?) {
        all.extend(ours);
    }
    Some(Value::Object(all))
}

/// The groups of pinned folders: each name once, and each folder in one of them.
fn groups_in(read: &Value) -> Vec<PinGroup> {
    let written = read["pin_groups"].as_array().into_iter().flatten();
    pin_groups::tidy(written.map(|group| PinGroup {
        name: group["name"].as_str().unwrap_or_default().to_string(),
        folders: words(group, "folders").unwrap_or_default(),
        folded: group["folded"].as_bool().unwrap_or_default(),
    }))
}

fn group_out(group: &PinGroup) -> Value {
    json!({ "name": group.name, "folders": group.folders, "folded": group.folded })
}

/// The themes someone has, each name once.
fn themes_in(read: &Value) -> Vec<Theme> {
    let mut themes: Vec<Theme> = Vec::new();
    let written = read["themes"].as_array().into_iter().flatten();
    for theme in written.filter_map(Theme::read).take(MOST_THEMES) {
        if !theme.name.is_empty() && !themes.iter().any(|one| one.name == theme.name) {
            themes.push(theme);
        }
    }
    themes
}

/// The short names of folders, if someone changed them.
fn aliases_in(read: &Value) -> Option<Vec<Alias>> {
    let text = |one: &Value, key: &str| one[key].as_str().map(String::from);
    let one = |one: &Value| {
        Some(Alias {
            name: text(one, "name")?,
            path: text(one, "path")?,
        })
    };
    Some(
        read["aliases"]
            .as_array()?
            .iter()
            .filter_map(one)
            .take(MOST_ALIASES)
            .collect(),
    )
}

fn aliases_out(all: &[Alias]) -> Vec<Value> {
    let one = |alias: &Alias| json!({ "name": alias.name, "path": alias.path });
    all.iter().map(one).collect()
}

/// The words of the list `key`, if it is one.
fn words(read: &Value, key: &str) -> Option<Vec<String>> {
    let list = read.get(key)?.as_array()?;
    Some(list.iter().filter_map(|word| word.as_str().map(String::from)).collect())
}

/// The window, for what changes its look without being a part of it.
struct Shown(WeakEntity<FilesWindow>);

impl Global for Shown {}

/// Reads the look and gives it to the sidebar and the lists. Before the first window.
pub(crate) fn init(cx: &mut App) {
    init_at(cx, persistence::state_path().map(|state| state.with_file_name(FILE)));
    cx.on_app_quit(|cx| {
        flush(cx);
        std::future::ready(())
    })
    .detach();
}

/// [`init`] with the file at `file`.
pub(crate) fn init_at(cx: &mut App, file: Option<PathBuf>) {
    let bytes = file.as_ref().and_then(|file| std::fs::read(file).ok());
    let bytes = bytes.unwrap_or_default();
    let mut look = parse(&bytes);
    // Each keeps within its own bounds, which are then what is kept.
    sidebar::set_width(cx, px(look.sidebar_width));
    tab_column::set_width(cx, px(look.tabs_width));
    set_sizes(&look, cx);
    look.sidebar_width = f32::from(sidebar::width(cx));
    look.tabs_width = f32::from(tab_column::width(cx));
    look.row_size = row_size(cx);
    look.names_size = names_size();
    look.cards_size = cards_size();
    choose(&look, cx);
    if let Some(file) = file.clone().filter(|_| secondary::is_secondary()) {
        follow_first(file, cx);
        tell_first(cx);
    }
    cx.set_global(Kept {
        look,
        others: serde_json::from_slice(&bytes).unwrap_or_default(),
        file: file.filter(|_| !secondary::is_secondary() && keeps(cx)),
        waiting: None,
        soon: None,
    });
}

/// Keeps a later window's keys, toolbar, colors and groups as the first one has them, for as long as it is open: a key that was moved
/// must not go on doing the old thing there.
fn follow_first(file: PathBuf, cx: &mut App) {
    let (changed_in, changed) = async_channel::unbounded::<()>();
    let watch = secondary::watch_file(&file, move || {
        // Nobody listens any more only as the app ends.
        changed_in.try_send(()).ok();
    });
    let Some(watch) = watch else { return };
    cx.spawn(async move |cx| {
        let _watch = watch;
        while changed.recv().await.is_ok() {
            let from = file.clone();
            if let Ok(bytes) = cx.background_spawn(async move { std::fs::read(from) }).await {
                cx.update(|cx| take_over(&bytes, cx));
            }
        }
    })
    .detach();
}

/// The groups of pinned folders as the first window has them, as far as this one knows.
struct Groups {
    known: Vec<PinGroup>,
    told: Option<Told>,
}

impl Global for Groups {}

impl Groups {
    fn of(known: Vec<PinGroup>) -> Self {
        Self { known, told: None }
    }
}

/// The first window was told of these groups, and its file doesn't have them yet.
struct Told {
    groups: Vec<PinGroup>,
    /// What the file had instead: a change from before, or one of another window.
    instead: Option<Vec<PinGroup>>,
    /// Goes by the file after all, when the groups don't come.
    _late: Task<()>,
}

/// Has the first window keep the groups of pinned folders that are changed in this later one, which keeps nothing itself.
fn tell_first(cx: &mut App) {
    // One after the other, or an older change could come last.
    let (told_in, told) = async_channel::unbounded::<String>();
    cx.background_spawn(async move {
        while let Ok(change) = told.recv().await {
            // Without a first window there is none to keep it.
            let _ = launch::ask_main_to_keep(change);
        }
    })
    .detach();
    cx.set_global(Groups::of(choices(cx).pin_groups.clone()));
    cx.observe_global::<Chosen>(move |cx| {
        if let Some(change) = changed_groups(cx) {
            told_in.try_send(change).ok();
        }
    })
    .detach();
}

/// What the first window is to hear of the groups, if they were changed here.
pub(crate) fn changed_groups(cx: &mut App) -> Option<String> {
    let groups = choices(cx).pin_groups.clone();
    if cx.global::<Groups>().known == groups {
        return None;
    }
    let change = json!({ "pin_groups": groups.iter().map(group_out).collect::<Vec<_>>() }).to_string();
    let late = cx.spawn(async move |cx| {
        cx.background_executor().timer(KEPT_WITHIN).await;
        cx.update(|cx| {
            let told = cx.global_mut::<Groups>().told.take();
            if let Some(groups) = told.and_then(|told| told.instead) {
                take_groups(groups, cx);
            }
        });
    });
    cx.set_global(Groups {
        known: groups.clone(),
        told: Some(Told {
            groups,
            instead: None,
            _late: late,
        }),
    });
    Some(change)
}

/// The first window's file has these `groups`: whether this window goes by them. It doesn't while the file is still to get
/// what was changed here, which would be undone.
fn is_to_take(groups: &[PinGroup], cx: &mut App) -> bool {
    let told = cx.try_global::<Groups>().and_then(|groups| groups.told.as_ref());
    if told.is_none_or(|told| told.groups == groups) {
        return true;
    }
    if let Some(told) = &mut cx.global_mut::<Groups>().told {
        told.instead = Some(groups.to_vec());
    }
    false
}

/// Has the groups of the first window here too.
fn take_groups(groups: Vec<PinGroup>, cx: &mut App) {
    // Nothing the first window has to hear of.
    cx.set_global(Groups::of(groups.clone()));
    choices::change(cx, |choices| choices.pin_groups = groups);
}

/// Keeps what a later window says was changed there: the groups of pinned folders, and nothing else.
pub(crate) fn keep_for_another(change: &str, cx: &mut App) {
    let Ok(change) = serde_json::from_str::<Value>(change) else {
        return;
    };
    if change["pin_groups"].is_array() {
        choices::change(cx, |choices| choices.pin_groups = groups_in(&change));
        // Kept now and not once it is drawn: in the tray it isn't.
        let mut look = of_start(cx);
        look.choices.pin_groups.clone_from(&choices(cx).pin_groups);
        keep(look, cx);
    }
}

/// Takes the keys, the toolbar, the colors and the groups of pinned folders that `bytes` say. A file that is only half there
/// says nothing.
pub(crate) fn take_over(bytes: &[u8], cx: &mut App) {
    if serde_json::from_slice::<Map<String, Value>>(bytes).is_err() {
        return;
    }
    let first = parse(bytes).choices;
    if is_to_take(&first.pin_groups, cx) {
        take_groups(first.pin_groups, cx);
    }
    choices::change(cx, |choices| {
        choices.dialog_keys = first.dialog_keys;
        choices.keys = first.keys;
        choices.toolbar_items = first.toolbar_items;
        choices.material = first.material;
        choices.coloring = first.coloring;
        choices.themes = first.themes;
    });
}

/// The look a new window starts with.
pub(crate) fn of_start(cx: &App) -> Look {
    cx.try_global::<Kept>()
        .map_or_else(Look::default, |kept| kept.known().clone())
}

impl Kept {
    /// The look as it is, written or not.
    fn known(&self) -> &Look {
        self.waiting.as_ref().unwrap_or(&self.look)
    }
}

fn choose(look: &Look, cx: &mut App) {
    choices::change(cx, |choices| choices.clone_from(&look.choices));
}

/// Says that `window` is the one whose look this is.
pub(crate) fn belongs_to(window: WeakEntity<FilesWindow>, cx: &mut App) {
    cx.set_global(Shown(window));
}

fn window(cx: &App) -> Option<Entity<FilesWindow>> {
    cx.try_global::<Shown>()?.0.upgrade()
}

/// How the window looks now.
pub(crate) fn now(cx: &App) -> Look {
    window(cx).map_or_else(|| of_start(cx), |window| of(window.read(cx), cx))
}

/// Gives the layouts their sizes.
fn set_sizes(look: &Look, cx: &mut App) {
    set_row_size(cx, look.row_size);
    set_names_size(look.names_size);
    set_cards_size(look.cards_size);
}

/// Gives the window another look.
pub(crate) fn change(look: &Look, cx: &mut App) {
    sidebar::set_width(cx, px(look.sidebar_width));
    sidebar::set_shown(cx, look.sidebar_open);
    tab_column::set_width(cx, px(look.tabs_width));
    set_sizes(look, cx);
    choose(look, cx);
    if let Some(window) = window(cx) {
        window.update(cx, |window, cx| {
            window.sidebar_shown = look.sidebar_open;
            cx.notify();
        });
    }
}

fn of(window: &FilesWindow, cx: &App) -> Look {
    Look {
        sidebar_width: f32::from(sidebar::width(cx)),
        tabs_width: f32::from(tab_column::width(cx)),
        sidebar_open: window.sidebar_shown,
        row_size: row_size(cx),
        names_size: names_size(),
        cards_size: cards_size(),
        choices: choices(cx).clone(),
    }
}

/// Takes in how `window` looks now, and writes it soon if that is new. Drawn, every window says so: whatever changed
/// it draws the window again.
pub(crate) fn follow(window: &FilesWindow, cx: &mut App) {
    keep(of(window, cx), cx);
}

/// Writes `look` soon, if that is new.
fn keep(look: Look, cx: &mut App) {
    let Some(kept) = cx.try_global::<Kept>() else { return };
    if kept.file.is_none() || look == *kept.known() {
        return;
    }
    let soon = cx.spawn(async move |cx| {
        cx.background_executor().timer(QUIET).await;
        if let Some((file, text)) = cx.update(take) {
            cx.background_spawn(async move { write(&file, &text) }).await;
        }
    });
    let kept = cx.global_mut::<Kept>();
    kept.waiting = Some(look);
    kept.soon = Some(soon);
}

/// Writes the look now, if it changed since it was written, and waits for it: for the app's end.
pub(crate) fn flush(cx: &mut App) {
    if let Some((file, text)) = take(cx) {
        write(&file, &text);
    }
}

/// What to write and where, once.
fn take(cx: &mut App) -> Option<(PathBuf, String)> {
    if !cx.has_global::<Kept>() {
        return None;
    }
    let kept = cx.global_mut::<Kept>();
    kept.look = kept.waiting.take()?;
    Some((kept.file.clone()?, text(&kept.look, &kept.others)))
}

/// The file's text: `look`, and what else was in it.
fn text(look: &Look, others: &Map<String, Value>) -> String {
    let ours = json!({
        "sidebar_width": look.sidebar_width,
        "tabs_width": look.tabs_width,
        "sidebar_open": look.sidebar_open,
        "toolbar_shown": look.choices.toolbar,
        "row_size": look.row_size,
        "names_size": look.names_size,
        "cards_size": look.cards_size,
        "hidden_parts": look.choices.hidden_parts,
        "hidden_sections": look.choices.hidden_sections,
        "status_bar": look.choices.status_bar,
        "start_pages": look.choices.start_pages,
        "habits": habits_out(look.choices.habits, others.get("habits")),
        "files_and_folders": look.choices.files_and_folders,
        "menu_left_out": look.choices.menu_left_out,
        "language": look.choices.language,
        "git": look.choices.git,
        "editor": look.choices.editor,
        "editor_everywhere": look.choices.editor_everywhere,
        "keys": look.choices.keys,
        "toolbar_items": toolbar_out(look.choices.toolbar_items.as_ref(), others.get("toolbar_items")),
        "filter_bar": look.choices.filter_bar,
        "folder_head": look.choices.folder_head,
        "material": look.choices.material.key(),
        "coloring": look.choices.coloring.write(),
        "themes": look.choices.themes.iter().map(Theme::write).collect::<Vec<_>>(),
        "section_order": look.choices.section_order,
        "aliases": look.choices.aliases.as_ref().map(|all| aliases_out(all)),
        "shelf": look.choices.shelf,
        "shelf_button": look.choices.shelf_button,
        "tab_actions": look.choices.tab_actions,
        "side_tabs": look.choices.side_tabs,
        "status_center": look.choices.status_center,
    });
    // Apart from the ones above, as the macro takes no more in one go.
    let newer = json!({
        "new_tab": look.choices.new_tab.key(),
        "new_tab_folder": look.choices.new_tab_folder,
        "two_panes": look.choices.two_panes,
        "panes_over": look.choices.panes_over,
        "pdf_tools": look.choices.pdf_tools,
        "quick_programs": look.choices.quick_programs,
        "quick_settings": look.choices.quick_settings,
        "quick_bookmarks": look.choices.quick_bookmarks,
        "quick_sums": look.choices.quick_sums,
        "own_index": look.choices.own_index,
        "own_index_kept": look.choices.own_index_kept,
        "same_desktop": look.choices.same_desktop,
        "dialog_keys": look.choices.dialog_keys.as_deref().unwrap_or_default(),
        "pin_groups": look.choices.pin_groups.iter().map(group_out).collect::<Vec<_>>(),
    });
    let mut all = others.clone();
    for ours in [ours, newer] {
        if let Value::Object(ours) = ours {
            all.extend(ours);
        }
    }
    format!("{:#}\n", Value::Object(all))
}

/// The name of the look in a file of exported settings.
pub(crate) const IN_EXPORT: &str = "gfiles";

/// Writes the look now into the data folder `folder` of another profile.
///
/// # Errors
///
/// When the file can't be written.
pub(crate) fn copy_to(folder: &Path, cx: &App) -> std::io::Result<()> {
    let text = text(&now(cx), &Map::new());
    persistence::write_atomic(&folder.join(FILE), text.as_bytes()).map_err(std::io::Error::other)
}

/// The look now, for such a file.
pub(crate) fn export(cx: &App) -> Value {
    serde_json::from_str(&text(&now(cx), &Map::new())).unwrap_or_default()
}

/// What someone arranges here, and a file that says nothing of it, or something else, leaves as it is when it is added.
const ARRANGED: [&str; 6] = [
    "toolbar_items",
    "section_order",
    "start_pages",
    "language",
    "editor",
    "pin_groups",
];

/// Whether `value` says nothing: the part was never changed where the file is from.
fn is_nothing(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Array(all) => all.is_empty(),
        Value::Object(all) => all.is_empty(),
        _ => false,
    }
}

/// Takes the look of such a file, in place of the one now or laid over it. What the person made here stays then.
pub(crate) fn import(given: &Value, replace: bool, cx: &mut App) {
    let Value::Object(given) = given else { return };
    let look = if replace {
        parse(Value::Object(given.clone()).to_string().as_bytes())
    } else {
        let now = now(cx);
        let mut all: Map<String, Value> = serde_json::from_str(&text(&now, &Map::new())).unwrap_or_default();
        for (key, value) in given {
            let has_own = ARRANGED.contains(&key.as_str()) && all.get(key).is_some_and(|own| !is_nothing(own));
            if !has_own && !is_nothing(value) {
                all.insert(key.clone(), value.clone());
            }
        }
        let mut look = parse(Value::Object(all).to_string().as_bytes());
        let came = parse(Value::Object(given.clone()).to_string().as_bytes()).choices;
        let own_aliases = aliases::now(cx);
        keep_own(&mut look.choices, came, &now.choices, own_aliases);
        look
    };
    change(&look, cx);
}

/// Puts together what the person has made, as `now` says, and what `came` from a file: themes, short names for folders and
/// keys. The person's own come first, and none of them changes.
fn keep_own(look: &mut Choices, came: Choices, now: &Choices, own_aliases: Vec<Alias>) {
    look.themes.clone_from(&now.themes);
    for mut theme in came.themes {
        let is_chosen = came.coloring == Coloring::Own(theme.name.clone());
        // One with these colors is there from an import before, maybe under another name.
        let same = look
            .themes
            .iter()
            .find(|one| (one.light, one.dark) == (theme.light, theme.dark));
        let there = same.map(|one| one.name.clone());
        let name = there.clone().unwrap_or_else(|| free_name(&theme.name, &look.themes));
        if is_chosen {
            look.coloring = Coloring::Own(name.clone());
        }
        if there.is_none() {
            theme.name = name;
            look.themes.push(theme);
        }
    }
    if let Some(came) = came.aliases {
        let mut aliases = own_aliases;
        for alias in came {
            if !aliases
                .iter()
                .any(|one| one.name.to_lowercase() == alias.name.to_lowercase())
            {
                aliases.push(alias);
            }
        }
        look.aliases = Some(aliases);
    }
    look.keys.clone_from(&now.keys);
    let held: BTreeSet<&String> = now.keys.values().flatten().collect();
    for (command, mut keys) in came.keys {
        let had = keys.len();
        keys.retain(|one| !held.contains(one));
        // One that lost all its keys to the person's own keeps its first ones instead.
        if had == 0 || !keys.is_empty() {
            look.keys.entry(command).or_insert(keys);
        }
    }
}

fn write(file: &Path, text: &str) {
    if let Err(error) = persistence::write_atomic(file, text.as_bytes()) {
        glint_core::crash::note(format_args!("{NAME} couldn't keep the window's look: {error}"));
    }
}
