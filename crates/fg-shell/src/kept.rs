//! Settings → Advanced: the settings themselves. Export and import, the folder they are in, what can be taken over from
//! Files, and the way back to the first ones.

use crate::{extensions, first_settings, from_files, look, profiles};
use fg_views::settings::{First, KeptSlot};
use glint_explorer::core_bridge::Core;
use glint_explorer::persistence::{self, Unsaved};
use glint_explorer::{explorer, state};
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_model::location::Location;
use glint_model::paths::into_text;
use glint_views::components::settings::transfer::{Beside, Transfer};
use glint_views::components::settings::{CoreBackend, widgets};
use glint_views::dialogs;
use std::path::Path;
use std::sync::Arc;

/// Puts them in Settings.
pub(crate) fn init(cx: &mut App) {
    cx.set_global(Beside {
        name: look::IN_EXPORT,
        give: look::export,
        take: look::import,
    });
    cx.set_global(First(|| (first_settings(), look::Look::default())));
    cx.set_global(KeptSlot(|cx| {
        let backend = Arc::new(CoreBackend::new(cx.global::<Core>().app.clone()));
        let transfer = cx.new(|_| Transfer::new(backend));
        cx.new(|_| Kept { transfer }).into()
    }));
}

/// The section.
struct Kept {
    transfer: Entity<Transfer>,
}

/// The way to what Files has.
fn take_over(t: &theme::Tokens) -> AnyElement {
    let opens = widgets::button("kept-from-files", t!("Take over…"), Some(IconName::FileUp))
        .on_click(|_, window, cx| from_files::open(window, cx));
    widgets::setting_row(
        t!("Take over from Files"),
        Some(t!("Its tags with what has them, and its settings")),
        vec![opens.into_any_element()],
        t,
    )
    .into_any_element()
}

/// The way back from what came from Files, for as long as the app runs.
fn take_back(t: &theme::Tokens) -> AnyElement {
    let back = widgets::button("kept-take-back", t!("Undo"), Some(IconName::RotateCcw))
        .accessibility_label(t!("Undo the settings taken over from Files"))
        .on_click(|_, _, cx| cx.defer(from_files::take_back));
    widgets::setting_row(
        t!("Undo the settings taken over from Files"),
        Some(t!(
            "The layouts of folders too. Tags stay, and so does what you changed since then"
        )),
        vec![back.into_any_element()],
        t,
    )
    .into_any_element()
}

/// Where the settings are kept, and the button that opens the folder. None when Windows doesn't say where.
fn folder_row(t: &theme::Tokens, cx: &App) -> Option<AnyElement> {
    let folder = glint_core::host::PathResolver.app_data_dir().ok()?;
    let read_only = persistence::unsaved(cx).contains(&Unsaved::ReadOnly);
    // The path has a line of its own: it reads left to right in every language.
    let path = into_text(folder.clone());
    let hint: SharedString = if read_only {
        format!("{path}\n{}", t!("Changes won't be saved")).into()
    } else {
        path.into()
    };
    let open = widgets::button("kept-folder", t!("Open"), Some(IconName::FolderOpen))
        .accessibility_label(t!("Open the settings folder"))
        .on_click(move |_, _, cx| open_folder(&folder, cx));
    Some(widgets::setting_row(t!("Settings folder"), Some(hint), vec![open.into_any_element()], t).into_any_element())
}

/// Shows `folder` in a tab of its own.
fn open_folder(folder: &Path, cx: &mut App) {
    let folder = Location::from_path(folder);
    explorer::explorer(cx).update(cx, |tabs, cx| tabs.new_tab(Some(folder), cx));
}

/// Every setting as at the first start, which isn't Glint's.
pub(crate) fn reset(cx: &mut App) {
    state::update(cx, |settings| *settings = first_settings());
    look::change(&look::Look::default(), cx);
}

fn ask_to_reset(window: &mut Window, cx: &mut App) {
    dialogs::confirm(
        window,
        cx,
        t!("Reset settings"),
        t!("Reset all settings to their defaults? Your search history is kept."),
        t!("Reset"),
        dialogs::Question::Plain,
        |_, cx| reset(cx),
    );
}

impl Render for Kept {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let resets = widgets::button("kept-reset", t!("Reset"), Some(IconName::RotateCcw))
            .on_click(|_, window, cx| ask_to_reset(window, cx));
        let mut rows = vec![self.transfer.clone().into_any_element()];
        rows.extend(folder_row(&t, cx));
        if from_files::is_offered(cx) {
            rows.push(take_over(&t));
        }
        if from_files::can_take_back(cx) {
            rows.push(take_back(&t));
        }
        if profiles::can_here(cx) {
            let manage = widgets::button("kept-profiles", t!("Manage…"), Some(IconName::User))
                .on_click(|_, window, cx| profiles::manage(false, window, cx));
            let about = t!("Each has its own settings, tabs, pinned folders, tags and connections");
            let row = widgets::setting_row(t!("Profiles"), Some(about), vec![manage.into_any_element()], &t);
            rows.push(row.into_any_element());
        }
        if extensions::can_here(cx) {
            let manage = widgets::button("kept-extensions", t!("Manage…"), Some(IconName::Blocks))
                .on_click(|_, window, cx| extensions::manage(window, cx));
            let about = t!("More commands in the menus and more kinds of files in the preview");
            let row = widgets::setting_row(t!("Extensions"), Some(about), vec![manage.into_any_element()], &t);
            rows.push(row.into_any_element());
        }
        rows.push(
            widgets::setting_row(
                t!("Reset settings"),
                Some(t!("Restore every option to its default")),
                vec![resets.into_any_element()],
                &t,
            )
            .into_any_element(),
        );
        widgets::section("kept", t!("Settings"), None, rows, &t)
    }
}
