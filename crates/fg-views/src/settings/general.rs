//! What opens at the start, and what the home page and the sidebar show.

use super::rows::{self, Row};
use crate::choices::{self, Choices, NewTab, choices};
use crate::place;
use crate::{home, sidebar};
use glint_explorer::core_bridge;
use glint_explorer::explorer::explorer;
use glint_explorer::platform::pickers::{self, Options};
use glint_explorer::state;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::format::{format_date, now_ms};
use glint_model::habits::Dates;
use glint_model::i18n::{self, Language};
use glint_model::location::{Location, Place};
use glint_model::store::StartFolder;
use glint_views::components::menus::Optional;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;

/// What a start opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Start {
    NewTab,
    LastTabs,
    Pages,
}

impl Start {
    fn now(cx: &App) -> Self {
        if state::settings(cx).startup.restore_tabs {
            Self::LastTabs
        } else if choices(cx).start_pages.is_empty() {
            Self::NewTab
        } else {
            Self::Pages
        }
    }

    fn choose(self, cx: &mut App) {
        let last = self == Self::LastTabs;
        if state::settings(cx).startup.restore_tabs != last {
            state::update(cx, |settings| settings.startup.restore_tabs = last);
        }
        match self {
            Self::NewTab => {
                let left = choices(cx).start_pages.clone();
                if !left.is_empty() {
                    cx.set_global(Left(left));
                }
                choices::change(cx, |choices| choices.start_pages.clear());
            }
            Self::Pages if choices(cx).start_pages.is_empty() => {
                let left = cx.try_global::<Left>().map(|left| left.0.clone());
                // The home page, to have one to begin with.
                let pages = left.unwrap_or_else(|| vec![String::new()]);
                choices::change(cx, |choices| choices.start_pages = pages);
            }
            // The pages still open at a start that finds no tabs to bring back.
            Self::LastTabs | Self::Pages => {}
        }
    }
}

/// The pages there were when someone chose something else, in case that wasn't meant.
struct Left(Vec<String>);

impl Global for Left {}

type AsksForFolder = dyn Fn(&mut Window, &mut App) -> Task<Option<PathBuf>>;

/// Asks for a folder in place of Windows' own window. None where nobody chose one.
#[derive(Clone)]
pub struct FolderPicker(pub Rc<AsksForFolder>);

impl Global for FolderPicker {}

/// How the app starts itself again. The shell says, which knows how it ends.
pub struct StartAgain(pub fn(&mut Window, &mut App));

impl Global for StartAgain {}

/// The language, and what is left to do for another one.
fn language(cx: &App) -> Row {
    let wanted = choices(cx).language.as_deref();
    let mut options = vec![(None, t!("Same as Windows"))];
    options.extend(Language::OFFERED.map(|language| (Some(language), language.own_name().into())));
    let row = rows::choice(
        "language",
        t!("Language"),
        // One that nobody knows is Windows'.
        &wanted.and_then(Language::offered),
        options,
        |language, cx| {
            let code = language.map(|language| language.code().to_string());
            choices::change(cx, |choices| choices.language = code);
        },
    )
    .sign(IconName::Languages);
    if glint_kit::i18n::next_with(wanted) == glint_kit::i18n::language() {
        return row;
    }
    row.over(vec![rows::button(
        "language-restart",
        t!("{app} speaks it after a restart", app = i18n::app_name()),
        (t!("Restart now"), IconName::RotateCw),
        |window, cx| {
            if let Some(restart) = cx.try_global::<StartAgain>().map(|again| again.0) {
                restart(window, cx);
            }
        },
    )])
}

/// Asks for a folder, in a window of Windows' called `title`.
pub(crate) fn pick_folder(title: SharedString, window: &mut Window, cx: &mut App) -> Task<Option<PathBuf>> {
    if let Some(picker) = cx.try_global::<FolderPicker>().cloned() {
        return picker.0(window, cx);
    }
    let options = Options::new().title(title).owner(core_bridge::hwnd_of(window));
    let picked = pickers::open_folder(options);
    window.spawn(cx, async move |cx| pickers::chosen(picked, cx).await.map(PathBuf::from))
}

/// Adds a page that a start opens, once.
fn add(page: &Location, cx: &mut App) {
    choices::change(cx, |choices| {
        let there = |one: &String| Location::parse(one).same(page);
        if !choices.start_pages.iter().any(there) {
            choices.start_pages.push(page.text().into_owned());
        }
    });
}

fn add_folder(window: &mut Window, cx: &mut App) {
    let picked = pick_folder(t!("Add page"), window, cx);
    cx.spawn(async move |cx| {
        if let Some(folder) = picked.await {
            cx.update(|cx| add(&Location::from_path(folder), cx));
        }
    })
    .detach();
}

