//! The settings, in a tab, laid out like those of Files: the pages in a list at the side, and the one chosen beside it.
//! Glint has most of the settings; it draws its sections itself (`SettingsView::section`), and each is on one of the
//! pages here. Measures are Files v4.4's (`Views/Settings/SettingsPage.xaml`).

mod advanced;
mod appearance;
mod changed;
mod commands;
mod dev_tools;
mod find;
mod folders;
mod general;
mod layout;
mod mark;
mod nav;
pub(crate) mod rows;
mod search;

pub use advanced::{InTerminal, InTerminalChoice, WinE, WinEChoice};
pub use changed::First;
pub use dev_tools::{DevTools, editor};
#[cfg(test)]
pub(crate) use find::words_for;
pub use find::{Found, NOT_HERE, found, page_of};
pub use folders::size_name;
pub(crate) use general::pick_folder;
pub use general::{FolderPicker, OWN_MENU_ENTRIES, StartAgain, date_name, menu_entries};
pub use layout::group_order_name;
pub use mark::{Marked, drawn, in_front, let_go, open, shows, tab, tidy, view};
pub use rows::control_id;

use crate::choices::Chosen;
use crate::properties::parts::{Scrolled, follow_focus};
use fg_theme::palette;
use glint_explorer::state;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_kit::theme::tokens;
use glint_views::components::settings::{SettingsView, widgets};
use gpui_kit::canvas;
use rows::Row;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

/// Narrower than this, the list of pages shows its signs alone.
const NARROW: Pixels = px(640.);
/// Between two settings.
const BETWEEN: Pixels = px(4.);
/// How long a section asked for is kept at the top while what is above it still finds its height.
const HELD_FOR: Duration = Duration::from_millis(600);

/// Glint's sections that no page has, and why. A section asked for by its name still opens the page with what stands for
/// it ([`SettingsPage::of_section`]).
pub const REPLACED: &[(&str, &str)] = &[
    ("overview", "the list of pages is the overview here, as in Files"),
    ("files", "General says itself what a start opens"),
    ("listing", "rows of Layout and of Files and folders"),
    (
        "sidebar",
        "GFiles has a sidebar of its own, whose sections General lists",
    ),
    ("panes", "the address bar shows the path of the pane with the keyboard"),
    ("preview", "rows of Layout, and the info pane has one place"),
    ("quick-search", "a row of Search, whose keys are pressed and not typed"),
];

/// The section of the settings themselves: their file and folder, taking over those of Files, and the way back to the
/// first ones. The app draws it, through [`KeptSlot`].
const KEPT: &str = "kept";

/// Makes the section "kept" of the page Advanced.
pub struct KeptSlot(pub fn(&mut App) -> AnyView);

impl Global for KeptSlot {}

/// A page, in Files' order. "Search" is Glint's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SettingsPage {
    /// The start, the home page and the sidebar.
    General,
    /// Colors, text, pictures behind the window, and its bars.
    Appearance,
    /// How folders are shown.
    Layout,
    /// What is done with files and folders.
    Folders,
    /// Finding files.
    Search,
    /// The commands and their keys.
    Actions,
    /// Labels and tags.
    Tags,
    /// Git and the code editor.
    DevTools,
    /// Windows, the background and the settings themselves.
    Advanced,
    /// What this app is.
    About,
    /// What isn't as it came.
    Changed,
}

impl SettingsPage {
    /// Every page, in the list's order.
    pub const ALL: [Self; 11] = [
        Self::General,
        Self::Appearance,
        Self::Layout,
        Self::Folders,
        Self::Search,
        Self::Actions,
        Self::Tags,
        Self::DevTools,
        Self::Advanced,
        Self::About,
        Self::Changed,
    ];

