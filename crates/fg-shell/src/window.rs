//! The window's content, laid out as Files v4.4's (`Views/MainPage.xaml:112-204`): the tab bar in the title bar, the
//! navigation toolbar, and under them the sidebar beside the page, which is a card with the command bar over it.

use crate::{actions, status_line};
use fg_theme::{FilesPalette, palette};
use fg_views::closing;
use fg_views::command_bar::FilesCommandBar;
use fg_views::home::HomePage;
use fg_views::nav_toolbar::NavToolbar;
use fg_views::sidebar::FilesSidebar;
use fg_views::tab_bar::TabBar;
use glint_explorer::{core_bridge, explorer};
use glint_kit::kit::prelude::*;
use glint_kit::{i18n, theme};
use glint_views::components::copy_queue::{CopyQueue, CopyQueueEvent};
use glint_views::components::file_list::{DragFromArchive, FileList};
use glint_views::components::menus::MenuHost;

/// The page's card: its corners (`Views/Shells/ModernShellPage.xaml:34-45`).
const PAGE_RADIUS: Pixels = px(8.);
/// The air round it: 2 px beside the sidebar and 8 at the other edges (`SidebarView.xaml:166`, `MainPage.xaml:171`).
const BY_SIDEBAR: Pixels = px(2.);
const BY_WINDOW: Pixels = px(8.);
/// The air under the command bar (`MainPage.xaml:199`).
const UNDER_COMMANDS: Pixels = px(4.);

/// Everything in the window.
pub struct FilesWindow {
    pub(crate) focus: FocusHandle,
    /// Whether the home page was shown when the explorer last changed.
    at_home: bool,
    tabs: Entity<TabBar>,
    pub(crate) nav: Entity<NavToolbar>,
    sidebar: Entity<FilesSidebar>,
    pub(crate) sidebar_shown: bool,
    commands: Entity<FilesCommandBar>,
    pub(crate) home: Entity<HomePage>,
    list: Entity<FileList>,
    menus: Entity<MenuHost>,
    pub(crate) queue: Entity<CopyQueue>,
    _subscriptions: Vec<Subscription>,
}

/// The parts that read this PC, for tests to put their own in.
pub(crate) struct Parts {
    pub(crate) nav: Entity<NavToolbar>,
    pub(crate) sidebar: Entity<FilesSidebar>,
    pub(crate) home: Entity<HomePage>,
    pub(crate) queue: Entity<CopyQueue>,
}

