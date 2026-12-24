//! Settings → Info: what this app is and whose work is in it, and the sheet of keys. Glint leaves the page to the app,
//! through its [`AboutSlot`]. The rows about updates are the updater's.

use crate::{NAME, REPOSITORY};
use glint_kit::kit::prelude::*;
use glint_kit::{actions, t, theme};
use glint_updater::Updater;
use glint_views::components::settings::{AboutSlot, widgets};
use gpui_kit::{Image, ImageFormat};
use std::sync::{Arc, LazyLock};

/// The logo as a picture GPUI draws.
static LOGO: LazyLock<Arc<Image>> = LazyLock::new(|| {
    let svg = include_bytes!("../../../assets/logo/GFiles-48.svg");
    Arc::new(Image::from_bytes(ImageFormat::Svg, svg.to_vec()))
});

/// Puts the page in Settings.
pub(crate) fn init(cx: &mut App) {
    cx.set_global(AboutSlot(|_, _, cx| cx.new(|_| About::default()).into()));
}

/// The page.
#[derive(Default)]
struct About {
    /// What looks for updates, once there is one, and what redraws the page as that changes.
    updater: Option<(Entity<Updater>, Subscription)>,
}

impl About {
    /// Watches the updater, as soon as there is one.
    fn attach(&mut self, cx: &mut Context<Self>) {
        if self.updater.is_none() {
            self.updater = glint_updater::try_shared(cx).map(|updater| {
                let watching = cx.observe(&updater, |_, _, cx| cx.notify());
                (updater, watching)
            });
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

impl Render for About {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.attach(cx);
        let t = theme::tokens(cx).clone();
        let updater = self.updater.as_ref().map(|(updater, _)| updater);
        let shortcuts = widgets::button("about-shortcuts", t!("Show"), Some(IconName::Keyboard))
            .on_click(|_, window, cx| window.dispatch_action(Box::new(actions::ShowShortcuts), cx));
        let mut rows = vec![identity(&t)];
        // A second window has no updater: the first one looks.
        if updater.is_some() {
            rows.push(glint_updater::update_row(updater, false, &t, cx));
            rows.extend(glint_updater::auto_row(updater, false, &t, cx));
        }
        rows.push(
            widgets::setting_row(
                t!("Keyboard shortcuts"),
                Some(t!("Every one on a sheet: F1 or Ctrl+/ anywhere")),
                vec![shortcuts.into_any_element()],
                &t,
            )
            .into_any_element(),
        );
        widgets::section("about", t!("About"), None, rows, &t)
    }
}
