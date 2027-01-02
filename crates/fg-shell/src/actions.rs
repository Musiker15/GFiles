//! What the window's keys and buttons do: Glint's actions, which the list passes up to the window's root. They follow
//! `glint-ui/src/workspace/chrome/handlers.rs`; where Files does something else, Files' way holds (spec, 13).

use crate::commands::{self, RunCommand};
use crate::compact;
use crate::window::FilesWindow;
use crate::{
    compare, connections, drives, extensions, file_actions, keys, locked, network_drive, pairs, profiles, settings_tab,
};
use fg_views::choose_columns;
use fg_views::kept_tabs;
use fg_views::layout_menu::{LayoutAdaptive, can_map, choose_view, resize, toggle_adaptive, toggle_disk_usage};
use fg_views::network::NetworkPage;
use fg_views::settings;
use fg_views::sidebar::{self, Ask};
use fg_views::sort_menu::Pick;
use fg_views::tab_bar;
use fg_views::tab_search;
use fg_views::{choices, closing};
use glint_core::shell::Deleting;
use glint_explorer::explorer::{self, ClipboardMode, Explorer, NewItem, Tab};
use glint_explorer::platform::{secondary, tray};
use glint_explorer::state;
use glint_kit::actions;
use glint_kit::i18n::is_rtl;
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_model::entries::FileEntry;
use glint_model::location::Location;
use glint_model::merged;
use glint_model::mosaic::Side;
use glint_model::paths::into_text;
use glint_model::store::{Theme, ViewMode};
use glint_views::components::address_bar::AddressBar;
use glint_views::components::answer_bar::FocusName;
use glint_views::components::{disk_usage, hop, menus, palette, preview, time_machine};
use glint_views::{clipboard, dialogs, marking, notices};
use std::path::PathBuf;

type Root = Stateful<Div>;

/// Where someone finds out how GFiles works.
const HELP: &str = "https://github.com/Musiker15/GFiles/tree/main/docs";

/// Runs `act` on the explorer.
pub(crate) fn explorer(cx: &mut App, act: impl FnOnce(&mut Explorer, &mut Context<Explorer>)) {
    explorer::explorer(cx).update(cx, act);
}

fn selection(cx: &App) -> Vec<PathBuf> {
    explorer::explorer(cx).read(cx).selected_paths()
}

/// Puts all of them on the window's root.
pub(crate) fn on_root(root: Root, cx: &mut Context<FilesWindow>) -> Root {
    let root = tabs(root, cx);
    let root = moving(root, cx);
    let root = views(root, cx);
    let root = files(root, cx);
    let root = tools(root, cx);
    let root = marks(root, cx);
    let root = file_actions::on_root(root, cx);
    let root = switches(root, cx);
    let root = of_the_list(root, cx);
    of_files(root, cx)
}

