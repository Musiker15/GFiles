//! The search over all settings, GFiles' own and Glint's: by the name a setting has on screen, by its English one, and by
//! other words people use for it. What is found opens its page at its row, which stays marked for a moment.

use super::rows::{Row, mark_of};
use super::{SettingsPage, SettingsTab};
use crate::properties::parts::{RADIUS, card};
use fg_theme::{FilesPalette, palette};
use glint_kit::kit::prelude::*;
use glint_kit::theme::{motion, size};
use glint_kit::{i18n, t};
use glint_model::english;
use glint_model::i18n::Language;
use glint_views::components::settings::pages::{self, Entry, Page};
use glint_views::components::settings::widgets;
use std::time::{Duration, Instant};

/// How long the row that was found stays marked, and how long the mark takes to go out at the end of that.
const MARKED_FOR: Duration = Duration::from_millis(2600);
const FADES: Duration = motion::SLOW;

/// The English names of GFiles' own rows with other words for them, by the rows' keys.
const WORDS: &[(&str, &str)] = &[
    (
        "language",
        "language translation sprache idioma język язык dil اللغة 语言 german english",
    ),
    ("language-restart", "speaks it after a restart language gfiles now"),
    (
        "start",
        "on startup launch begin session restore reopen tabs last pages home",
    ),
    ("start-add", "each opens in a tab add page startup"),
    ("start-folder", "the first tab shows startup folder home recent last"),
    ("widgets", "widgets home page cards"),
    ("widget-quick-access", "quick access widget favorites pinned"),
    ("widget-drives", "drives widget disks volumes"),
    ("widget-network", "network widget shares nas"),
    ("widget-tags", "tags widget labels"),
    ("widget-recent", "recent files widget history"),
    ("sections", "sidebar sections navigation pane"),
    ("section-pinned", "pinned sidebar favorites quick access"),
    ("section-library", "libraries sidebar"),
    ("section-drives", "drives sidebar disks volumes"),
    ("section-cloud", "cloud drives sidebar onedrive dropbox google proton"),
    ("section-network", "network sidebar shares nas"),
    ("section-wsl", "wsl sidebar linux"),
    ("section-tags", "tags sidebar labels"),
    ("section-searches", "saved searches sidebar find"),
    (
        "same-desktop",
        "open folders on the desktop i am on virtual desktops task view window other program explorer",
    ),
    (
        "dialog-keys",
        "bring open and save dialogs to my folder keys shortcut ctrl+g listary quick switch jump save as",
    ),
    (
        "folder-head",
        "show what is in the folder over the list head header title filter kinds chips",
    ),
    (
        "context-menu",
        "customize the context menu right-click right click entries hide items",
    ),
    (
        "pdf-tools",
        "pdf tools combine merge join split pages rotate smaller compress shrink password lock encrypt",
    ),
    ("menu-copy-path", "copy path context menu right-click"),
    ("menu-pin", "pin to sidebar context menu right-click unpin"),
    ("menu-marks", "marks context menu right-click labels tags comments"),
    ("menu-new-tab", "open in new tab context menu right-click"),
    (
        "menu-other-pane",
        "open in the other pane context menu right-click side by side split",
    ),
    (
        "menu-terminal",
        "open in terminal context menu right-click powershell command prompt",
    ),
    ("menu-copy-to", "move or copy to context menu right-click send to"),
    ("menu-compress", "compress to context menu right-click zip archive 7z"),
    ("menu-new-window", "open in new window context menu right-click"),
    (
        "menu-create-shortcut",
        "create shortcut context menu right-click link lnk",
    ),
    (
        "menu-folder-with-selection",
        "create folder with selection context menu right-click",
    ),
    ("menu-duplicate", "duplicate context menu right-click copy beside"),
    ("menu-pin-to-start", "pin to start context menu right-click"),
    ("menu-flatten", "flatten folder context menu right-click subfolders"),
    (
        "menu-create-stream",
        "create alternate data stream context menu right-click ads ntfs",
    ),
    (
        "menu-convert",
        "convert context menu right-click picture sound video document pdf jpg mp3 mp4",
    ),
    (
        "menu-protect",
        "protect with a password context menu right-click encrypt lock folder",
    ),
    (
        "menu-packages",
        "install, repair and uninstall packages context menu right-click msi setup program",
    ),
    (
        "menu-rules",
        "rules context menu right-click folder tidy sort automatically",
    ),
    ("toolbar", "show toolbar command bar buttons hide"),
    ("status-bar", "show status bar bottom items count hide"),
    ("tabs", "tabs at the top side left right vertical column title bar tree"),
    (
        "tab-actions",
        "show the button for tab actions title bar panes window menu hide",
    ),
    (
        "material",
        "backdrop material mica alt acrylic thin transparent blur desktop",
    ),
    ("coloring", "colors of the window theme background color tint preset"),
    ("themes", "make themes of your own, or take them from a file new colors"),
    ("aliases", "folder aliases short names address bar at @"),
    (
        "alias-add",
        "type @ and the name in the address bar to go to the folder add alias restore defaults",
    ),
    ("shelf-button", "show the button for the shelf pane basket"),
    (
        "status-center",
        "button for running operations status center copy progress always",
    ),
    (
        "win-e",
        "win+e opens gfiles even when it isn't running windows key helper explorer",
    ),
    (
        "in-terminal",
        "use gfiles in the terminal command line cli powershell cmd console path environment script",
    ),
    (
        "new-tab-opens",
        "new tabs open page folder location default home this pc same custom path plus ctrl t",
    ),
    (
        "tabs-by-use",
        "ctrl+tab goes to the tab used last switch recently order cycle mru",
    ),
    (
        "recycle-extracted",
        "move an archive to the recycle bin after extracting it extract unpack zip 7z rar delete tidy",
    ),
    ("slow-click", "rename with a second click on the name slow f2 single"),
    ("two-panes", "two panes in new tabs dual pane split second always"),
    ("panes-over", "second pane beside under horizontal vertical arrangement"),
    (
        "one-layout",
        "sync layout and sorting preferences across folders each own view same per folder",
    ),
    (
        "first-layout",
        "default layout adaptive automatic new folders view details list cards grid columns",
    ),
    (
        "adaptive-photos",
        "show pictures and videos as photos in the adaptive layout gallery images wall thumbnails",
    ),
    ("sort", "sort by order name date size type"),
    ("descending", "sort in descending order reverse ascending"),
    (
        "folders",
        "order of files and folders first last together mixed sort priority top",
    ),
    ("group", "group by groups headers"),
    (
        "group-order",
        "order of the groups descending ascending reverse turn direction newest oldest first",
    ),
    ("date-groups", "group dates by year month day unit"),
    ("columns", "columns details headers"),
    ("column-modified", "modified date column changed"),
    ("column-taken", "taken date column photo exif"),
    ("column-type", "type column kind extension"),
    ("column-dimensions", "dimensions column resolution pixels width height"),
    ("column-duration", "duration column length video music"),
    ("column-artist", "artist column music"),
    ("column-album", "album column music"),
    ("column-label", "label column color"),
    ("column-tags", "tags column"),
    ("column-comment", "comment column note"),
    ("column-size", "size column bytes"),
    ("column-created", "date created column made new"),
    ("column-path", "path column folder location"),
    ("column-sync", "status column sync cloud onedrive"),
    (
        "fit-columns",
        "fit the columns to what is in them content auto width automatic resize",
    ),
    (
        "keep-columns",
        "keep all columns scroll sideways horizontal width narrow more hidden",
    ),
    ("row-height", "row height compact small medium large density spacing"),
    ("info-pane", "show the info pane preview details panel side"),
    (
        "windows-previewers",
        "use windows' previewers preview handlers office documents fonts",
    ),
    (
        "preview-edits-text",
        "edit text files in the preview change write save editor notepad txt code quick look",
    ),
    ("hidden", "show hidden items files system"),
    (
        "system-files",
        "show protected system files operating hidden desktop.ini",
    ),
    (
        "dot-files",
        "show files starting with a dot dotfiles hidden gitignore config",
    ),
    ("warn-extension", "show warning when changing file extensions rename"),
    (
        "mark-names",
        "show the names of labels and tags after the item's name color same",
    ),
    ("sizes", "size format kb kib mb binary decimal units bytes"),
    ("dates", "date format time today relative ago iso universal"),
    ("quick-search", "quick search shortcut keys hotkey global from anywhere"),
    ("quick-finds", "quick search also finds results groups launcher"),
    ("quick-programs", "programs apps start menu launch run quick search"),
    (
        "quick-settings",
        "windows settings control panel tasks pages quick search",
    ),
    (
        "quick-bookmarks",
        "bookmarks favorites browser edge chrome firefox brave vivaldi quick search",
    ),
    (
        "quick-sums",
        "sums calculator calculate math units convert quick search",
    ),
    (
        "own-index",
        "read the drives while gfiles runs portable instant search index service administrator folder sizes",
    ),
    (
        "own-index-kept",
        "keep the index for the next start portable instant search drives stick",
    ),
    ("one-click", "open items with a single click one mouse double"),
    ("click-files", "files open with a single click one mouse double"),
    ("click-folders", "folders open with a single click one mouse double"),
    (
        "check-boxes",
        "show check boxes when selecting items checkbox checkboxes tick selection",
    ),
    (
        "hover-selects",
        "select files and folders when hovering over them pointer mouse rest",
    ),
    (
        "blank-goes-up",
        "double-click a blank space to go up one folder double click empty parent directory",
    ),
    ("folders-in-new-tab", "open folders in a new tab"),
    (
        "follow-new-tab",
        "always switch to a newly opened tab focus front background",
    ),
    (
        "select-left-folder",
        "select the previous folder when going up scroll parent back",
    ),
    ("git", "show git in repositories version branch commit github gitlab"),
    (
        "editor",
        "code editor for folders ide visual studio code vscode cursor zed",
    ),
    ("editor-places", "show the button for the code editor ide status bar"),
    ("count", "item count format files folders status bar number"),
    ("extensions", "show extensions for known file types name endings suffix"),
    ("thumbnails", "thumbnails in the list pictures videos previews icons"),
    ("stripes", "stripes in the list zebra alternate rows shade"),
    ("readme", "a folder's readme above the list markdown"),
];

