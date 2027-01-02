//! What isn't as GFiles came, on a page of its own: each such setting with what it is and what it was, the way to it, and
//! the way back. GFiles' own rows are compared as they are drawn, so a new one is here by itself; Glint draws its
//! sections itself, so its settings are told by [`DRAWN`].

use super::find::Found;
use super::rows::{Act, Control, Row};
use super::{SettingsPage, SettingsTab};
use crate::choices::{self, Choices, Coloring, choices};
use crate::layout_menu::{row_size, set_row_size};
use crate::properties::parts::{RADIUS, card};
use fg_import::WindowLook;
use fg_theme::{FilesPalette, palette};
use glint_explorer::state;
use glint_kit::kit::prelude::*;
use glint_kit::theme::size;
use glint_kit::{i18n, t};
use glint_model::english;
use glint_model::format::{format_count, format_size};
use glint_model::grid::{TILE_SIZES, TileSize};
use glint_model::store::{Accent, Backdrop, FontSize, InterfaceSize, Settings, TextWeight, Theme};
use glint_model::wallpaper::{Every, Percent, Placing, Texture};
use glint_views::components::settings::cleanup::DEFAULT_SIZE;
use glint_views::components::settings::wallpaper::stays;
use glint_views::components::settings::widgets;
use glint_views::{clipboard, dialogs};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

/// The settings of a first start, which the shell knows. Without one they are the defaults.
pub struct First(pub fn() -> (Settings, WindowLook));

impl Global for First {}

fn first(cx: &App) -> (Settings, WindowLook) {
    cx.try_global::<First>()
        .map_or_else(Default::default, |first| first.0())
}

// What says a value takes the field as it is, whatever that is: the table hands it over by reference.

/// A setting that Glint draws.
struct Drawn {
    /// Its word in the settings file.
    saved: &'static str,
    page: SettingsPage,
    /// The name it is drawn with.
    label: &'static str,
    shows: fn(&Settings) -> SharedString,
    same: fn(&Settings, &Settings) -> bool,
    /// Gives the first settings what the second have.
    back: fn(&mut Settings, &Settings),
    /// Someone put it together: going back asks first.
    arranged: bool,
}

/// A [`Drawn`]: the word in the file, the page, the name, the field, and what says its value.
macro_rules! drawn {
    ($saved:literal, $page:ident, $label:expr, $($field:ident).+, $shows:expr) => {
        Drawn {
            saved: $saved,
            page: SettingsPage::$page,
            label: $label,
            shows: |settings| $shows(&settings.$($field).+),
            same: |one, other| one.$($field).+ == other.$($field).+,
            back: |settings, first| settings.$($field).+.clone_from(&first.$($field).+),
            arranged: false,
        }
    };
}

/// A [`Drawn`] for a list that someone puts together. How many there are is all that is said of it.
macro_rules! arranged {
    ($saved:literal, $page:ident, $label:expr, $($field:ident).+) => {
        Drawn {
            shows: |settings| many(settings.$($field).+.len()),
            arranged: true,
            ..drawn!($saved, $page, $label, $($field).+, |_| SharedString::default())
        }
    };
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "the table hands over a field")]
fn on(on: &bool) -> SharedString {
    if *on { t!("On") } else { t!("Off") }
}

fn percent(percent: impl Into<u16>) -> SharedString {
    t!("{n}%", n = percent.into())
}

fn many(count: usize) -> SharedString {
    if count == 0 {
        t!("None")
    } else {
        format_count(count).into()
    }
}

#[expect(clippy::ref_option, reason = "the table hands over a field")]
fn limit(limit: &Option<u64>) -> SharedString {
    limit.map_or_else(
        || t!("None"),
        |most| format_count(usize::try_from(most).unwrap_or(usize::MAX)).into(),
    )
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "the table hands over a field")]
fn share(of: &Percent) -> SharedString {
    percent(u8::from(*of))
}