impl FilesWindow {
    /// The window's views and their wiring ([`crate::init`] must have run).
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let parts = Parts {
            nav: cx.new(|cx| NavToolbar::new(window, cx)),
            sidebar: cx.new(|cx| FilesSidebar::new(window, cx)),
            home: cx.new(|cx| HomePage::new(window, cx)),
            queue: cx.new(|cx| CopyQueue::new(window, cx)),
        };
        Self::with_parts(parts, window, cx)
    }

    pub(crate) fn with_parts(parts: Parts, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let Parts {
            nav,
            sidebar,
            home,
            queue,
        } = parts;
        let list = cx.new(|cx| FileList::new(0, window, cx));
        let explorer = explorer::explorer(cx);
        core_bridge::register_window(cx, core_bridge::MAIN, window);
        let subscriptions = vec![
            cx.on_release(|_, cx| core_bridge::unregister_window(cx, core_bridge::MAIN)),
            // Windows switched between light and dark: the "System" theme follows it.
            window.observe_window_appearance(|_, cx| theme::on_appearance_changed(cx)),
            // The theme changed (the setting, Windows' accent, Mica): the window's material follows, and it redraws.
            cx.observe_global_in::<theme::GlintTheme>(window, |_, window, cx| {
                window.set_background_appearance(theme::window_background(cx));
                cx.notify();
            }),
            // Back in front: Windows' switches for animations and scrollbars are read again.
            cx.observe_window_activation(window, |_, window, cx| {
                if window.is_window_active() {
                    theme::motion::sync_with_windows(cx);
                    theme::sync_scrollbars_with_windows(cx);
                }
            }),
            // What had the keyboard is gone: the files have it, or no key would do anything.
            cx.on_focus_lost(window, |this, window, cx| {
                if !window.has_active_dialog(cx) {
                    this.focus_files(window, cx);
                }
            }),
            cx.observe_in(&explorer, window, |this, _, window, cx| this.follow(window, cx)),
            cx.subscribe_in(&explorer, window, Self::on_explorer),
            cx.subscribe_in(&nav, window, |this, _, event, window, cx| {
                this.on_nav(event, window, cx);
            }),
            cx.subscribe_in(&sidebar, window, |this, _, event, window, cx| {
                this.on_sidebar(event, window, cx);
            }),
            cx.subscribe_in(&list, window, |_, _, event, window, cx| {
                Self::on_list(event, window, cx);
            }),
            cx.subscribe_in(&list, window, |_, _, event: &DragFromArchive, _, cx| {
                Self::drag_from_archive(event.paths.clone(), cx);
            }),
            cx.subscribe_in(&queue, window, |this, _, event, window, cx| match event {
                CopyQueueEvent::Hidden => this.focus_files(window, cx),
            }),
        ];
        closing::watch_queue(cx, &queue);
        window.on_window_should_close(cx, closing::may_close);
        cx.defer_in(window, Self::focus_files);
        Self {
            at_home: Self::shows_home(cx),
            focus: cx.focus_handle(),
            tabs: cx.new(|cx| TabBar::new(window, cx)),
            nav,
            sidebar,
            sidebar_shown: true,
            commands: cx.new(|cx| FilesCommandBar::new(window, cx)),
            home,
            list,
            menus: cx.new(MenuHost::new),
            queue,
            _subscriptions: subscriptions,
        }
    }

    /// Whether the tab shows the home page: it is on This PC, and no search shows its results there.
    pub(crate) fn shows_home(cx: &App) -> bool {
        explorer::explorer(cx)
            .read(cx)
            .active_tab()
            .is_none_or(|tab| tab.location.is_this_pc() && tab.find.is_none())
    }

    /// The explorer changed. Where a folder took the home page's place, the window itself still has the keyboard: the
    /// files take it, or no key would do anything until a click (`Workspace::follow_panes`).
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let home = Self::shows_home(cx);
        if std::mem::replace(&mut self.at_home, home) != home && self.focus.is_focused(window) {
            cx.defer_in(window, Self::focus_files);
        }
        cx.notify();
    }

    /// Gives the keyboard to the files, or to the window on the home page, whose tiles take it when tabbed to.
    pub(crate) fn focus_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if Self::shows_home(cx) {
            window.focus(&self.focus, cx);
        } else {
            self.list.update(cx, |list, cx| list.focus(window, cx));
        }
    }

    fn page(&self, p: &FilesPalette, cx: &App) -> impl IntoElement {
        let home = Self::shows_home(cx);
        let beside = if self.sidebar_shown { BY_SIDEBAR } else { BY_WINDOW };
        let rtl = i18n::is_rtl();
        let shown = if home {
            self.home.clone().into_any_element()
        } else {
            self.list.clone().into_any_element()
        };
        col()
            .flex_1()
            .min_w_0()
            .h_full()
            .pb(BY_WINDOW)
            .map(|page| {
                if rtl {
                    page.pr(beside).pl(BY_WINDOW)
                } else {
                    page.pl(beside).pr(BY_WINDOW)
                }
            })
            .when(!home, |page| {
                page.child(div().flex_none().pb(UNDER_COMMANDS).child(self.commands.clone()))
            })
            .child(
                col()
                    .id("fg-page")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .rounded(PAGE_RADIUS)
                    .border_1()
                    .border_color(p.card_stroke)
                    .bg(p.file_area)
                    .overflow_hidden()
                    .child(div().flex_1().min_h_0().child(shown))
                    .when(!home, |card| card.child(status_line::status_line(cx))),
            )
    }
}

impl Render for FilesWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let tokens = theme::tokens(cx);
        // The chrome has no fill of its own where the window's material (Mica) or a picture shows through it.
        let (chrome, foreground) = ((!theme::chrome_clear(cx)).then_some(tokens.chrome), tokens.foreground);
        // Pixels in a rem follow the text-size setting; rem-based sizes scale with it.
        let rem = theme::rem_size(cx);
        if window.rem_size() != rem {
            window.set_rem_size(rem);
        }
        let root = col()
            .id("fg-window")
            // Glint's keys are bound in its workspace's context.
            .key_context("Workspace")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .when_some(chrome, Styled::bg)
            .text_color(foreground)
            .text_size(theme::size::SM)
            .text_start();
        actions::on_root(root, cx)
            .child(self.tabs.clone())
            .child(self.nav.clone())
            .child(
                row_start()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .bg(p.mica_layer)
                    .when(self.sidebar_shown, |body| body.child(self.sidebar.clone()))
                    .child(self.page(&p, cx)),
            )
            // Over the page: the copy queue, while it has jobs.
            .child(self.queue.clone())
            // Over everything: an open menu, and what has just closed, on its way out.
            .child(self.menus.clone())
            .child(afterimages())
    }
}