    /// Its word in the ids of its item.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Appearance => "appearance",
            Self::Layout => "layout",
            Self::Folders => "folders",
            Self::Search => "search",
            Self::Actions => "actions",
            Self::Tags => "tags",
            Self::DevTools => "dev-tools",
            Self::Advanced => "advanced",
            Self::About => "about",
            Self::Changed => "changed",
        }
    }

    /// Its name in the list and over the page.
    #[must_use]
    pub fn name(self) -> SharedString {
        match self {
            Self::General => t!("General"),
            Self::Appearance => t!("Appearance"),
            Self::Layout => t!("Layout"),
            Self::Folders => t!("Files and folders"),
            Self::Search => t!("Search"),
            Self::Actions => t!("Actions"),
            Self::Tags => t!("Tags"),
            Self::DevTools => t!("Dev tools"),
            Self::Advanced => t!("Advanced"),
            Self::About => t!("About"),
            Self::Changed => t!("Changed settings"),
        }
    }

    fn sign(self) -> IconName {
        match self {
            Self::General => IconName::Settings,
            Self::Appearance => IconName::Palette,
            Self::Layout => IconName::LayoutGrid,
            Self::Folders => IconName::Folder,
            Self::Search => IconName::Search,
            Self::Actions => IconName::Command,
            Self::Tags => IconName::Tag,
            Self::DevTools => IconName::Code,
            Self::Advanced => IconName::Wrench,
            Self::About => IconName::Info,
            Self::Changed => IconName::ListChecks,
        }
    }

    /// Glint's sections on the page, under its own settings.
    #[must_use]
    pub fn sections(self) -> &'static [&'static str] {
        match self {
            Self::General => &["history"],
            Self::Appearance => &["appearance", "text", "touchpad", "wallpaper"],
            Self::Layout => &["grid", "quick-look"],
            Self::Folders => &["gallery", "copying", "deleting", "quick-names", "cleanup"],
            Self::Search => &[
                "instant-search",
                "everything",
                "find-files-by-name",
                "search-text-ripgrep",
                "text-search-skips",
            ],
            Self::Actions => &["context-menu"],
            Self::Tags => &["labels", "marks"],
            Self::DevTools | Self::Changed => &[],
            Self::Advanced => &[
                KEPT,
                "main-explorer",
                "file-explorer",
                "file-dialogs",
                "background",
                "tools",
            ],
            Self::About => &["about"],
        }
    }

    /// GFiles' own settings on the page, which come first.
    fn rows(self, cx: &App) -> Vec<Row> {
        match self {
            Self::General => general::rows(cx),
            Self::Appearance => appearance::rows(cx),
            Self::Layout => layout::rows(cx),
            Self::Folders => folders::rows(cx),
            Self::DevTools => dev_tools::rows(cx),
            Self::Advanced => advanced::rows(cx),
            Self::Search => search::rows(cx),
            _ => Vec::new(),
        }
    }

    /// The keys and the names of [`Self::rows`], and of those inside them.
    #[cfg(test)]
    pub(crate) fn own(self, cx: &App) -> Vec<(String, SharedString)> {
        let mut own = Vec::new();
        for row in self.rows(cx) {
            own.push((row.key, row.label));
            own.extend(row.inside.into_iter().map(|row| (row.key, row.label)));
        }
        own
    }

    /// The page that has Glint's section `section` ("settings-about" or "about"), or what stands for it here.
    #[must_use]
    pub fn of_section(section: &str) -> Option<Self> {
        let slot = section.strip_prefix("settings-").unwrap_or(section);
        match slot {
            "overview" | "files" | "sidebar" => Some(Self::General),
            "panes" | "preview" => Some(Self::Layout),
            "listing" => Some(Self::Folders),
            "git" => Some(Self::DevTools),
            "quick-search" => Some(Self::Search),
            _ => Self::ALL.into_iter().find(|page| page.sections().contains(&slot)),
        }
    }
}