/// What is on a page beside its rows and Glint's sections, by the name it is drawn with, and other words for it.
const OTHERS: &[(SettingsPage, &str, &str)] = &[
    (
        SettingsPage::Actions,
        english!("Commands"),
        "actions keys keyboard shortcuts hotkeys list",
    ),
    (
        SettingsPage::Advanced,
        english!("Settings file"),
        "export import backup back up another pc transfer json",
    ),
    (
        SettingsPage::Advanced,
        english!("Settings folder"),
        "portable data configuration config state.json appdata location path",
    ),
    (
        SettingsPage::Advanced,
        english!("Take over from Files"),
        "import migrate tags settings",
    ),
    (
        SettingsPage::Advanced,
        english!("Reset settings"),
        "restore defaults factory clear",
    ),
    (
        SettingsPage::Changed,
        english!("Changed settings"),
        "differences modified defaults report bug copy as text reset",
    ),
    (
        SettingsPage::About,
        english!("Keyboard shortcuts"),
        "keys hotkeys sheet help",
    ),
    (
        SettingsPage::About,
        english!("About"),
        "version github license thanks info",
    ),
];

/// Glint's settings that no page here has: a row of GFiles' own stands for them, or there is nothing they would change.
pub const NOT_HERE: &[&str] = &[
    // The row "Quick search" is, with its keys.
    "Keyboard shortcut",
    // GFiles' own rows.
    "Reopen my tabs",
    "Show hidden items",
    "Folders first",
    "Each folder keeps its own view",
    "Stripes in the list",
    "Thumbnails in the list",
    "A folder's README above the list",
    "Preview pane",
    "Use Windows' previewers",
    // `OTHERS`.
    "About",
    "Settings folder",
    // They are of Glint's own sidebar and panes.
    "A path over each pane",
    "Folders in the sidebar",
    "Open the sidebar to the folder shown",
    "Quick access as tiles",
    "What the sidebar shows",
    "Where the preview pane is",
    // Updates come with the installer.
    "Install updates automatically",
];