#[expect(clippy::ptr_arg, reason = "the table hands over a field")]
fn font(name: &String) -> SharedString {
    if name.is_empty() {
        t!("{app}'s own", app = glint_model::i18n::app_name())
    } else {
        isolate(name.clone())
    }
}

/// Glint's settings that a page draws. Paths and names of the person's own are never said, only that there are some.
static DRAWN: &[Drawn] = &[
    drawn!(
        "theme",
        Appearance,
        english!("Theme"),
        theme,
        |theme: &Theme| match theme {
            Theme::System => t!("System"),
            Theme::Light => t!("Light"),
            Theme::Dark => t!("Dark"),
        }
    ),
    drawn!(
        "backdrop",
        Appearance,
        english!("Backdrop"),
        backdrop,
        |backdrop: &Backdrop| match backdrop {
            Backdrop::Mica => t!("Mica"),
            Backdrop::Solid => t!("Solid"),
        }
    ),
    drawn!(
        "accent",
        Appearance,
        english!("Accent color"),
        accent,
        |accent: &Accent| {
            match accent {
                Accent::Glint => t!("Glint"),
                Accent::Windows => t!("Windows"),
            }
        }
    ),
    drawn!(
        "interfaceSize",
        Appearance,
        english!("Interface size"),
        interface_size,
        |size: &InterfaceSize| { percent(size.percent()) }
    ),
    drawn!("haptics", Appearance, english!("Touchpad haptics"), app.haptics, on),
    drawn!("font", Appearance, english!("Font"), font, font),
    drawn!(
        "fontSize",
        Appearance,
        english!("Text size"),
        font_size,
        |size: &FontSize| match size {
            FontSize::Small => t!("Small"),
            FontSize::Medium => t!("Medium"),
            FontSize::Large => t!("Large"),
            FontSize::ExtraLarge => t!("Extra large"),
        }
    ),
    drawn!(
        "textWeight",
        Appearance,
        english!("Text weight"),
        text_weight,
        |weight: &TextWeight| match weight {
            TextWeight::Regular => t!("Regular"),
            TextWeight::Semibold => t!("Semibold"),
            TextWeight::Bold => t!("Bold"),
        }
    ),
    drawn!("codeFont", Appearance, english!("Font for code"), code_font, font),
    drawn!(
        "showLineNumbers",
        Appearance,
        english!("Line numbers in preview"),
        text_search.show_line_numbers,
        on
    ),
    drawn!(
        "wallpaper.on",
        Appearance,
        english!("Show a wallpaper"),
        wallpaper.on,
        on
    ),
    arranged!(
        "wallpaper.pictures",
        Appearance,
        english!("Pictures"),
        wallpaper.pictures
    ),
    drawn!(
        "wallpaper.every",
        Appearance,
        english!("Change the picture every"),
        wallpaper.every,
        |every: &Every| { stays(*every) }
    ),
    drawn!(
        "wallpaper.shuffle",
        Appearance,
        english!("Shuffle"),
        wallpaper.shuffle,
        on
    ),
    drawn!(
        "wallpaper.placing",
        Appearance,
        english!("Picture fit"),
        wallpaper.placing,
        |placing: &Placing| { i18n::translate(placing.name()) }
    ),
    drawn!(
        "wallpaper.animate",
        Appearance,
        english!("Play animations"),
        wallpaper.animate,
        on
    ),
    drawn!(
        "wallpaper.opacity",
        Appearance,
        english!("Opacity"),
        wallpaper.look.opacity,
        share
    ),
    drawn!("wallpaper.dim", Appearance, english!("Dim"), wallpaper.look.dim, share),
    drawn!(
        "wallpaper.readable",
        Appearance,
        english!("Keep text readable"),
        wallpaper.look.readable,
        on
    ),
    drawn!(
        "wallpaper.blur",
        Appearance,
        english!("Blur"),
        wallpaper.look.blur,
        share
    ),
    drawn!(
        "wallpaper.gray",
        Appearance,
        english!("Black and white"),
        wallpaper.look.gray,
        on
    ),
    drawn!(
        "wallpaper.tint",
        Appearance,
        english!("Accent tint"),
        wallpaper.look.tint,
        share
    ),
    drawn!(
        "wallpaper.vignette",
        Appearance,
        english!("Faded edges"),
        wallpaper.look.vignette,
        share
    ),
    drawn!(
        "wallpaper.grain",
        Appearance,
        english!("Film grain"),
        wallpaper.look.grain,
        share
    ),
    drawn!(
        "wallpaper.texture",
        Appearance,
        english!("Texture"),
        wallpaper.look.texture,
        |texture: &Texture| { i18n::translate(texture.name()) }
    ),
    drawn!(
        "wallpaper.textureStrength",
        Appearance,
        english!("Texture strength"),
        wallpaper.look.texture_strength,
        share
    ),
    drawn!(
        "wallpaper.frost",
        Appearance,
        english!("Frosted panes"),
        wallpaper.look.frost,
        on
    ),
    drawn!(
        "wallpaper.cover",
        Appearance,
        english!("Pane opacity"),
        wallpaper.look.cover,
        share
    ),
    drawn!(
        "tileSize",
        Layout,
        english!("Tile size in the grid"),
        tile_size,
        |size: &TileSize| {
            let tile = TILE_SIZES.iter().find(|tile| tile.size == *size);
            tile.map(|tile| i18n::translate(tile.label)).unwrap_or_default()
        }
    ),
    drawn!(
        "folderPictures",
        Layout,
        english!("Pictures on folders"),
        grid.folder_pictures,
        on
    ),
    drawn!("tileNames", Layout, english!("Names in the grid"), grid.names, on),
    drawn!(
        "quickLookPlays",
        Layout,
        english!("Play music and videos with Space"),
        quick_look.plays,
        on
    ),
    arranged!("galleryFolders", Folders, english!("Gallery folders"), gallery_folders),
    drawn!(
        "copyQueue",
        Folders,
        english!("Copy and move with Glint's queue"),
        file_ops.copy_queue,
        on
    ),
    drawn!(
        "fastMoves",
        Folders,
        english!("Copy and move faster"),
        transfers.fast,
        on
    ),
    drawn!(
        "verifyCopies",
        Folders,
        english!("Check each copy the queue makes"),
        file_ops.verify_copies,
        on
    ),
    drawn!(
        "copyLimit",
        Folders,
        english!("Speed limit"),
        transfers.limit,
        |limit: &u32| match limit {
            0 => t!("No limit"),
            speed => t!("{n} MB/s", n = speed),
        }
    ),
    drawn!(
        "confirmDelete",
        Folders,
        english!("Ask before moving to the Recycle Bin"),
        file_ops.confirm_delete,
        on
    ),
    arranged!("quickRenames", Folders, english!("Quick renames"), quick_renames),
    arranged!("quickFolders", Folders, english!("Quick folders"), quick_folders),
    drawn!(
        "cleanup.confirmBeforeRecycle",
        Folders,
        english!("Ask before moving to the Recycle Bin"),
        cleanup.confirm_before_recycle,
        on
    ),
    drawn!(
        "cleanup.prefetch",
        Folders,
        english!("Look at the other kinds ahead"),
        cleanup.prefetch,
        on
    ),
    drawn!(
        "cleanup.bigAtLeast",
        Folders,
        english!("At least"),
        cleanup.big_at_least,
        |size: &Option<u64>| { SharedString::from(format_size(size.unwrap_or(DEFAULT_SIZE))) }
    ),
    arranged!("cleanup.keep", Folders, english!("Clean up"), cleanup.keep),
    drawn!(
        "saveSearchHistory",
        General,
        english!("Save search history"),
        text_search.save_search_history,
        on
    ),
    drawn!(
        "maxHistoryItems",
        General,
        english!("Keep up to"),
        max_history_items,
        |most: &u32| { limit(&Some(u64::from(*most))) }
    ),
    drawn!(
        "findMaxResults",
        Search,
        english!("Result limit"),
        find_max_results,
        limit
    ),
    drawn!("maxResults", Search, english!("Line limit"), max_results, limit),
    drawn!(
        "findRespectIgnore",
        Search,
        english!("Skip what .gitignore lists"),
        find_respect_ignore,
        on
    ),
    drawn!(
        "askEverything",
        Search,
        english!("Search with Everything"),
        instant.everything,
        on
    ),
    drawn!(
        "editorPath",
        Search,
        english!("Open files with"),
        editor_path,
        |path: &PathBuf| {
            if path.as_os_str().is_empty() {
                t!("None")
            } else {
                t!("A program of your own")
            }
        }
    ),
    arranged!(
        "findExclusions",
        Search,
        english!("Skipped by name searches"),
        find_exclusions
    ),
    arranged!("exclusions", Search, english!("Skipped by text searches"), exclusions),
    arranged!("customCommands", Actions, english!("Right-click menu"), custom_commands),
    arranged!("labels", Tags, english!("Labels"), labels),
    drawn!(
        "keepInTray",
        Advanced,
        english!("Keep running in the tray"),
        startup.keep_in_tray,
        on
    ),
    drawn!(
        "hideTrayIcon",
        Advanced,
        english!("Hide the tray icon"),
        tray.hide_icon,
        on
    ),
    drawn!(
        "startWithWindows",
        Advanced,
        english!("Start with Windows"),
        startup.start_with_windows,
        on
    ),
    drawn!(
        "fileDialogs.on",
        Advanced,
        english!("Use Glint in Open and Save dialogs"),
        file_dialogs.on,
        on
    ),
    arranged!(
        "fileDialogs.leftToWindows",
        Advanced,
        english!("Programs that keep Windows' dialogs"),
        file_dialogs.left_to_windows
    ),
];