/// The settings: the list of pages, and the page shown.
pub struct SettingsTab {
    /// Glint's own, which draws its sections.
    glint: Entity<SettingsView>,
    focus: FocusHandle,
    /// The item of the page shown, in the list.
    list: FocusHandle,
    page: SettingsPage,
    search: Entity<InputState>,
    scroll: ScrollHandle,
    scrolled: Entity<Scrolled>,
    /// The sections the page drew last, by their place in what scrolls.
    order: Vec<(usize, &'static str)>,
    /// The section kept at the top, and until when.
    held: Option<(String, Instant)>,
    narrow: bool,
    /// What is typed in the box over the commands.
    commands: Entity<InputState>,
    /// What [`KeptSlot`] made.
    kept: Option<AnyView>,
    /// The row the search opened.
    marked: Option<find::Shown>,
    /// The cards that are unfolded, by their rows' keys.
    unfolded: BTreeSet<String>,
    /// GFiles' rows as they came, for the page of what is changed. Asked as that opens.
    first_rows: Vec<Row>,
    /// The top of that page, for the keyboard.
    top: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl SettingsTab {
    /// Glint's rows that say what opens in GFiles.
    #[cfg(test)]
    pub(crate) fn integration(
        &self,
        cx: &App,
    ) -> Entity<glint_views::components::settings::integration::FileExplorerRows> {
        self.glint.read(cx).integration.clone()
    }

    /// The settings, on the page asked for or the first ([`open`]).
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let scroll = ScrollHandle::new();
        let glint = SettingsView::for_sections(scroll.clone(), window, cx);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Search settings")));
        let commands = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Find a command")));
        let kept = cx.try_global::<KeptSlot>().map(|slot| slot.0).map(|make| make(cx));
        let subscriptions = vec![
            cx.observe(&glint, |_, _, cx| cx.notify()),
            cx.observe(&glint.read(cx).integration.clone(), |_, _, cx| advanced::look(cx)),
            cx.observe_global::<state::UiState>(|_, cx| cx.notify()),
            cx.observe_global::<Chosen>(|_, cx| cx.notify()),
            cx.observe_global_in::<mark::Asked>(window, Self::answer),
            escape_clears(&search, cx),
            cx.subscribe_in(&search, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.open_first(window, cx),
                InputEvent::Change => {
                    this.scroll.set_offset(point(px(0.), px(0.)));
                    cx.notify();
                }
                _ => {}
            }),
            escape_clears(&commands, cx),
            cx.subscribe(&commands, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ];
        widgets::mark(None);
        let mut this = Self {
            glint,
            focus: cx.focus_handle(),
            list: cx.focus_handle().tab_index(0).tab_stop(true),
            page: SettingsPage::General,
            search,
            scrolled: cx.new(|cx| Scrolled::by(scroll.clone(), cx)),
            scroll,
            order: Vec::new(),
            held: None,
            narrow: window.viewport_size().width < NARROW,
            commands,
            kept,
            marked: None,
            unfolded: BTreeSet::new(),
            first_rows: Vec::new(),
            top: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        this.answer(window, cx);
        this
    }

    /// The keyboard's place in all of it.
    #[must_use]
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// Gives the keyboard to the list of pages.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.list, cx);
    }

    /// Gives it to the search box.
    pub fn focus_search(&self, window: &mut Window, cx: &mut App) {
        self.search.update(cx, |search, cx| search.focus(window, cx));
    }

    /// The page shown.
    #[must_use]
    pub fn page(&self) -> SettingsPage {
        self.page
    }

    /// What is typed in the search box.
    #[must_use]
    pub fn searched(&self, cx: &App) -> SharedString {
        self.search.read(cx).value()
    }

    /// Shows the section asked for, if there is one.
    fn answer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(section) = mark::take_asked(cx) else { return };
        if let Some(page) = SettingsPage::of_section(&section) {
            self.show(page, Some(&section), window, cx);
        }
    }