fn tabs(root: Root, cx: &mut Context<FilesWindow>) -> Root {
    root.on_action(cx.listener(|_, _: &actions::NewTab, _, cx| explorer(cx, tab_bar::open_new)))
        // A window that answers a program's dialog has one tab, and closing it closes the dialog.
        .on_action(cx.listener(|this, _: &actions::CloseTab, window, cx| {
            if !this.cancel_dialog(cx) {
                kept_tabs::close_unless_pinned(None, window, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &FocusName, window, cx| {
            this.focus_name(window, cx);
        }))
        .on_action(cx.listener(|_, _: &actions::ReopenClosedTab, _, cx| explorer(cx, Explorer::reopen_closed_tab)))
        .on_action(cx.listener(|_, _: &actions::NextTab, window, cx| cycle_tab(1, window, cx)))
        .on_action(cx.listener(|_, _: &actions::PreviousTab, window, cx| cycle_tab(-1, window, cx)))
        .on_modifiers_changed(cx.listener(|_, event: &ModifiersChangedEvent, _, cx| {
            if !goes_on_cycling(event.modifiers) {
                explorer(cx, |e, _| e.end_tab_cycle());
            }
        }))
        .on_action(cx.listener(|_, tab: &actions::GoToTab, _, cx| {
            let nth = tab.index + 1;
            explorer(cx, |e, cx| e.select_tab(nth, cx));
        }))
        .on_action(cx.listener(|_, _: &actions::NewWindow, _, cx| explorer(cx, |e, cx| e.open_in_new_window(None, cx))))
        .on_action(cx.listener(|_, _: &actions::OpenSettings, window, cx| {
            settings_tab::open(None, window, cx);
        }))
        .on_action(cx.listener(|_, _: &actions::ShowShortcuts, window, cx| dialogs::shortcuts::open(window, cx)))
}

fn moving(root: Root, cx: &mut Context<FilesWindow>) -> Root {
    root.on_mouse_up(MouseButton::Navigate(NavigationDirection::Back), |_, _, cx| {
        explorer(cx, |e, cx| e.go_back(cx).detach());
    })
    .on_mouse_up(MouseButton::Navigate(NavigationDirection::Forward), |_, _, cx| {
        explorer(cx, |e, cx| e.go_forward(cx).detach());
    })
    .on_action(cx.listener(|_, _: &actions::Back, _, cx| explorer(cx, |e, cx| e.go_back(cx).detach())))
    .on_action(cx.listener(|_, _: &actions::BackOrUp, _, cx| explorer(cx, |e, cx| e.go_back_or_up(cx).detach())))
    .on_action(cx.listener(|_, _: &actions::Forward, _, cx| explorer(cx, |e, cx| e.go_forward(cx).detach())))
    .on_action(cx.listener(|_, _: &actions::Up, _, cx| explorer(cx, |e, cx| e.go_up(cx).detach())))
    .on_action(cx.listener(|this, _: &actions::Refresh, _, cx| this.refresh(cx)))
    .on_action(cx.listener(|this, _: &actions::FocusAddress, window, cx| {
        this.address(cx).update(cx, |bar, cx| bar.focus(window, cx));
    }))
    .on_action(cx.listener(|this, _: &keys::TypeAlias, window, cx| {
        let sign = glint_model::aliases::SIGN.to_string();
        this.address(cx).update(cx, |bar, cx| bar.type_from(&sign, window, cx));
    }))
    .on_action(cx.listener(|this, _: &actions::SearchHere, window, cx| {
        if let Some(settings) = settings::in_front(cx) {
            settings.update(cx, |settings, cx| settings.focus_search(window, cx));
            return;
        }
        this.address(cx).update(cx, |bar, cx| bar.focus_search(window, cx));
    }))
    .on_action(cx.listener(|_, _: &actions::GoToCopied, _, cx| {
        explorer(cx, |_, cx| Explorer::go_to_copied(cx).detach());
    }))
    .on_action(cx.listener(|_, _: &actions::ToggleHidden, _, cx| {
        state::update(cx, |settings| settings.show_hidden = !settings.show_hidden);
    }))
}

/// How the folder is shown (`Workspace::view_actions` and `tool_actions`).
fn views(root: Root, cx: &mut Context<FilesWindow>) -> Root {
    root.on_action(cx.listener(|_, _: &actions::ListView, _, cx| choose_view(ViewMode::List, cx)))
        .on_action(cx.listener(|_, _: &actions::GridView, _, cx| choose_view(ViewMode::Grid, cx)))
        .on_action(cx.listener(|_, _: &actions::NamesView, _, cx| choose_view(ViewMode::Names, cx)))
        .on_action(cx.listener(|_, _: &actions::CardsView, _, cx| choose_view(ViewMode::Cards, cx)))
        .on_action(cx.listener(|_, _: &actions::PhotosView, _, cx| choose_view(ViewMode::Photos, cx)))
        .on_action(cx.listener(|_, _: &actions::ColumnsView, _, cx| choose_view(ViewMode::Columns, cx)))
        .on_action(cx.listener(|_, _: &actions::TreeView, _, cx| choose_view(ViewMode::Tree, cx)))
        .on_action(cx.listener(|_, _: &LayoutAdaptive, _, cx| toggle_adaptive(cx)))
        .on_action(cx.listener(|_, _: &actions::FlatView, _, cx| {
            explorer(cx, |e, cx| e.toggle_flat_view(cx).detach());
        }))
        .on_action(cx.listener(|_, _: &actions::GridLarger, _, cx| resize(1, cx)))
        .on_action(cx.listener(|_, _: &actions::GridSmaller, _, cx| resize(-1, cx)))
        .on_action(cx.listener(|_, _: &actions::GridReset, _, cx| resize(0, cx)))
        .on_action(cx.listener(|_, _: &actions::FreezeOrder, _, cx| explorer(cx, |e, cx| e.toggle_frozen(None, cx))))
        .on_action(cx.listener(|_, _: &actions::ChooseColumns, window, cx| choose_columns::open(window, cx)))
        .on_action(cx.listener(|_, _: &actions::DiskUsage, _, cx| toggle_disk_usage(cx)))
        .on_action(cx.listener(|_, _: &actions::ToggleTimeMachine, _, cx| toggle_time_machine(cx)))
        .on_action(cx.listener(|_, _: &actions::DualPane, window, cx| pairs::toggle(window, cx)))
        .on_action(cx.listener(|_, _: &actions::OtherPane, _, cx| explorer(cx, Explorer::switch_pane)))
        .on_action(cx.listener(|_, _: &actions::ComparePanes, window, cx| pairs::compare(window, cx)))
        .on_action(cx.listener(|_, _: &actions::CompareFiles, window, cx| compare::selected(window, cx)))
        .on_action(cx.listener(|_, _: &actions::SwapPanes, _, cx| explorer(cx, Explorer::swap_panes)))
        .on_action(cx.listener(|_, _: &keys::SplitVertically, window, cx| pairs::split(Axis::Horizontal, window, cx)))
        .on_action(cx.listener(|_, _: &keys::SplitHorizontally, window, cx| pairs::split(Axis::Vertical, window, cx)))
        .on_action(cx.listener(|_, _: &keys::ClosePane, _, cx| pairs::close(true, cx)))
        .on_action(cx.listener(|_, _: &actions::ArrangePanes, _, cx| explorer(cx, Explorer::arrange_next)))
        .on_action(cx.listener(|_, _: &actions::ZoomPane, _, cx| {
            explorer(cx, |e, cx| e.zoom_pane(e.active_pane(), cx));
        }))
        .on_action(cx.listener(|_, action: &actions::GoToPane, _, cx| {
            let side = read_side(action.side);
            explorer(cx, |e, cx| e.focus_toward(side, cx));
        }))
        .on_action(cx.listener(|_, action: &actions::MovePane, _, cx| {
            let side = read_side(action.side);
            explorer(cx, |e, cx| e.move_pane(side, cx));
        }))
        .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.escape(event, window, cx)))
}

/// The side as it is read, of one as it is seen (`glint-ui`'s `chrome/handlers.rs`).
fn read_side(seen: Side) -> Side {
    if is_rtl() { seen.mirrored() } else { seen }
}

/// Time Machine, or back to the files (`Workspace::toggle_time_machine`).
fn toggle_time_machine(cx: &mut App) {
    if can_map(cx) {
        let tab = explorer::explorer(cx).read(cx).active_tab_id();
        disk_usage::set(cx, tab, false);
        time_machine::toggle(cx, tab);
    }
}

impl FilesWindow {
    /// Escape that nothing in the window used (`glint-ui/src/workspace/chrome/escape.rs`): out of a search, else out of
    /// the map or Time Machine, else out of the program's dialog that the window answers. Files leaves it at that; Glint
    /// would minimize the window.
    fn escape(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key != "escape" || event.keystroke.modifiers.modified() || event.is_held {
            return;
        }
        // A dialog and a menu are over the window even when the keyboard is still in it.
        if window.has_active_dialog(cx) || menus::showing(cx) {
            return;
        }
        // What is dragged stays where it was.
        if cx.stop_active_drag(window) {
            cx.stop_propagation();
            return;
        }
        let model = explorer::explorer(cx).read(cx);
        let tab = model.active_tab_id();
        let searching = model
            .active_tab()
            .is_some_and(|tab| tab.find.is_some() || !tab.filter.is_empty());
        if searching {
            explorer(cx, Explorer::clear_find);
        } else if disk_usage::shows(cx, tab) || time_machine::shows(cx, tab) {
            disk_usage::set(cx, tab, false);
            time_machine::set(cx, tab, false);
        } else if !self.give_up_dialog(window, cx) {
            return;
        }
        cx.stop_propagation();
    }
}

fn files(root: Root, cx: &mut Context<FilesWindow>) -> Root {
    let copy = |mode: ClipboardMode, cx: &mut App| {
        let paths = selection(cx);
        explorer(cx, |e, cx| e.copy_to_clipboard(paths, mode, cx).detach());
    };
    root.on_action(cx.listener(move |_, _: &actions::Copy, _, cx| copy(ClipboardMode::Copy, cx)))
        .on_action(cx.listener(move |_, _: &actions::Cut, _, cx| copy(ClipboardMode::Cut, cx)))
        .on_action(cx.listener(|_, _: &actions::Paste, _, cx| explorer(cx, |e, cx| e.paste(None, cx).detach())))
        .on_action(cx.listener(|_, _: &actions::CopyPath, window, cx| copy_paths(window, cx)))
        .on_action(cx.listener(|_, _: &actions::Delete, _, cx| delete(Deleting::ToRecycleBin, cx)))
        .on_action(cx.listener(|_, _: &actions::DeletePermanently, _, cx| delete(Deleting::ForGood, cx)))
        .on_action(cx.listener(|_, _: &actions::Rename, _, cx| explorer(cx, |e, cx| e.begin_rename(None, cx))))
        .on_action(cx.listener(|_, _: &actions::BatchRename, _, cx| explorer(cx, Explorer::batch_rename)))
        .on_action(cx.listener(|_, _: &actions::Undo, _, cx| explorer(cx, |e, cx| e.undo(None, cx).detach())))
        .on_action(cx.listener(|_, _: &keys::Redo, _, cx| explorer(cx, |e, cx| e.redo(cx).detach())))
        .on_action(cx.listener(|_, _: &actions::NewFolder, _, cx| {
            explorer(cx, |e, cx| e.new_item(NewItem::Folder, cx).detach());
        }))
        .on_action(cx.listener(|_, _: &actions::Properties, window, cx| properties(window, cx)))
        .on_action(cx.listener(|_, _: &keys::WindowsProperties, window, cx| windows_properties(window, cx)))
        .on_action(cx.listener(|_, _: &actions::QuickLook, window, cx| preview::quick_look::toggle(window, cx)))
}

/// What opens over the files (`Workspace::tool_actions`).
fn tools(root: Root, cx: &mut Context<FilesWindow>) -> Root {
    root.on_action(cx.listener(|_, _: &actions::CommandPalette, window, cx| palette::toggle(window, cx)))
        .on_action(cx.listener(|this, _: &actions::HopMode, window, cx| hop::toggle(&this.hop, window, cx)))
        .on_action(cx.listener(|_, _: &actions::CleanUp, window, cx| clean_up(window, cx)))
        .on_action(cx.listener(|this, _: &actions::ToggleBasket, window, cx| this.toggle_shelf(window, cx)))
        .on_action(cx.listener(|_, _: &keys::CopyShelfHere, window, cx| {
            FilesWindow::menu_command(&menus::MenuEvent::BasketCopy, window, cx);
        }))
        .on_action(cx.listener(|_, _: &keys::MoveShelfHere, window, cx| {
            FilesWindow::menu_command(&menus::MenuEvent::BasketMove, window, cx);
        }))
        .on_action(cx.listener(|_, _: &actions::AddToBasket, _, cx| {
            // The Shelf keeps paths as text.
            let paths: Vec<String> = selection(cx).into_iter().map(into_text).collect();
            if !paths.is_empty() {
                FilesWindow::add_to_basket(&paths, cx);
            }
        }))
}

/// Labels, tags and comments of what is selected (`Workspace::mark_actions`).
fn marks(root: Root, cx: &mut Context<FilesWindow>) -> Root {
    root.on_action(cx.listener(|_, label: &actions::LabelSelection, window, cx| {
        marking::label_selection(label.index, window, cx);
    }))
    .on_action(cx.listener(|_, _: &actions::ClearLabel, window, cx| marking::clear_label(window, cx)))
    .on_action(cx.listener(|_, _: &actions::EditTags, window, cx| marking::edit_tags(window, cx)))
    .on_action(cx.listener(|_, _: &actions::EditComment, window, cx| marking::edit_comment(window, cx)))
}

/// Clean up for the folder shown, or a notice saying why it can't look there (`Workspace::clean_up`).
fn clean_up(window: &mut Window, cx: &mut App) {
    let shown = explorer::explorer(cx).read(cx).active_tab().map(|tab| {
        let in_archive = tab.archive().is_some();
        let shut = tab.is_closed();
        // It moves what it finds to the Recycle Bin, so a place that can't take that can't run it either.
        let read_only = in_archive || shut || (tab.is_recycle_bin() && tab.find.is_none());
        let place = match &tab.location {
            Location::Disk(folder) => Location::from_path(merged::target(folder)),
            other => other.clone(),
        };
        let why = menus::why_not_clean_up(&place, in_archive, shut, read_only);
        (place, why)
    });
    let why = match shown {
        Some((place, None)) => {
            dialogs::cleanup::open(window, cx, &place);
            return;
        }
        Some((_, Some(why))) => why,
        None => menus::NoCleanup::NotAFolder,
    };
    window.push_notification(Notification::info(why.reason()).title(t!("Clean up")), cx);
}

/// The commands Files has beside Glint's ([`keys`]).
fn of_files(root: Root, cx: &mut Context<FilesWindow>) -> Root {
    root.on_action(cx.listener(|this, _: &keys::ToggleSidebar, _, cx| this.toggle_sidebar(cx)))
        .on_action(cx.listener(|_, _: &keys::ToggleToolbar, _, cx| {
            choices::change(cx, |choices| choices.toolbar = !choices.toolbar);
        }))
        .on_action(cx.listener(|_, _: &actions::TogglePreview, _, cx| preview::toggle_pane(cx)))
        .on_action(cx.listener(|_, _: &keys::CopyPathQuoted, window, cx| {
            let quoted: Vec<String> = paths_to_copy(cx).iter().map(|path| format!("\"{path}\"")).collect();
            if !quoted.is_empty() {
                clipboard::copy_paths(&quoted, window, cx);
            }
        }))
        .on_action(cx.listener(|_, _: &keys::PasteIntoSelection, _, cx| paste_into_selection(cx)))
        .on_action(cx.listener(|_, _: &keys::TogglePinTab, _, cx| kept_tabs::toggle_pin(cx)))
        .on_action(cx.listener(|_, _: &keys::RenameTab, window, cx| kept_tabs::ask_name(None, window, cx)))
        .on_action(cx.listener(|_, _: &keys::DuplicateTab, _, cx| {
            explorer(cx, |e, cx| e.duplicate_tab(e.lead_of(e.active_tab_id()), cx));
        }))
        .on_action(cx.listener(|_, _: &keys::CloseAllTabs, window, cx| close_all(window, cx)))
        .on_action(cx.listener(|_, _: &keys::CloseOtherTabs, _, cx| {
            explorer(cx, |e, cx| e.close_other_tabs(e.lead_of(e.active_tab_id()), cx));
        }))
        .on_action(cx.listener(|_, _: &keys::OpenTerminal, window, cx| open_terminal(window, cx)))
        .on_action(cx.listener(|_, _: &keys::ConnectToServer, window, cx| {
            connections::asked(&Ask::Add, window, cx);
        }))
        .on_action(cx.listener(|_, _: &keys::MapNetworkDrive, window, cx| network_drive::open(window, cx)))
        .on_action(cx.listener(|_, _: &keys::LockFolders, window, cx| locked::lock_all(window, cx)))
        .on_action(cx.listener(|_, _: &keys::NewProfile, window, cx| profiles::manage(true, window, cx)))
        .on_action(cx.listener(|_, _: &keys::SearchTabs, window, cx| tab_search::open(window, cx)))
        .on_action(cx.listener(|_, _: &keys::ManageProfiles, window, cx| profiles::manage(false, window, cx)))
        .on_action(cx.listener(|_, _: &keys::ManageExtensions, window, cx| extensions::manage(window, cx)))
        .on_action(cx.listener(|_, _: &keys::FormatDrive, window, cx| drives::format_shown(window, cx)))
        .on_action(cx.listener(|_, _: &keys::CleanUpDrive, _, cx| drives::clean_up_shown(cx)))
        .on_action(cx.listener(|this, _: &keys::ToggleFullScreen, window, _| {
            // A dialog's window keeps its size for the next one, which would then fill the screen.
            if this.answers.is_none() {
                window.toggle_fullscreen();
            }
        }))
}

/// Files' commands for the settings, and those that open something of the app's own.
fn switches(root: Root, cx: &mut Context<FilesWindow>) -> Root {
    root.on_action(cx.listener(|_, run: &RunCommand, window, cx| commands::run(run.code, window, cx)))
        .on_action(cx.listener(|this, _: &keys::ToggleFilterBar, window, cx| this.toggle_filter_bar(window, cx)))
        .on_action(cx.listener(|_, _: &keys::ToggleSideTabs, _, cx| {
            choices::change(cx, |choices| choices.side_tabs = !choices.side_tabs);
        }))
        .on_action(cx.listener(|_, _: &keys::ToggleDotFiles, _, cx| {
            choices::change(cx, |choices| choices.habits.dot_files = !choices.habits.dot_files);
        }))
        .on_action(cx.listener(|_, _: &keys::ToggleExtensions, _, cx| {
            choices::change(cx, |choices| choices.habits.extensions = !choices.habits.extensions);
        }))
        .on_action(cx.listener(|_, _: &keys::SetLightTheme, _, cx| set_theme(Theme::Light, cx)))
        .on_action(cx.listener(|_, _: &keys::SetDarkTheme, _, cx| set_theme(Theme::Dark, cx)))
        .on_action(cx.listener(|_, _: &keys::SetWindowsTheme, _, cx| set_theme(Theme::System, cx)))
        .on_action(cx.listener(|_, _: &keys::SwitchTheme, _, cx| {
            let dark = theme::tokens(cx).dark;
            set_theme(if dark { Theme::Light } else { Theme::Dark }, cx);
        }))
        .on_action(cx.listener(|_, _: &keys::CustomizeToolbar, window, cx| customize_toolbar(window, cx)))
        .on_action(cx.listener(|_, _: &keys::OpenHelp, _, cx| cx.open_url(HELP)))
        .on_action(cx.listener(|_, _: &keys::CloseTabsLeft, _, cx| {
            explorer(cx, |e, cx| tab_bar::close_beside(None, !is_rtl(), e, cx));
        }))
        .on_action(cx.listener(|_, _: &keys::CloseTabsRight, _, cx| {
            explorer(cx, |e, cx| tab_bar::close_beside(None, is_rtl(), e, cx));
        }))
        .on_action(cx.listener(|_, _: &keys::ToggleCompact, window, cx| compact::set(!compact::is_on(), window, cx)))
        .on_action(cx.listener(|_, _: &keys::EnterCompact, window, cx| compact::set(true, window, cx)))
        .on_action(cx.listener(|_, _: &keys::ExitCompact, window, cx| compact::set(false, window, cx)))
}

/// The first window keeps the toolbar, so a later one sends there: to the page with the button for it.
fn customize_toolbar(window: &mut Window, cx: &mut App) {
    if secondary::is_secondary() {
        secondary::open_main_settings(window, cx, Some("settings-context-menu"));
    } else {
        fg_views::toolbar::customize(window, cx);
    }
}

/// What the list does itself while it has the keyboard, for a button of the toolbar and for a key that works anywhere.
fn of_the_list(root: Root, cx: &mut Context<FilesWindow>) -> Root {
    root.on_action(cx.listener(|_, _: &actions::SelectAll, _, cx| Pick::All.run(cx)))
        .on_action(cx.listener(|_, _: &actions::OpenItem, _, cx| {
            explorer(cx, |e, cx| e.open_selection(e.active_pane(), cx));
        }))
        .on_action(cx.listener(|_, _: &actions::OpenInNewTab, _, cx| {
            explorer(cx, |e, cx| {
                let chosen = e.active_tab().map(|tab| tab.rows.chosen(&tab.selection));
                let folders = chosen.into_iter().flatten().filter(|entry| entry.dir);
                let folders: Vec<_> = folders.map(|entry| Location::from_path(&entry.path)).collect();
                for folder in folders {
                    e.open_in_new_tab(folder, cx);
                }
            });
        }))
        .on_action(cx.listener(|this, _: &actions::FitColumns, window, cx| this.fit_columns(window, cx)))
}

/// Ctrl+Tab, or whatever stands for it. Without a key held there is nothing to let go of, and it is done at once.
fn cycle_tab(step: isize, window: &Window, cx: &mut App) {
    let goes_on = goes_on_cycling(window.modifiers());
    explorer(cx, |e, cx| {
        e.cycle_tab(step, cx);
        if !goes_on {
            e.end_tab_cycle();
        }
    });
}

/// Whether a key is held that Ctrl+Tab can go on with. Shift alone only turns it around.
fn goes_on_cycling(held: Modifiers) -> bool {
    held.control || held.alt || held.platform
}

fn set_theme(theme: Theme, cx: &mut App) {
    state::update(cx, |settings| settings.theme = theme);
}

/// Closes the window. Where the app runs on without one, its tabs go too, and the next window begins on the home page.
fn close_all(window: &mut Window, cx: &mut App) {
    if tray::keep_running() {
        explorer(cx, |e, cx| {
            e.new_tab(Some(Location::default()), cx);
            e.close_other_tabs(e.lead_of(e.active_tab_id()), cx);
        });
    }
    closing::close(window, cx);
}

/// Pastes into the one folder that is selected, or into the folder shown with nothing selected, as Files does
/// (`FileSystem/PasteItemToSelectionAction.cs:43-75`). With a file or several items selected it does nothing.
fn paste_into_selection(cx: &mut App) {
    explorer(cx, |e, cx| {
        let Some(tab) = e.active_tab() else { return };
        let chosen = tab.rows.chosen(&tab.selection);
        let dest = match chosen.as_slice() {
            [] => None,
            [folder] if folder.dir => Some(folder.path.clone()),
            _ => return,
        };
        e.paste(dest.as_deref(), cx).detach();
    });
}

/// A terminal window in the folder shown.
fn open_terminal(window: &mut Window, cx: &mut App) {
    let folder = explorer::explorer(cx)
        .read(cx)
        .active_tab()
        .filter(|tab| tab.shows_a_folder())
        .map(|tab| merged::target(&tab.location.to_path_buf()));
    if let Some(folder) = folder {
        let opening = glint_core::shell::open_terminal(folder);
        notices::report(t!("Couldn't open a terminal"), opening, window, cx);
    }
}

/// What to select once the selection is deleted, as File Explorer does: the row after it, or else before it
/// (`Workspace::after_deleting`).
fn after_deleting(tab: &Tab) -> Option<PathBuf> {
    tab.rows.beside(&tab.selection).map(|entry| entry.path.clone())
}

/// Deletes the selection; in the Recycle Bin, for good and asked first (`Workspace::delete_selection`).
fn delete(how: Deleting, cx: &mut App) {
    let paths = selection(cx);
    if paths.is_empty() {
        return;
    }
    explorer(cx, |e, cx| {
        let Some(tab) = e.active_tab() else { return };
        let next = after_deleting(tab);
        if tab.is_recycle_bin() {
            let entries: Vec<FileEntry> = tab.rows.chosen(&tab.selection).into_iter().cloned().collect();
            e.purge_recycled(&entries, next.as_deref(), cx);
        } else {
            e.delete_paths(paths, how, next, cx).detach();
        }
    });
}

/// The selection's paths as text, or the folder's with nothing selected (`Workspace::copy_paths`).
fn paths_to_copy(cx: &App) -> Vec<String> {
    let mut paths: Vec<String> = selection(cx).into_iter().map(into_text).collect();
    if paths.is_empty() {
        let explorer = explorer::explorer(cx).read(cx);
        let folder = explorer
            .active_tab()
            .filter(|tab| tab.find.is_none() && tab.location.is_folder_path())
            .map(|tab| tab.location.text().into_owned());
        paths.extend(folder);
    }
    paths
}

/// Puts them on the clipboard, one to a line.
fn copy_paths(window: &mut Window, cx: &mut App) {
    let paths = paths_to_copy(cx);
    if !paths.is_empty() {
        clipboard::copy_paths(&paths, window, cx);
    }
}

/// The items whose properties are asked for: the selected ones, or the folder shown
/// (`Workspace::properties_of_selection`). None in an archive and in the Recycle Bin.
fn asked_about(cx: &App) -> Vec<PathBuf> {
    let explorer = explorer::explorer(cx).read(cx);
    if explorer.archive_of(None).is_some() || explorer.active_tab().is_some_and(Tab::is_recycle_bin) {
        return Vec::new();
    }
    let selected = selection(cx);
    if !selected.is_empty() {
        return selected;
    }
    let shown = explorer.active_tab().filter(|tab| tab.shows_a_folder());
    shown.map(|tab| tab.location.to_path_buf()).into_iter().collect()
}

/// The properties of all of them in one window.
fn properties(window: &mut Window, cx: &mut App) {
    menus::ask_for_properties(asked_about(cx), window, cx);
}

/// Windows' properties of the first.
fn windows_properties(window: &mut Window, cx: &mut App) {
    if let Some(path) = asked_about(cx).first() {
        menus::show_properties(path, window, cx);
    }
}

impl FilesWindow {
    /// Shows or hides the sidebar.
    pub(crate) fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_shown = !self.sidebar_shown;
        sidebar::set_shown(cx, self.sidebar_shown);
        cx.notify();
    }

    /// Reads the folder shown again; on the home page, what it shows.
    pub(crate) fn refresh(&mut self, cx: &mut Context<Self>) {
        if Self::shows_home(cx) {
            if let Some(home) = self.active_views(cx).map(|views| views.home.clone()) {
                home.update(cx, fg_views::home::HomePage::read);
            }
            explorer(cx, |e, cx| e.refresh_drives(cx).detach());
        } else if Self::shows_a_page(cx) {
            NetworkPage::refresh(cx);
        } else {
            self.address(cx).update(cx, AddressBar::refresh);
            crate::on_disk::refresh(cx);
        }
    }

    pub(crate) fn address(&self, cx: &App) -> Entity<AddressBar> {
        self.nav.read(cx).address().clone()
    }
}