/// The section of the setting `saved`, whose name says too little alone.
fn section_of(saved: &str) -> Option<&'static str> {
    match saved {
        "wallpaper.on" | "cleanup.keep" => None,
        "maxHistoryItems" => Some(english!("Search history")),
        _ if saved.starts_with("wallpaper.") => Some(english!("Wallpaper")),
        _ if saved.starts_with("cleanup.") => Some(english!("Clean up")),
        _ => None,
    }
}

/// The rows that say something of the PC, which no settings of a first start change: they are off then.
const OFF_AT_FIRST: [&str; 2] = ["win-e", "in-terminal"];

/// What someone puts together in GFiles without a row that says it: its page, its name, whether it isn't as it was, and
/// the way back.
type Own = (
    SettingsPage,
    &'static str,
    fn(&Choices, &Choices) -> bool,
    fn(&mut Choices),
);

static OWN: &[Own] = &[
    (
        SettingsPage::Actions,
        english!("Commands"),
        |now, first| now.keys != first.keys,
        |choices| choices.keys.clear(),
    ),
    (
        SettingsPage::Actions,
        english!("Toolbar"),
        |now, first| now.toolbar_items != first.toolbar_items,
        |choices| choices.toolbar_items = None,
    ),
    (
        SettingsPage::General,
        english!("Sections of the sidebar"),
        |now, first| now.section_order != first.section_order,
        |choices| choices.section_order.clear(),
    ),
    (
        SettingsPage::Folders,
        english!("Folder aliases"),
        |now, first| now.aliases != first.aliases,
        |choices| choices.aliases = None,
    ),
];