/// The page that one of Glint's settings is on here. None for what isn't here.
#[must_use]
pub fn page_of(entry: &Entry) -> Option<SettingsPage> {
    if NOT_HERE.contains(&entry.label) {
        return None;
    }
    // Where the sections of a page of Glint's went to different ones, by the names of the settings.
    Some(match (entry.page, entry.label) {
        (Page::Files, "Gallery folders") => SettingsPage::Folders,
        (Page::Files | Page::Preview, _) => SettingsPage::Layout,
        (Page::Menu, "Right-click menu") => SettingsPage::Actions,
        (Page::Appearance | Page::Wallpaper, _) => SettingsPage::Appearance,
        (Page::Copying | Page::Cleanup | Page::Menu, _) => SettingsPage::Folders,
        (Page::Labels, _) => SettingsPage::Tags,
        (Page::Overview | Page::History, _) => SettingsPage::General,
        (Page::Instant | Page::Find, _) => SettingsPage::Search,
        (Page::Tools | Page::Windows | Page::Quick, _) => SettingsPage::Advanced,
        (Page::About, _) => SettingsPage::About,
    })
}

/// A setting the search found.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// The page it is on.
    pub page: SettingsPage,
    /// Its name.
    pub label: SharedString,
    /// The name of the card it is in, if that isn't its own.
    pub within: Option<SharedString>,
    /// The key of the card to unfold.
    unfold: Option<String>,
    /// The word its row is marked by.
    mark: SharedString,
}

