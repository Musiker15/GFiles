//! The window's layout, roughly as Files v4.4 lays it out: tabs at the top, a toolbar with the path under them,
//! the sidebar at the start edge, Glint's details list in the content area, a status bar at the foot. A spike:
//! sizes are by eye, the controls are placeholders, and the whole of it is replaced in stage 1.

use glint_explorer::explorer;
use glint_kit::kit::prelude::*;
use glint_kit::theme::Tokens;
use glint_kit::{i18n, t, theme};
use glint_views::components::file_list::FileList;

/// The title bar's height, which the tabs sit in.
const TAB_BAR_HEIGHT: f32 = 40.;
/// The toolbar's height.
const TOOLBAR_HEIGHT: f32 = 48.;
/// The sidebar's width.
const SIDEBAR_WIDTH: f32 = 240.;
/// The status bar's height.
const STATUS_HEIGHT: f32 = 32.;
/// The content area's outer corner.
const CONTENT_RADIUS: f32 = 8.;

/// The sidebar's fixed entries in this spike, as Files lists them first.
const PLACES: [&str; 5] = ["Home", "Desktop", "Downloads", "Documents", "Drives"];

/// The window's content: the regions around the list of pane 0.
pub struct Shell {
    list: Entity<FileList>,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    /// The shell with a details list on the explorer's first pane. It draws again whenever the explorer or the theme
    /// changes, and follows Windows between light and dark.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let list = cx.new(|cx| FileList::new(0, window, cx));
        let explorer = explorer::explorer(cx);
        let subscriptions = vec![
            cx.observe(&explorer, |_, _, cx| cx.notify()),
            // Windows switched between light and dark: the "System" theme follows it, as in Glint's workspace.
            window.observe_window_appearance(|_, cx| theme::on_appearance_changed(cx)),
            // The theme changed (the setting, Windows' accent, Mica): the window's material follows, and it redraws.
            cx.observe_global_in::<theme::GlintTheme>(window, |_, window, cx| {
                window.set_background_appearance(theme::window_background(cx));
                cx.notify();
            }),
        ];
        Self {
            list,
            _subscriptions: subscriptions,
        }
    }
}

impl Shell {
    /// The title bar with the tab strip: one tab, the folder shown.
    fn tab_bar(title: SharedString, tokens: &Tokens) -> impl IntoElement {
        let tab = div()
            .id("fg-tab")
            .role(Role::Tab)
            .aria_label(title.clone())
            .test_support()
            .h_full()
            .px(px(12.))
            .flex()
            .items_center()
            .bg(tokens.sheet)
            .rounded_t(px(CONTENT_RADIUS))
            .text_color(tokens.foreground)
            .child(title);
        TitleBar::new()
            .h(px(TAB_BAR_HEIGHT))
            .bg(transparent_black())
            .border_b_0()
            .child(
                row_start()
                    .id("fg-tabs")
                    .role(Role::TabList)
                    .aria_label(t!("Tabs"))
                    .test_support()
                    .h_full()
                    .pt(px(6.))
                    .child(tab),
            )
    }

    /// The toolbar: placeholders for the navigation buttons, and the path.
    fn toolbar(path: SharedString, tokens: &Tokens) -> impl IntoElement {
        row_start()
            .id("fg-toolbar")
            .role(Role::Toolbar)
            .aria_label(t!("Toolbar"))
            .test_support()
            .h(px(TOOLBAR_HEIGHT))
            .px(px(8.))
            .gap(px(4.))
            .bg(tokens.sheet)
            .child(Button::new("fg-back").ghost().label(t!("Back")))
            .child(Button::new("fg-forward").ghost().label(t!("Forward")))
            .child(Button::new("fg-up").ghost().label(t!("Up")))
            .child(Button::new("fg-refresh").ghost().label(t!("Refresh")))
            .child(
                div()
                    .flex_1()
                    .h(px(32.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded(px(4.))
                    .bg(tokens.field)
                    .border_1()
                    .border_color(tokens.input)
                    .text_color(tokens.foreground)
                    .overflow_hidden()
                    .child(path),
            )
    }

    /// The sidebar with its fixed entries.
    fn sidebar(tokens: &Tokens) -> impl IntoElement {
        let hover = tokens.accent;
        let places = PLACES.iter().enumerate().map(move |(i, place)| {
            let name = t!(place);
            div()
                .id(("fg-place", i))
                .role(Role::ListItem)
                .aria_label(name.clone())
                .h(px(36.))
                .px(px(12.))
                .flex()
                .items_center()
                .rounded(px(4.))
                .hover(move |style| style.bg(hover))
                .child(name)
        });
        col()
            .id("fg-sidebar")
            .role(Role::Navigation)
            .aria_label(t!("Sidebar"))
            .test_support()
            .w(px(SIDEBAR_WIDTH))
            .h_full()
            .p(px(4.))
            .text_color(tokens.foreground)
            .children(places)
    }

    /// The content area: the sheet with its corner at the start edge, and the list on it.
    fn content(&self, tokens: &Tokens) -> impl IntoElement {
        let rtl = i18n::is_rtl();
        div()
            .id("fg-content")
            .test_support()
            .flex_1()
            .h_full()
            .min_w_0()
            .bg(tokens.sheet)
            .border_t_1()
            .border_color(tokens.stroke)
            .map(|content| {
                if rtl {
                    content.rounded_tr(px(CONTENT_RADIUS)).border_r_1()
                } else {
                    content.rounded_tl(px(CONTENT_RADIUS)).border_l_1()
                }
            })
            .overflow_hidden()
            .child(self.list.clone())
    }

    /// The status bar: how many items the folder has.
    fn status_bar(count: usize, tokens: &Tokens) -> impl IntoElement {
        let said = t!("{count} items", count = count);
        row_start()
            .id("fg-status")
            .role(Role::Status)
            .aria_label(said.clone())
            .test_support()
            .h(px(STATUS_HEIGHT))
            .px(px(12.))
            .bg(tokens.sheet)
            .text_color(tokens.muted_foreground)
            .child(said)
    }
}

impl Render for Shell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = theme::tokens(cx).clone();
        let (title, path, count) = match explorer::explorer(cx).read(cx).active_tab() {
            Some(tab) => (
                SharedString::from(tab.location.base_name().into_owned()),
                SharedString::from(tab.location.text().into_owned()),
                tab.entries().len(),
            ),
            None => (SharedString::default(), SharedString::default(), 0),
        };
        // The chrome has no fill of its own where the window's material (Mica) or a picture shows through it.
        let chrome_clear = theme::chrome_clear(cx);
        col()
            .size_full()
            .when(!chrome_clear, |shell| shell.bg(tokens.chrome))
            .text_color(tokens.foreground)
            .child(Self::tab_bar(title, &tokens))
            .child(Self::toolbar(path, &tokens))
            .child(
                row_start()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(Self::sidebar(&tokens))
                    .child(self.content(&tokens)),
            )
            .child(Self::status_bar(count, &tokens))
    }
}