/// A setting that isn't as it came.
pub(super) struct Changed {
    /// The word for it in the ids of its elements.
    key: String,
    /// Where it is, and its name.
    pub(super) found: Found,
    pub(super) now: SharedString,
    pub(super) was: SharedString,
    /// What it is now is a name the person gave.
    own_name: bool,
    /// Going back takes away what someone put together.
    arranged: bool,
    back: Act<()>,
}

/// What `row` says it is set to. None for what only does something.
fn says(row: &Row) -> Option<SharedString> {
    match row.control.as_ref()? {
        Control::Switch { on: now, .. } => Some(on(now)),
        // Something there is no name for, such as an editor that isn't installed.
        Control::Choice(picks) | Control::Menu { picks, .. } => {
            let pick = picks.iter().find(|pick| pick.chosen);
            Some(pick.map_or_else(|| t!("Changed"), |pick| pick.name.clone()))
        }
        Control::Button { .. } => None,
    }
}

/// What the first `row` was set to, and what sets it to that again.
fn value(row: &Row) -> Option<(SharedString, Act<()>)> {
    match row.control.as_ref()? {
        Control::Switch { on: now, set } => {
            let now = *now && !OFF_AT_FIRST.contains(&row.key.as_str());
            let set = set.clone();
            Some((on(&now), Rc::new(move |(), window, cx| set(now, window, cx))))
        }
        Control::Choice(picks) | Control::Menu { picks, .. } => {
            let pick = picks.iter().find(|pick| pick.chosen)?;
            Some((pick.name.clone(), pick.choose.clone()))
        }
        Control::Button { .. } => None,
    }
}