impl Found {
    /// GFiles' own `row`, which is on the card of `over`.
    pub(super) fn of_row(page: SettingsPage, row: &Row, over: Option<&Row>) -> Self {
        Self {
            page,
            label: row.label.clone(),
            within: over.map(|card| card.label.clone()),
            unfold: over.map(|card| card.key.clone()),
            mark: mark_of(&row.key),
        }
    }

    /// It in the section called `english`, if its own name says too little.
    pub(super) fn within(self, english: Option<&'static str>) -> Self {
        Self {
            within: english.map(i18n::translate),
            ..self
        }
    }

    /// What is drawn with the name `english`, by Glint or beside the rows.
    pub(super) fn drawn(page: SettingsPage, english: &'static str) -> Self {
        let label = i18n::translate(english);
        Self {
            page,
            mark: label.clone(),
            label,
            within: None,
            unfold: None,
        }
    }
}

/// The other words for GFiles' own row `key`. None for those that come and go, such as the pages of a start.
pub(crate) fn words_for(key: &str) -> Option<&'static str> {
    WORDS.iter().find(|(row, _)| *row == key).map(|(_, words)| *words)
}

/// The words of `text`: "Windows' previewers" are "Windows" and "previewers", typed or written.
fn words(text: &str) -> impl Iterator<Item = String> {
    text.split(|c: char| !c.is_alphanumeric() && !matches!(c, '.' | '+' | '-'))
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
}

/// Whether a word of `text` starts with `word`.
fn starts(text: &str, word: &str) -> bool {
    words(text).any(|one| one.starts_with(word))
}

/// The settings that everything typed is about, those called so first. Nothing for nothing typed.
#[must_use]
pub fn found(typed: &str, cx: &App) -> Vec<Found> {
    let typed: Vec<String> = words(typed).collect();
    if typed.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(bool, Found)> = Vec::new();
    let mut offer = |english: &str, words: &str, found: Found| {
        let shown = found.label.to_lowercase();
        // German joins its words, Chinese puts no spaces between them, and Arabic puts the article on them.
        let inside = i18n::language() != Language::En;
        let names = |word: &String| starts(english, word) || starts(&shown, word) || (inside && shown.contains(word));
        if typed.iter().all(|word| names(word) || starts(words, word)) {
            hits.push((typed.iter().all(names), found));
        }
    };
    for page in SettingsPage::ALL {
        for row in page.rows(cx) {
            let mut own = |inner: &Row, over: Option<&Row>| {
                if let Some(words) = words_for(&inner.key) {
                    offer("", words, Found::of_row(page, inner, over));
                }
            };
            own(&row, None);
            for inner in &row.inside {
                own(inner, Some(&row));
            }
        }
        let others = OTHERS.iter().filter(|(on, ..)| *on == page);
        let glints = pages::SEARCH.iter().filter(|entry| page_of(entry) == Some(page));
        let drawn = others
            .map(|&(_, label, words)| (label, words))
            .chain(glints.map(|entry| (entry.label, entry.words)));
        for (english, words) in drawn {
            offer(english, words, Found::drawn(page, english));
        }
    }
    hits.sort_by_key(|(named, _)| !*named);
    hits.into_iter().map(|(_, found)| found).collect()
}