fn start(cx: &App) -> Row {
    let now = Start::now(cx);
    let row = rows::choice(
        "start",
        t!("On startup"),
        &now,
        vec![
            (Start::NewTab, t!("Open a new tab")),
            (Start::LastTabs, t!("Continue where you left off")),
            (Start::Pages, t!("Open a specific page or pages")),
        ],
        Start::choose,
    )
    .sign(IconName::Power);
    if now != Start::Pages {
        return row;
    }
    let pages = &choices(cx).start_pages;
    let mut inside: Vec<Row> = pages
        .iter()
        .enumerate()
        .map(|(at, page)| {
            let gone = page.clone();
            let place = Location::parse(page);
            let name = place::name(explorer(cx).read(cx), &place);
            rows::button(
                format!("start-page-{at}"),
                name,
                (t!("Remove"), IconName::Trash),
                move |_, cx| {
                    choices::change(cx, |choices| choices.start_pages.retain(|page| *page != gone));
                },
            )
            // Without one there is nothing to open.
            .fixed(pages.len() == 1)
        })
        .collect();
    inside.push(rows::menu(
        "start-add",
        t!("Each opens in a tab"),
        (t!("Add page"), IconName::Plus),
        vec![
            rows::pick(t!("Home page"), |_, cx| add(&Location::default(), cx)),
            rows::pick(t!("Recycle Bin"), |_, cx| add(&Location::Place(Place::RecycleBin), cx)),
            rows::pick(t!("Browse…"), add_folder),
        ],
    ));
    row.over(inside)
}

/// What a new tab at the start has in it.
fn start_folder(cx: &App) -> Row {
    rows::choice(
        "start-folder",
        t!("The first tab shows"),
        &state::settings(cx).start_folder,
        vec![
            (StartFolder::ThisPc, t!("Home page")),
            (StartFolder::Home, t!("Home")),
            (StartFolder::Recent, t!("Recent")),
            (StartFolder::Last, t!("Last folder")),
        ],
        |folder, cx| state::update(cx, |settings| settings.start_folder = folder),
    )
    .hint(t!("At a start with no other tabs to open"))
    .sign(IconName::House)
    .fixed(!choices(cx).start_pages.is_empty())
}

/// What a new tab opens, and the folder picked for it.
fn new_tab_opens(cx: &App) -> Row {
    let now = choices(cx);
    let row = rows::choice(
        "new-tab-opens",
        t!("New tabs open"),
        &now.new_tab,
        vec![
            (NewTab::HomePage, t!("Home page")),
            // For translators: a new tab opens the folder that is open already.
            (NewTab::Here, t!("The same folder")),
            // For translators: a new tab opens a folder that you pick.
            (NewTab::Picked, t!("Another folder")),
        ],
        |new_tab, cx| choices::change(cx, |choices| choices.new_tab = new_tab),
    )
    .hint(t!("With Ctrl+T, and with the + beside the tabs"))
    .sign(IconName::SquarePlus);
    if now.new_tab != NewTab::Picked {
        return row;
    }
    let folder = SharedString::from(now.new_tab_folder.clone());
    let hint = if folder.is_empty() {
        t!("None yet, so they open the home page")
    } else {
        folder
    };
    let pick = rows::button(
        "new-tab-folder",
        t!("Folder for new tabs"),
        (t!("Browse…"), IconName::FolderOpen),
        |window, cx| {
            let picked = pick_folder(t!("Folder for new tabs"), window, cx);
            cx.spawn(async move |cx| {
                if let Some(folder) = picked.await {
                    let folder = Location::from_path(folder).text().into_owned();
                    cx.update(|cx| choices::change(cx, |choices| choices.new_tab_folder = folder));
                }
            })
            .detach();
        },
    );
    row.over(vec![pick.hint(hint)])
}

/// Whether a new tab has two panes, and where the second one is.
fn new_tabs(cx: &App) -> Row {
    let now = choices(cx);
    rows::switch("two-panes", t!("Two panes in new tabs"), now.two_panes, |on, cx| {
        choices::change(cx, |choices| choices.two_panes = on);
    })
    .hint(t!("In a window with room for them"))
    .sign(IconName::Columns2)
    .over(vec![
        rows::choice(
            "panes-over",
            t!("Second pane"),
            &now.panes_over,
            vec![(false, t!("Beside the first one")), (true, t!("Under the first one"))],
            |over, cx| choices::change(cx, |choices| choices.panes_over = over),
        )
        .fixed(!now.two_panes),
    ])
}