/// GFiles' own rows as they are before anyone chose anything. The settings are those for as long as it takes to ask.
pub(super) fn first_rows(cx: &mut App) -> Vec<Row> {
    let (settings, look) = first(cx);
    let size = row_size(cx);
    let own_settings = state::replace(cx, settings);
    let mut all_shown = look.choices.clone();
    let own_choices = choices::replace(cx, look.choices);
    set_row_size(cx, look.row_size);
    let all = |cx: &App| SettingsPage::ALL.into_iter().flat_map(|page| page.rows(cx)).collect();
    let mut rows: Vec<Row> = all(cx);
    // A row that is only there with another one on. The first of a key counts.
    all_shown.own_index = true;
    choices::replace(cx, all_shown);
    rows.extend(all(cx));
    set_row_size(cx, size);
    choices::replace(cx, own_choices);
    state::replace(cx, own_settings);
    rows
}

/// What isn't as `first_rows` and the first settings say, page by page.
pub(super) fn changed(first_rows: &[Row], cx: &App) -> Vec<Changed> {
    let mut firsts: HashMap<&str, &Row> = HashMap::new();
    for row in first_rows
        .iter()
        .flat_map(|row| std::iter::once(row).chain(&row.inside))
    {
        firsts.entry(&row.key).or_insert(row);
    }
    let settings = state::settings(cx);
    let (first_settings, first_look) = first(cx);
    let own_colors = matches!(choices(cx).coloring, Coloring::Own(_));
    let mut all = Vec::new();
    for page in SettingsPage::ALL {
        for card in page.rows(cx) {
            let mut look_at = |row: &Row, over: Option<&Row>| {
                let was = firsts.get(row.key.as_str()).and_then(|first| value(first));
                let (Some(now), Some((was, back))) = (says(row), was) else {
                    return;
                };
                if now != was {
                    all.push(Changed {
                        key: format!("row-{}", row.key),
                        found: Found::of_row(page, row, over),
                        now,
                        was,
                        own_name: own_colors && row.key == "coloring",
                        arranged: false,
                        back,
                    });
                }
            };
            look_at(&card, None);
            for row in &card.inside {
                look_at(row, Some(&card));
            }
        }
        for drawn in DRAWN.iter().filter(|drawn| drawn.page == page) {
            if (drawn.same)(settings, &first_settings) {
                continue;
            }
            let back = drawn.back;
            all.push(Changed {
                key: drawn.saved.to_owned(),
                found: Found::drawn(page, drawn.label).within(section_of(drawn.saved)),
                now: (drawn.shows)(settings),
                was: (drawn.shows)(&first_settings),
                own_name: false,
                arranged: drawn.arranged,
                back: Rc::new(move |(), _, cx| {
                    let (first, _) = first(cx);
                    state::update(cx, |settings| back(settings, &first));
                }),
            });
        }
        for (_, label, differs, back) in OWN.iter().filter(|(on, ..)| *on == page) {
            if differs(choices(cx), &first_look.choices) {
                let back = *back;
                all.push(Changed {
                    key: format!("own-{label}"),
                    found: Found::drawn(page, label),
                    now: t!("Changed"),
                    was: t!("Usual"),
                    own_name: false,
                    arranged: true,
                    back: Rc::new(move |(), _, cx| choices::change(cx, back)),
                });
            }
        }
    }
    all
}