/// The row that was found, while it is marked.
pub(super) struct Shown {
    until: Instant,
    /// It is still to be brought into view.
    reveal: bool,
}

impl SettingsTab {
    /// Opens what comes first of what is found.
    pub(super) fn open_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(first) = found(&self.searched(cx), cx).into_iter().next() {
            self.open_found(&first, window, cx);
        }
    }

    /// Opens what was found: its page and its card, the search put away, its row marked and in view.
    pub(super) fn open_found(&mut self, found: &Found, window: &mut Window, cx: &mut Context<Self>) {
        self.show(found.page, None, window, cx);
        self.unfolded.extend(found.unfold.clone());
        widgets::mark(Some(found.mark.clone()));
        self.marked = Some(Shown {
            until: Instant::now() + MARKED_FOR,
            reveal: true,
        });
        self.focus(window, cx);
        // A frame when the mark starts to go out (the page asks for the rest of them), and one when it has gone.
        for after in [MARKED_FOR.saturating_sub(FADES), MARKED_FOR] {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(after).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            })
            .detach();
        }
    }

    /// Before the page is drawn: how much of the mark is left.
    pub(super) fn dim_mark(&mut self, window: &Window, cx: &App) {
        let Some(shown) = &self.marked else { return };
        let left = shown.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.marked = None;
            widgets::mark(None);
            return;
        }
        let part = (left.as_secs_f32() / FADES.as_secs_f32()).min(1.);
        let part = if cx.reduce_motion() { 1. } else { part };
        widgets::mark_left(part);
        if part < 1. {
            window.request_animation_frame();
        }
    }

    /// Brings the marked row into view once it has been drawn: a third of the way down the page.
    pub(super) fn reveal_marked(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = self.marked.as_mut().filter(|shown| shown.reveal) else {
            return;
        };
        let Some(row) = widgets::marked_at() else {
            // Not drawn yet.
            cx.notify();
            return;
        };
        shown.reveal = false;
        let body = self.scroll.bounds();
        if row.top() >= body.top() && row.bottom() <= body.bottom() {
            return;
        }
        let most = self.scroll.max_offset().y;
        let mut to = self.scroll.offset();
        to.y = (to.y - (row.top() - body.top() - body.size.height / 3.))
            .max(-most)
            .min(px(0.));
        self.scroll.set_offset(to);
        cx.notify();
    }

    /// What is found, in place of a page.
    pub(super) fn results(typed: &str, cx: &Context<Self>) -> AnyElement {
        let p = palette(cx);
        let found = found(typed, cx);
        if found.is_empty() {
            let nothing = t!("No setting matches “{words}”", words = typed);
            return div()
                .id("fg-settings-nothing-found")
                .role(Role::Status)
                .aria_label(nothing.clone())
                .test_support()
                .py(px(40.))
                .text_center()
                .text_color(p.text_secondary)
                .child(nothing)
                .into_any_element();
        }
        let results = found.into_iter().enumerate();
        col()
            .flex_none()
            .gap(super::BETWEEN)
            .children(results.map(|(at, found)| Self::result(at, found, &p, cx)))
            .into_any_element()
    }

    /// The setting found `at` this place: its page's sign, its name and where it is.
    fn result(at: usize, found: Found, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let place = match &found.within {
            Some(card) => format!("{} › {card}", found.page.name()).into(),
            None => found.page.name(),
        };
        let (hover, ring) = (p.control_secondary, p.accent);
        card(p)
            .id(("fg-settings-found", at))
            .role(Role::Button)
            .aria_label(SharedString::from(format!("{place} › {}", found.label)))
            .test_support()
            .tab_index(0)
            .flex()
            .flex_row()
            .items_center()
            .min_h(px(48.))
            .gap(px(16.))
            .px(px(16.))
            .py(px(8.))
            .rounded(RADIUS)
            .hover(move |style| style.bg(hover))
            .focus_visible(move |style| style.border_color(ring))
            .child(icon(found.page.sign()).size(px(18.)).flex_none())
            .child(div().flex_1().min_w_0().text_start().child(found.label.clone()))
            .child(
                div()
                    .flex_none()
                    .text_size(size::XS)
                    .text_color(p.text_secondary)
                    .child(place),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.open_found(&found, window, cx)))
            .into_any_element()
    }
}