    /// Shows `page` from its top, or `section` of it. A search is put away.
    pub fn show(&mut self, page: SettingsPage, section: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.search.read(cx).value().is_empty() {
            self.search.update(cx, |search, cx| search.set_value("", window, cx));
        }
        if self.page != page {
            self.page = page;
            self.order.clear();
        }
        if page == SettingsPage::Changed {
            self.first_rows = changed::first_rows(cx);
        }
        widgets::mark(None);
        self.marked = None;
        self.held = None;
        self.scroll.set_offset(point(px(0.), px(0.)));
        if let Some(section) = section {
            let slot = section.strip_prefix("settings-").unwrap_or(section);
            self.held = Some((slot.to_string(), Instant::now() + HELD_FOR));
            for after in [HELD_FOR / 3, HELD_FOR] {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(after).await;
                    this.update(cx, |_, cx| cx.notify()).ok();
                })
                .detach();
            }
        }
        cx.notify();
    }

    /// Puts the section asked for at the top, for as long as it is held there.
    fn hold(&mut self) {
        let Some((section, until)) = &self.held else { return };
        if Instant::now() > *until {
            self.held = None;
        } else if let Some((at, _)) = self.order.iter().find(|(_, slot)| slot == section) {
            self.scroll.scroll_to_top_of_item(*at);
        }
    }

    /// The page shown: its name, its own settings, and Glint's sections.
    fn contents(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let page = self.page;
        let typed = self.searched(cx);
        let typed = typed.trim();
        let title = if typed.is_empty() {
            page.name()
        } else {
            t!("Search results")
        };
        let said = title.clone();
        let title = div()
            .id("fg-settings-title")
            .role(Role::Heading)
            .aria_label(said)
            .test_support()
            .pb(px(12.))
            .text_size(px(20.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_start()
            .child(title);
        let mut contents = vec![title.into_any_element()];
        if !typed.is_empty() {
            self.order.clear();
            contents.push(Self::results(typed, cx));
            return contents;
        }
        contents.extend(page.rows(cx).iter().map(|row| self.own_row(row, cx)));
        // A section with the name of its page has no title of its own.
        widgets::on_page(Some(page.name()));
        self.order.clear();
        for slot in page.sections() {
            let section = if *slot == KEPT {
                self.kept.clone().map(IntoElement::into_any_element)
            } else {
                self.glint.update(cx, |glint, cx| glint.section(slot, cx))
            };
            if let Some(section) = section {
                self.order.push((contents.len(), slot));
                // In Glint they are a page of their own, whose name says what they are.
                let title = (*slot == "tools").then(|| widgets::title_row(t!("Tools"), None, None, tokens(cx)));
                let section = div().w_full().flex_none().pt(px(12.)).children(title).child(section);
                contents.push(section.into_any_element());
            }
        }
        if page == SettingsPage::Changed {
            contents.extend(self.all_changed(cx));
        }
        // They are many, so they come last.
        if page == SettingsPage::Actions {
            contents.push(self.all_commands(cx));
        }
        contents
    }

    /// Follows how wide the tab is.
    fn measure(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (this, before) = (cx.weak_entity(), self.narrow);
        canvas(
            move |bounds, window, cx| {
                let narrow = bounds.size.width < NARROW;
                if narrow != before {
                    window.defer(cx, move |_, cx| {
                        this.update(cx, |this, cx| {
                            this.narrow = narrow;
                            cx.notify();
                        })
                        .ok();
                    });
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0()
    }

    fn on_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let page = self.scroll.bounds().size.height - px(40.);
        let step = match event.keystroke.key.as_str() {
            _ if event.keystroke.modifiers.modified() => return,
            "pagedown" => -page,
            "pageup" => page,
            _ => return,
        };
        let most = self.scroll.max_offset().y;
        let mut to = self.scroll.offset();
        to.y = (to.y + step).max(-most).min(px(0.));
        self.scroll.set_offset(to);
        cx.stop_propagation();
        cx.notify();
    }
}

impl Render for SettingsTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let narrow = self.narrow;
        self.dim_mark(window, cx);
        let contents = self.contents(cx);
        self.hold();
        self.reveal_marked(cx);
        let scrolled = self.scrolled.clone();
        let inside = scrolled.read(cx).inside().clone();
        // After the contents, so that they have their places.
        let follow = canvas(
            move |area, window, cx| follow_focus(&scrolled, area, window, cx),
            |_, (), _, _| {},
        );
        let page = div()
            .id("fg-settings-body")
            .role(Role::TabPanel)
            .aria_label(self.page.name())
            .test_support()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(
                col()
                    .id("fg-settings-contents")
                    .track_focus(&inside)
                    .size_full()
                    .px(px(24.))
                    .pt(px(12.))
                    .pb(px(24.))
                    .gap(BETWEEN)
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(contents),
            )
            .child(follow.absolute().inset_0())
            .vertical_scrollbar(&self.scroll);
        row_start()
            .id("fg-settings")
            .role(Role::Group)
            .aria_label(t!("Settings"))
            .test_support()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event, _, cx| this.on_key(event, cx)))
            .relative()
            .size_full()
            .items_stretch()
            .text_color(p.text)
            .child(self.measure(cx))
            .child(self.side(narrow, &p, cx))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    // Without room for it in the list, the search box is over the page.
                    .when(narrow, |page| {
                        page.child(div().flex_none().px(px(24.)).pt(px(12.)).child(self.search_box()))
                    })
                    .child(page),
            )
    }
}