impl Changed {
    /// Its name, with the card it is on.
    fn name(&self) -> String {
        match &self.found.within {
            Some(card) => format!("{card} › {}", self.found.label),
            None => self.found.label.to_string(),
        }
    }

    /// Sets it back, once that is wanted where it takes something away. The keyboard goes `to` the top of the page, as the
    /// button it was on is gone then.
    fn go_back(&self, to: FocusHandle, window: &mut Window, cx: &mut App) {
        let back = self.back.clone();
        if !self.arranged {
            back((), window, cx);
            window.focus(&to, cx);
            return;
        }
        dialogs::confirm(
            window,
            cx,
            t!("Reset"),
            t!(
                "Set “{setting}” back to how it came? What you put together there is gone then.",
                setting = self.name()
            ),
            t!("Reset"),
            dialogs::Question::Plain,
            move |window, cx| {
                back((), window, cx);
                let to = to.clone();
                // The dialog gives the keyboard back first.
                window.defer(cx, move |window, cx| window.focus(&to, cx));
            },
        );
    }
}

/// `all` as text for a report: a line for each, by its page. The names someone gave aren't in it.
fn text(all: &[Changed]) -> String {
    let line = |one: &Changed| {
        let now = if one.own_name {
            t!("one of my own")
        } else {
            one.now.clone()
        };
        let place = format!("{} › {}", one.found.page.name(), one.name());
        let says = t!(
            "{setting}: {now} (originally {before})",
            setting = place,
            now = now,
            before = one.was
        );
        format!("- {says}\n")
    };
    all.iter().map(line).collect()
}

impl SettingsTab {
    /// The keys of what is changed.
    #[cfg(test)]
    pub(crate) fn changed_keys(&self, cx: &App) -> Vec<String> {
        changed(&self.first_rows, cx).into_iter().map(|one| one.key).collect()
    }

