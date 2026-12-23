//! Settings → Info: what this app is and whose work is in it, the sheet of keys, the settings file, what can be taken over
//! from Files, and Reset. Glint leaves the page to the app, through its [`AboutSlot`]. Updates come with the installer.

use crate::{NAME, first_start, from_files};
use glint_explorer::persistence::{self, Unsaved};
use glint_explorer::{explorer, state};
use glint_kit::kit::prelude::*;
use glint_kit::{actions, t, theme};
use glint_model::location::Location;
use glint_model::paths::into_text;
use glint_views::components::settings::transfer::Transfer;
use glint_views::components::settings::{AboutSlot, Backend, widgets};
use glint_views::dialogs;
use gpui_kit::{Image, ImageFormat};
use std::path::Path;
use std::sync::{Arc, LazyLock};

const REPOSITORY: &str = "https://github.com/Musiker15/GFiles";

/// The logo as a picture GPUI draws.
static LOGO: LazyLock<Arc<Image>> = LazyLock::new(|| {
    let svg = include_bytes!("../../../assets/logo/GFiles-48.svg");
    Arc::new(Image::from_bytes(ImageFormat::Svg, svg.to_vec()))
});

/// Puts the page in Settings.
pub(crate) fn init(cx: &mut App) {
    cx.set_global(AboutSlot(|backend, _, cx| cx.new(|cx| About::new(backend, cx)).into()));
}

/// The page.
struct About {
    transfer: Entity<Transfer>,
}

impl About {
    fn new(backend: Arc<dyn Backend>, cx: &mut Context<Self>) -> Self {
        Self {
            transfer: cx.new(|_| Transfer::new(backend)),
        }
    }
}

/// Whose work is in it.
pub(crate) fn thanks() -> SharedString {
    // As a part of the text: a text's own "Glint" becomes this app's name.
    t!(
        "Built on {engine} by Shadi Saadi, after the design of Files. Both are open source.",
        engine = "Glint"
    )
}

/// The logo, the name, the version, and the way to the repository.
fn identity(t: &theme::Tokens) -> AnyElement {
    let small = || div().text_size(theme::size::XS).text_color(t.muted_foreground);
    row_start()
        .gap(space(3.))
        .px(space(4.))
        .py(space(4.))
        .child(img(LOGO.clone()).size(space(11.)).flex_none())
        .child(
            col()
                .flex_1()
                .min_w_0()
                .align_start()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(NAME))
                .child(small().child(t!("Version {version}", version = env!("CARGO_PKG_VERSION"))))
                .child(small().child(thanks())),
        )
        .child(
            widgets::button("about-github", t!("GitHub"), Some(IconName::ExternalLink))
                .on_click(|_, _, cx| cx.open_url(REPOSITORY)),
        )
        .into_any_element()
}

/// The way to what Files has.
fn take_over(t: &theme::Tokens) -> AnyElement {
    let opens = widgets::button("about-from-files", t!("Take over…"), Some(IconName::FileUp))
        .on_click(|_, window, cx| from_files::open(window, cx));
    widgets::setting_row(
        t!("Take over from Files"),
        Some(t!("Its tags with what has them, and its settings")),
        vec![opens.into_any_element()],
        t,
    )
    .into_any_element()
}

/// Opens the sheet of keys in place of Settings, which would lie over it.
fn show_shortcuts(window: &mut Window, cx: &mut App) {
    window.close_dialog(cx);
    window.defer(cx, |window, cx| {
        window.dispatch_action(Box::new(actions::ShowShortcuts), cx);
    });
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
    let open = widgets::button("about-folder", t!("Open"), Some(IconName::FolderOpen))
        .accessibility_label(t!("Open the settings folder"))
        .on_click(move |_, window, cx| open_folder(&folder, window, cx));
    Some(widgets::setting_row(t!("Settings folder"), Some(hint), vec![open.into_any_element()], t).into_any_element())
}

/// Closes Settings, and shows `folder` in a tab of its own.
fn open_folder(folder: &Path, window: &mut Window, cx: &mut App) {
    window.close_dialog(cx);
    let folder = Location::from_path(folder);
    explorer::explorer(cx).update(cx, |tabs, cx| tabs.new_tab(Some(folder), cx));
}

/// Every setting as at the first start, which isn't Glint's.
pub(crate) fn reset(cx: &mut App) {
    state::update(cx, |settings| *settings = persistence::first_settings());
    first_start(cx);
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

impl Render for About {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let shortcuts = widgets::button("about-shortcuts", t!("Show"), Some(IconName::Keyboard))
            .on_click(|_, window, cx| show_shortcuts(window, cx));
        let resets = widgets::button("about-reset", t!("Reset"), Some(IconName::RotateCcw))
            .on_click(|_, window, cx| ask_to_reset(window, cx));
        let mut rows = vec![
            identity(&t),
            widgets::setting_row(
                t!("Keyboard shortcuts"),
                Some(t!("Every one on a sheet: F1 or Ctrl+/ anywhere")),
                vec![shortcuts.into_any_element()],
                &t,
            )
            .into_any_element(),
        ];
        rows.extend(folder_row(&t, cx));
        rows.push(self.transfer.clone().into_any_element());
        if from_files::is_offered(cx) {
            rows.push(take_over(&t));
        }
        rows.push(
            widgets::setting_row(
                t!("Reset settings"),
                Some(t!("Restore every option above to its default")),
                vec![resets.into_any_element()],
                &t,
            )
            .into_any_element(),
        );
        widgets::section("about", t!("About"), None, rows, &t)
    }
}