/// A switch for each of `all` that isn't in `hidden`.
fn parts(
    prefix: &str,
    all: Vec<(&'static str, SharedString)>,
    hidden: fn(&mut Choices) -> &mut BTreeSet<String>,
    cx: &App,
) -> Vec<Row> {
    let off = hidden(&mut choices(cx).clone()).clone();
    let row = |(key, name): (&'static str, SharedString)| {
        rows::switch(format!("{prefix}-{key}"), name, !off.contains(key), move |on, cx| {
            choices::change(cx, |choices| {
                let hidden = hidden(choices);
                if on {
                    hidden.remove(key);
                } else {
                    hidden.insert(key.to_string());
                }
            });
        })
    };
    all.into_iter().map(row).collect()
}

/// What a format for dates is called.
#[must_use]
pub fn date_name(dates: Dates) -> SharedString {
    match dates {
        Dates::Named => t!("Today, yesterday, then the date"),
        Dates::Relative => t!("Relative"),
        Dates::System => t!("System"),
        Dates::Universal => t!("Universal"),
    }
}

/// How dates are written, with one from a moment ago as it would be written now.
fn dates(cx: &App) -> Row {
    let now = now_ms();
    let example = format_date(now - 5 * 60_000, Some(now), i18n::current());
    rows::choice(
        "dates",
        t!("Date format"),
        &choices(cx).habits.dates,
        Dates::ALL.map(|dates| (dates, date_name(dates))).to_vec(),
        |dates, cx| choices::change(cx, |choices| choices.habits.dates = dates),
    )
    .hint(t!("For example: {date}", date = example))
    .sign(IconName::CalendarDays)
}

/// What an entry of the context menus is called there.
fn entry_name(entry: Optional) -> SharedString {
    match entry {
        Optional::CopyPath => t!("Copy path"),
        Optional::Pin => t!("Pin to sidebar"),
        Optional::Marks => t!("Marks"),
        Optional::NewTab => t!("Open in new tab"),
        Optional::OtherPane => t!("Open in the other pane"),
        Optional::Terminal => t!("Open in Terminal"),
        Optional::CopyTo => t!("Move or copy to"),
        Optional::Compress => t!("Compress to"),
        Optional::NewWindow => t!("Open in new window"),
    }
}

/// The words by which the menu's rows of the app itself are switched off, as those of [`Optional`] are by its keys.
pub const OWN_MENU_ENTRIES: [&str; 10] = [
    "create-shortcut",
    "folder-with-selection",
    "pin-to-start",
    "flatten",
    "create-stream",
    "convert",
    "protect",
    "duplicate",
    "rules",
    "packages",
];

/// The entries that the context menus can do without: their words in the settings, and what they are called.
#[must_use]
pub fn menu_entries() -> Vec<(&'static str, SharedString)> {
    let own = [
        t!("Create shortcut"),
        t!("Create folder with selection"),
        t!("Pin to Start"),
        t!("Flatten folder"),
        t!("Create alternate data stream"),
        t!("Convert"),
        t!("Protect with a password"),
        t!("Duplicate"),
        t!("Rules"),
        t!("Install, repair and uninstall packages"),
    ];
    let glints = Optional::ALL.map(|entry| (entry.key(), entry_name(entry)));
    glints
        .into_iter()
        .chain(OWN_MENU_ENTRIES.into_iter().zip(own))
        .collect()
}

/// A switch for each entry that the context menus can do without.
fn context_menu(cx: &App) -> Row {
    let entries = menu_entries();
    rows::expander(
        "context-menu",
        t!("Customize the context menu"),
        parts("menu", entries, |choices| &mut choices.menu_left_out, cx),
    )
    .hint(t!("Only the menu changes, keys and commands stay"))
    .sign(IconName::ListChecks)
}

/// Whether the menu of PDFs has the tools for them.
fn pdf_tools(cx: &App) -> Row {
    rows::switch("pdf-tools", t!("PDF tools"), choices(cx).pdf_tools, |on, cx| {
        choices::change(cx, |choices| choices.pdf_tools = on);
    })
    .hint(t!(
        "Combine PDFs, change their pages, make them smaller or give them a password, from their menu"
    ))
    .sign(IconName::FileText)
}

/// The page's own rows.
pub(super) fn rows(cx: &App) -> Vec<Row> {
    let widgets = parts("widget", home::parts(), |choices| &mut choices.hidden_parts, cx);
    let sections = parts(
        "section",
        sidebar::sections(),
        |choices| &mut choices.hidden_sections,
        cx,
    );
    vec![
        language(cx),
        start(cx),
        start_folder(cx),
        new_tab_opens(cx),
        new_tabs(cx),
        rows::expander("widgets", t!("Widgets"), widgets)
            .hint(t!("What the home page shows"))
            .sign(IconName::LayoutDashboard),
        rows::expander("sections", t!("Sidebar"), sections)
            .hint(t!("The sections it has"))
            .sign(IconName::PanelLeft),
        context_menu(cx),
        pdf_tools(cx),
        rows::habit(
            "follow-new-tab",
            t!("Always switch to a newly opened tab"),
            |h| &mut h.follow_new_tab,
            cx,
        )
        .hint(t!("Otherwise it opens in the background"))
        .sign(IconName::SquarePlus),
        rows::habit(
            "tabs-by-use",
            t!("Ctrl+Tab goes to the tab used last"),
            |h| &mut h.tabs_by_use,
            cx,
        )
        .hint(t!("Hold Ctrl and press Tab again to go further back"))
        .sign(IconName::ArrowLeftRight),
        dates(cx),
    ]
}