    /// The page.
    pub(super) fn all_changed(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let p = palette(cx);
        let all = changed(&self.first_rows, cx);
        if all.is_empty() {
            let nothing = t!("Every setting is as it came");
            return vec![
                div()
                    .id("fg-settings-nothing-changed")
                    .track_focus(&self.top)
                    .role(Role::Status)
                    .aria_label(nothing.clone())
                    .test_support()
                    .py(px(40.))
                    .text_center()
                    .text_color(p.text_secondary)
                    .child(nothing)
                    .into_any_element(),
            ];
        }
        let report = text(&all);
        let copy = Button::new("fg-settings-changed-copy")
            .outline()
            .icon(IconName::Copy)
            .label(t!("Copy as text"))
            .on_click(move |_, window, cx| {
                let said = match clipboard::copy_text(cx, report.clone()) {
                    Ok(()) => Notification::success(t!("Copied")),
                    Err(_) => clipboard::not_copied(t!("Couldn't copy the text")),
                };
                window.push_notification(said, cx);
            });
        let about = t!(
            "What isn't as it came, with the way to it and the way back. The text for a report has no paths and no names of yours in it."
        );
        let head = row_start()
            .id("fg-settings-changed-head")
            .role(Role::Group)
            .aria_label(about.clone())
            .test_support()
            .track_focus(&self.top)
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(16.))
            .pb(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(200.))
                    .text_start()
                    .text_size(size::XS)
                    .text_color(p.text_secondary)
                    .child(about),
            )
            .child(copy);
        std::iter::once(head.into_any_element())
            .chain(all.into_iter().map(|one| self.changed_row(one, &p, cx)))
            .collect()
    }

    /// One of them: a press on its words goes there, the button sets it back.
    fn changed_row(&self, one: Changed, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let name = SharedString::from(one.name());
        let says = t!("{now}, originally {before}", now = one.now, before = one.was);
        let (hover, ring) = (p.control_secondary, p.accent);
        let found = one.found.clone();
        let words = row_start()
            .id(widgets::id(&["fg-settings-changed", &one.key]))
            .role(Role::Button)
            .aria_label(SharedString::from(format!("{name}: {says}")))
            .test_support()
            .tab_index(0)
            .flex_1()
            .min_w_0()
            .min_h(px(56.))
            .items_center()
            .gap(px(16.))
            .px(px(16.))
            .py(px(8.))
            .rounded(RADIUS)
            .border_1()
            .border_color(transparent_black())
            .hover(move |style| style.bg(hover))
            .focus_visible(move |style| style.border_color(ring))
            .child(icon(one.found.page.sign()).size(px(18.)).flex_none())
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .text_start()
                    .child(name.clone())
                    .child(div().text_size(size::XS).text_color(p.text_secondary).child(says)),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.open_found(&found, window, cx)));
        let top = self.top.clone();
        let back = Button::new(widgets::id(&["fg-settings-changed-back", &one.key]))
            .ghost()
            .icon(IconName::RotateCcw)
            .label(t!("Reset"))
            .accessibility_label(SharedString::from(format!("{}: {name}", t!("Reset"))))
            .on_click(move |press: &ClickEvent, window, cx| {
                // The next one is under the pointer as soon as this one has gone.
                if press.click_count() < 2 {
                    one.go_back(top.clone(), window, cx);
                }
            });
        card(p)
            .flex()
            .flex_row()
            .items_center()
            .pe(2.)
            .child(words)
            .child(back)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::super::find::page_of;
    use super::*;
    use glint_views::components::settings::pages;

    /// The settings that a row of GFiles' own says, which are compared as rows.
    const IN_ROWS: &[&str] = &[
        "startFolder",
        "restoreTabs",
        "showHidden",
        "foldersFirst",
        "filesFirst",
        "groupBy",
        "groupUnit",
        "groupDesc",
        "fitColumns",
        "keepColumns",
        "showPreviewPane",
        "perFolderViews",
        "listColumns",
        "listThumbnails",
        "listStripes",
        "sort",
        "quickShortcut",
        "showReadme",
        "windowsPreviewers",
        "textsEdited",
    ];
    /// Those that no page here has: what is dragged, folded or set where it is used, and what belongs to Glint's own
    /// sidebar and updates.
    const NOWHERE: &[&str] = &[
        "sortThen",
        "columns",
        "previewWidth",
        "previewPlace",
        "previewHeight",
        "dualSplit",
        "readmeOpen",
        "previewDetailsOpen",
        "previewLabelsOpen",
        "compareSubfolders",
        "compareContents",
        "growthDays",
        "panePaths",
        "folderTree",
        "treeFollows",
        "sidebarTiles",
        "sidebarFolded",
        "sidebarHidden",
        "sidebarOrder",
        "autoUpdate",
        "followXyplorer",
        "cleanup.lastKind",
    ];

    /// The words that `source` reads the settings `name` by.
    fn saved(source: &str, name: &str) -> Vec<String> {
        let start = format!("lenient_deserialize!({name} {{");
        let (_, fields) = source.split_once(&start).expect("the settings are read by a list");
        let (fields, _) = fields.split_once("});").expect("the list ends");
        let word = |line: &str| Some(line.trim().strip_prefix('"')?.split_once('"')?.0.to_string());
        fields.lines().filter_map(word).collect()
    }

    #[test]
    fn every_setting_of_glints_is_compared_or_left_out_for_a_reason() {
        let settings = include_str!("../../../glint-model/src/store/settings.rs");
        let wallpaper = include_str!("../../../glint-model/src/wallpaper.rs");
        let mut all = Vec::new();
        for word in saved(settings, "Settings") {
            match word.as_str() {
                "fileDialogs" => all.extend(["on", "leftToWindows"].map(|word| format!("fileDialogs.{word}"))),
                "wallpaper" => {
                    let inside = saved(wallpaper, "WallpaperSettings");
                    all.extend(inside.iter().map(|word| format!("wallpaper.{word}")));
                }
                "cleanup" => {
                    let inside = saved(settings, "CleanupSettings");
                    all.extend(inside.iter().map(|word| format!("cleanup.{word}")));
                }
                _ => all.push(word),
            }
        }
        assert!(all.len() > 80, "the lists were read: {all:?}");
        for word in &all {
            let drawn = DRAWN.iter().filter(|drawn| drawn.saved == word).count();
            let others = IN_ROWS.iter().chain(NOWHERE).filter(|other| *other == word).count();
            assert_eq!(drawn + others, 1, "{word}");
        }
        for drawn in DRAWN {
            assert!(
                all.iter().any(|word| word == drawn.saved),
                "{} is no setting",
                drawn.saved
            );
        }
    }

    /// What GFiles keeps beyond Glint's settings and no row or [`OWN`] says: what is shown or put together where it is
    /// used, what comes with another one, and what is a part of a row that is here.
    const NOT_HERE: &[&str] = &[
        "filter_bar",
        "shelf",
        "themes",
        "pin_groups",
        "start_pages",
        "new_tab_folder",
        "habits",
    ];

    #[test]
    fn every_choice_is_on_the_page_or_left_out_for_a_reason() {
        let source = include_str!("../../../fg-import/src/settings.rs");
        let (_, fields) = source.split_once("pub struct Choices {").expect("the choices");
        let (fields, _) = fields.split_once("\n}").expect("their end");
        let word = |line: &str| Some(line.trim().strip_prefix("pub ")?.split_once(':')?.0.to_string());
        let fields: Vec<String> = fields.lines().filter_map(word).collect();
        assert!(fields.len() > 30, "they were read: {fields:?}");
        // Every page reads its rows from the choices by these names.
        let rows = concat!(
            include_str!("general.rs"),
            include_str!("appearance.rs"),
            include_str!("layout.rs"),
            include_str!("folders.rs"),
            include_str!("commands.rs"),
            include_str!("dev_tools.rs"),
            include_str!("search.rs"),
            include_str!("mod.rs"),
            include_str!("advanced.rs"),
            include_str!("../quick_keys.rs"),
        );
        let own = include_str!("changed.rs");
        let (_, own) = own.split_once("static OWN").expect("what is put together");
        let (own, _) = own.split_once("];").expect("its end");
        for field in fields {
            let is_said = rows.contains(&format!(".{field}")) || own.contains(&format!(".{field}"));
            assert!(is_said || NOT_HERE.contains(&field.as_str()), "{field}");
        }
    }

    #[test]
    fn what_glint_draws_is_on_the_page_that_the_search_opens() {
        for drawn in DRAWN {
            let pages: Vec<_> = pages::SEARCH
                .iter()
                .filter(|entry| entry.label == drawn.label)
                .map(|entry| page_of(entry).expect(drawn.label))
                .collect();
            assert!(pages.is_empty() || pages.contains(&drawn.page), "{}", drawn.label);
        }
    }
}
