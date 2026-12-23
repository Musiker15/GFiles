//! The home page's own menus: the one of the page, which chooses its parts, and the one of a file.

use super::{HomeEvent, HomePage, PARTS, Part};
use crate::choices;
use glint_explorer::explorer::{self, ClipboardMode};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_views::components::menus::{self, Entry, MenuEvent, MenuViewEvent, Node, OpenMenu, Opens, Run, send_to};
use std::path::{Path, PathBuf};

/// What a row of these menus asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Wish {
    /// This part shown, or not any more.
    Turn(Part),
    Refresh,
    Settings,
    Copy(PathBuf),
    /// Out of the list of recent files.
    Forget(PathBuf),
    /// All of them.
    Clear,
    Properties(PathBuf),
}

/// The page's menu.
fn page_rows(cx: &App) -> Vec<Node> {
    let parts = PARTS.into_iter().map(|part| {
        Some(
            Entry::pick(part.title(), IconName::LayoutGrid, Wish::Turn(part))
                .checked(part.is_shown(cx))
                .node(),
        )
    });
    vec![
        Node::menu(t!("Widgets"), IconName::LayoutGrid, parts.collect()),
        Entry::pick(t!("Refresh"), IconName::RotateCw, Wish::Refresh).node(),
        Entry::pick(t!("Settings"), IconName::Settings, Wish::Settings).node(),
    ]
}

/// The menu of the file at `path`, in Files' order (`RecentFilesWidgetViewModel.cs:75-135`), with what the list of
/// recent files adds to it where it is `recent`.
pub(super) fn file_rows(path: &Path, recent: bool) -> Vec<Node> {
    let owned = path.to_path_buf();
    let mut rows = vec![
        Entry::pick(t!("Copy"), IconName::Copy, Wish::Copy(owned.clone())).node(),
        Entry::ask(
            t!("Open with…"),
            IconName::AppWindow,
            MenuEvent::OpenWithPicker { path: owned.clone() },
        )
        .node(),
    ];
    if recent {
        let [forget, clear] = Wish::of_recent(path);
        rows.push(Entry::pick(t!("Remove from Recent"), IconName::ClockArrowLeft, forget).node());
        rows.push(Entry::pick(t!("Clear recent files…"), IconName::Trash, clear).node());
    }
    rows.push(
        Entry::ask(
            t!("Open file location"),
            IconName::FolderInput,
            MenuEvent::OpenFileLocation { path: owned.clone() },
        )
        .node(),
    );
    rows.push(send_to::menu(std::slice::from_ref(&owned), None));
    rows.push(Entry::pick(t!("Properties"), IconName::Info, Wish::Properties(owned)).node());
    rows
}

impl HomePage {
    pub(super) fn show_menu(
        &mut self,
        rows: Vec<Node>,
        name: SharedString,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = Some(OpenMenu::open(rows, name, at, Opens::Down, window, cx, Self::heard));
        cx.notify();
    }

    pub(super) fn open_page_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.show_menu(page_rows(cx), t!("Home page menu"), at, window, cx);
    }

    fn heard(&mut self, event: MenuViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        cx.notify();
        let MenuViewEvent::Chose(run) = event else { return };
        if let Run::Ask(event) = run {
            return menus::run(event, cx);
        }
        let Some(wish) = run.picked::<Wish>().cloned() else {
            return;
        };
        match wish {
            Wish::Turn(part) => {
                let shown = part.is_shown(cx);
                choices::change(cx, |choices| {
                    if shown {
                        choices.hidden_parts.insert(part.key().into());
                    } else {
                        choices.hidden_parts.remove(part.key());
                    }
                });
            }
            Wish::Refresh => self.read(cx),
            Wish::Settings => cx.emit(HomeEvent::Settings(None)),
            Wish::Copy(path) => explorer::explorer(cx).update(cx, |e, cx| {
                e.copy_to_clipboard(vec![path], ClipboardMode::Copy, cx).detach();
            }),
            Wish::Forget(path) => Self::forget(path, cx),
            Wish::Clear => Self::ask_to_clear(window, cx),
            Wish::Properties(path) => menus::ask_for_properties(vec![path], window, cx),
        }
    }
}
