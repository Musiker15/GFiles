//! The window's content, laid out as Files v4.4's (`Views/MainPage.xaml:112-204`): the tab bar in the title bar, the
//! navigation toolbar, and under them the sidebar beside the page, which is a card with the command bar over it.

use crate::answering::Answers;
use crate::compact;
use crate::git::{self, Hub};
use crate::info_pane::WithInfo;
use crate::pane::PaneViews;
use crate::{actions, background, database, look, on_disk, pairs, previews, properties, status_line};
use fg_theme::{FilesPalette, palette};
use fg_views::aliases;
use fg_views::choices::{self, choices};
use fg_views::closing;
use fg_views::command_bar::FilesCommandBar;
use fg_views::filter_bar::{FilterBar, FilterBarEvent};
use fg_views::home::HomePage;
use fg_views::nav_toolbar::{self, NavToolbar};
use fg_views::settings;
use fg_views::shelf::Shelf;
use fg_views::sidebar::{self, FilesSidebar};
use fg_views::split::{SEAM, panes};
use fg_views::tab_bar::TabBar;
use fg_views::tab_column::{self, TabColumn};
use glint_explorer::explorer::TabId;
use glint_explorer::platform::dragdrop::{self, DropTarget};
use glint_explorer::platform::drive_events;
use glint_explorer::{core_bridge, explorer, state};
use glint_kit::kit::prelude::*;
use glint_kit::{art, i18n, theme};
use glint_views::components::copy_queue::{CopyQueue, CopyQueueEvent};
use glint_views::components::hop::HopOverlay;
use glint_views::components::menus::MenuHost;
use glint_views::components::preview::{PreviewPane, picture};
use glint_views::components::shown::{Shown, shown_in};
use glint_views::components::status_bar::index::{IndexModel, shared_model};
use glint_views::components::wallpaper;
use glint_views::components::{disk_usage, time_machine};
use glint_views::drops;
use std::collections::BTreeMap;
use std::rc::Rc;

/// The page's card: its corners (`Views/Shells/ModernShellPage.xaml:34-45`).
const PAGE_RADIUS: Pixels = px(8.);
/// The air round it: 2 px beside the sidebar and 8 at the other edges (`SidebarView.xaml:166`, `MainPage.xaml:171`).
const BY_SIDEBAR: Pixels = px(2.);
const BY_WINDOW: Pixels = px(8.);
/// The air under the command bar (`MainPage.xaml:199`).
const UNDER_COMMANDS: Pixels = px(4.);
/// The air between the navigation toolbar and the copy queue's panel, which hangs from its button.
const OVER_QUEUE: Pixels = px(4.);

/// Everything in the window.
pub struct FilesWindow {
    pub(crate) focus: FocusHandle,
    tabs: Entity<TabBar>,
    /// The same at the side of the window, where they are wanted there.
    column: Entity<TabColumn>,
    pub(crate) nav: Entity<NavToolbar>,
    pub(crate) sidebar: Entity<FilesSidebar>,
    pub(crate) sidebar_shown: bool,
    pub(crate) commands: Entity<FilesCommandBar>,
    /// The bar that filters the list, shown once someone wants it.
    filter: Entity<FilterBar>,
    /// The views of each pane there is, by its number ([`pairs`]).
    pub(crate) panes: BTreeMap<usize, PaneViews>,
    make_home: MakeHome,
    /// The info pane, while it shows.
    pub(crate) info: Option<Entity<PreviewPane>>,
    pub(crate) menus: Entity<MenuHost>,
    pub(crate) queue: Entity<CopyQueue>,
    /// The Shelf, while it shows.
    pub(crate) shelf: Option<Entity<Shelf>>,
    pub(crate) hop: Entity<HopOverlay>,
    /// What the window has of its own while it answers a program's dialog.
    pub(crate) answers: Option<Answers>,
    /// The list was asked to fit its columns.
    fitting: bool,
    /// The active tab, as of the last change to the tabs.
    active_tab: Option<TabId>,
    /// Gone with the window: Windows then knows it takes no files any more.
    _drop_target: Option<DropTarget>,
    _subscriptions: Vec<Subscription>,
}

/// Makes a pane's home page.
pub(crate) type MakeHome = Rc<dyn Fn(&mut Window, &mut App) -> Entity<HomePage>>;

/// The parts that read this PC, for tests to put their own in.
pub(crate) struct Parts {
    pub(crate) nav: Entity<NavToolbar>,
    pub(crate) sidebar: Entity<FilesSidebar>,
    pub(crate) home: MakeHome,
    pub(crate) queue: Entity<CopyQueue>,
}

/// The window came to the front, or another one did.
fn activation_changed(window: &mut Window, cx: &mut Context<FilesWindow>) {
    if window.is_window_active() {
        // Windows' switches for animations and scrollbars are read again.
        theme::motion::sync_with_windows(cx);
        theme::sync_scrollbars_with_windows(cx);
        fg_theme::follow_windows(cx);
        crate::profiles::in_front(cx);
        // Another GFiles may have turned instant search on meanwhile.
        shared_model(cx).update(cx, IndexModel::look_again);
        // Files below a folder shown may have changed, which nothing tells.
        cx.defer(git::columns::refresh);
    } else {
        // Where Ctrl is let go now isn't heard here.
        explorer::explorer(cx).update(cx, |e, _| e.end_tab_cycle());
    }
    glint_updater::window_active(window, cx);
}

impl FilesWindow {
    /// The window's views and their wiring ([`crate::init`] must have run).
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let parts = Parts {
            nav: cx.new(|cx| NavToolbar::new(window, cx)),
            sidebar: cx.new(|cx| FilesSidebar::new(window, cx)),
            home: Rc::new(|window, cx| cx.new(|cx| HomePage::new(window, cx))),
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
        let first = PaneViews::new(0, home(window, cx), window, cx);
        let explorer = explorer::explorer(cx);
        let (usage, moments) = (disk_usage::shared(cx), time_machine::shared(cx));
        let menus = cx.new(MenuHost::new);
        core_bridge::register_window(cx, core_bridge::MAIN, window);
        let mut subscriptions = vec![
            cx.on_release(|_, cx| {
                core_bridge::unregister_window(cx, core_bridge::MAIN);
                cx.defer(close_beside);
                cx.defer(settings::let_go);
            }),
            // Windows switched between light and dark: the "System" theme follows it.
            window.observe_window_appearance(|_, cx| theme::on_appearance_changed(cx)),
            // The theme changed (the setting, Windows' accent, Mica): the window's material follows, and it redraws.
            cx.observe_global_in::<theme::GlintTheme>(window, |_, window, cx| {
                window.set_background_appearance(theme::window_background(cx));
                cx.notify();
            }),
            cx.observe_window_activation(window, |_, window, cx| activation_changed(window, cx)),
            // What had the keyboard is gone: the files have it, or no key would do anything.
            cx.on_focus_lost(window, |this, window, cx| {
                if !window.has_active_dialog(cx) {
                    this.focus_files(window, cx);
                }
            }),
            cx.observe_in(&explorer, window, |this, _, window, cx| this.follow(window, cx)),
            // A tab's map or Time Machine turned on or off changes what its pane shows.
            cx.observe_in(&usage, window, |this, _, window, cx| this.follow(window, cx)),
            cx.observe_in(&moments, window, |this, _, window, cx| this.follow(window, cx)),
            // So does a tab that has the settings from now on.
            cx.observe_global_in::<settings::Marked>(window, Self::follow),
            cx.subscribe_in(&explorer, window, Self::on_explorer),
            // A window that is narrow has one pane, and gets the other back once there is room.
            cx.observe_window_bounds(window, Self::follow_room),
            // So does one whose tabs at the side get wider, or whose sidebar does.
            cx.observe_global_in::<tab_column::Width>(window, Self::follow_room),
            cx.observe_global_in::<sidebar::Width>(window, Self::follow_room),
            // The status bar was, or something else that is kept beside the window's look.
            cx.observe_global_in::<choices::Chosen>(window, Self::chosen),
            // The info pane was turned on or off, or the README over the files.
            cx.observe_global_in::<state::UiState>(window, Self::follow_settings),
            cx.subscribe_in(&nav, window, |this, _, event, window, cx| {
                this.on_nav(event, window, cx);
            }),
            cx.subscribe_in(&sidebar, window, |this, _, event, window, cx| {
                this.on_sidebar(event, window, cx);
            }),
            cx.subscribe_in(&menus, window, |_, _, event, window, cx| {
                Self::menu_command(event, window, cx);
            }),
            cx.subscribe_in(&queue, window, |this, _, event, window, cx| match event {
                CopyQueueEvent::Hidden => this.focus_files(window, cx),
            }),
            // Its button in the navigation toolbar says how far it is.
            cx.observe(&queue, |this, queue, cx| {
                let progress = queue.read(cx).progress();
                this.nav.update(cx, |nav, cx| nav.set_queue(progress, cx));
            }),
        ];
        let filter = Self::bars(&mut subscriptions, window, cx);
        let sidebar_shown = look::of_start(cx).sidebar_open;
        sidebar::set_shown(cx, sidebar_shown);
        look::belongs_to(cx.weak_entity(), cx);
        closing::watch_queue(cx, &queue);
        pairs::make_room(pairs::has_room(window, cx), cx);
        window.on_window_should_close(cx, background::may_close);
        closing::set_rule(cx, background::may_close);
        cx.defer_in(window, Self::focus_first);
        let answers = Answers::new(window, cx);
        let lead = answers.as_ref().map(|own| own.asking.clone().into());
        let tabs = cx.new(|cx| TabBar::with_lead(lead, window, cx));
        hang_queue(&queue, &tabs, window, cx);
        Self {
            focus: cx.focus_handle(),
            column: cx.new(|cx| TabColumn::new(tabs.clone(), cx)),
            tabs,
            nav,
            sidebar,
            sidebar_shown,
            commands: cx.new(|cx| FilesCommandBar::new(window, cx)),
            filter,
            panes: BTreeMap::from([(0, first)]),
            make_home: home,
            info: None,
            menus,
            queue,
            shelf: None,
            hop: cx.new(|cx| HopOverlay::new(window, cx)),
            answers,
            fitting: false,
            active_tab: None,
            _drop_target: Self::hear_windows(window, cx),
            _subscriptions: subscriptions,
        }
    }

    /// Has the window hear of drives that come and go, and tells Windows that it takes files, once for each window. What
    /// is dragged over it goes to the views as GPUI's own drops (`Workspace::take_drops`).
    fn hear_windows(window: &Window, cx: &mut App) -> Option<DropTarget> {
        let hwnd = core_bridge::hwnd_of(window)?;
        drive_events::follow(hwnd, &explorer::explorer(cx), cx);
        match dragdrop::register(hwnd, drops::dispatch, window, cx) {
            Ok(target) => Some(target),
            Err(error) => {
                glint_core::crash::note(format_args!("the window won't take dropped files: {error}"));
                None
            }
        }
    }

    /// Whether the active pane shows the home page.
    pub(crate) fn shows_home(cx: &App) -> bool {
        Self::shows_home_in(explorer::explorer(cx).read(cx).active_pane(), cx)
    }

    /// Whether pane `pane` shows the home page: it is on This PC, and no search shows its results there.
    fn shows_home_in(pane: usize, cx: &App) -> bool {
        explorer::explorer(cx)
            .read(cx)
            .pane_tab(pane)
            .is_none_or(|tab| tab.location.is_this_pc() && tab.find.is_none())
    }

    /// Whether the active pane shows a page instead of files: the home page or the network's.
    pub(crate) fn shows_a_page(cx: &App) -> bool {
        Self::shows_a_page_in(explorer::explorer(cx).read(cx).active_pane(), cx)
    }

    fn shows_a_page_in(pane: usize, cx: &App) -> bool {
        Self::shows_home_in(pane, cx) || shown_in(pane, cx) == Some(Shown::Network)
    }

    /// Whether pane `pane`'s card is the bright one: the one with the keyboard
    /// (`ModernShellPage.xaml`, `ShellBorderFocusOnState`), and a pane on its own always.
    pub(crate) fn bright(pane: usize, cx: &App) -> bool {
        let explorer = explorer::explorer(cx).read(cx);
        !explorer.is_split() || explorer.active_pane() == pane
    }

    /// A pane's views are there while it is open, and none are kept without it: each follows the explorer.
    fn follow_split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = explorer::explorer(cx).read(cx).on_screen();
        let closed: Vec<usize> = self.panes.keys().copied().filter(|pane| !open.contains(pane)).collect();
        for pane in closed {
            self.panes.remove(&pane);
            PaneViews::let_go(pane, cx);
        }
        for pane in open {
            if !self.panes.contains_key(&pane) {
                let make = self.make_home.clone();
                let home = make(window, cx);
                self.panes.insert(pane, PaneViews::new(pane, home, window, cx));
            }
        }
    }

    /// The views of pane `pane`.
    fn views_of(&self, pane: usize) -> Option<&PaneViews> {
        self.panes.get(&pane)
    }

    /// The explorer changed, or a map came or went. Where the view with the keyboard gave way to another in the
    /// active pane (or the home page, for which the window itself has it), the new one takes it, or no key would do
    /// anything until a click (`Workspace::follow_panes`).
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.follow_split(window, cx);
        settings::tidy(cx);
        let active = explorer::explorer(cx).read(cx).active_pane();
        for (&pane, views) in &mut self.panes {
            let changed = views.follow(window, cx);
            views.follow_readme(cx);
            if pane == active && changed.is_some_and(|had_keyboard| had_keyboard || self.focus.is_focused(window)) {
                cx.defer_in(window, Self::focus_files);
            }
        }
        self.follow_info(window, cx);
        self.follow_shelf(window, cx);
        self.follow_git(cx);
        aliases::follow(false, cx);
        on_disk::follow(cx);
        cx.notify();
    }

    fn follow_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.follow_info(window, cx);
        for views in self.panes.values_mut() {
            views.follow_readme(cx);
        }
    }

    /// The bar that filters the list, with what is done about what it says, and about what changes the bar over it.
    fn bars(subscriptions: &mut Vec<Subscription>, window: &mut Window, cx: &mut Context<Self>) -> Entity<FilterBar> {
        let bar = cx.new(|cx| FilterBar::new(window, cx));
        subscriptions.push(cx.subscribe_in(&bar, window, |this, _, event, window, cx| match event {
            FilterBarEvent::ToList => this.focus_files(window, cx),
            FilterBarEvent::Close => this.toggle_filter_bar(window, cx),
        }));
        // Whether there is a repository, and an editor, is known only there.
        let hub = git::hub(cx);
        subscriptions.push(cx.observe(&hub, |this, _, cx| {
            this.commands.update(cx, FilesCommandBar::look_again);
        }));
        bar
    }

    /// Has the list fit its columns, which only it can: with the keyboard in it, it hears of it.
    pub(crate) fn fit_columns(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // It is back here because no list took it.
        if std::mem::replace(&mut self.fitting, true) {
            return;
        }
        self.focus_files(window, cx);
        window.dispatch_action(Box::new(glint_kit::actions::FitColumns), cx);
        // After that.
        cx.defer_in(window, |this, _, _| this.fitting = false);
    }

    /// Shows the bar that filters the list, with the keyboard in it, or takes it away with what it filtered by.
    pub(crate) fn toggle_filter_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        choices::change(cx, |choices| choices.filter_bar = !choices.filter_bar);
        if choices(cx).filter_bar && !Self::shows_a_page(cx) {
            self.filter.update(cx, |bar, cx| bar.focus(window, cx));
        } else {
            actions::explorer(cx, |e, cx| e.set_filter("", None, cx));
            self.focus_files(window, cx);
        }
    }

    /// The window has more room for the files, or less: how many panes there are and what is at its end follow.
    fn follow_room(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        pairs::make_room(pairs::has_room(window, cx), cx);
        self.follow_info(window, cx);
        self.follow_shelf(window, cx);
        hang_queue(&self.queue, &self.tabs, window, cx);
        cx.notify();
    }

    /// Something that is kept beside the window's look was chosen.
    fn chosen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        aliases::follow(true, cx);
        self.follow_room(window, cx);
        self.follow_git(cx);
        cx.notify();
    }

    /// Has the repositories of the folders on screen looked for, and each pane's status line go with its folder.
    fn follow_git(&self, cx: &mut Context<Self>) {
        git::hub(cx).update(cx, Hub::follow);
        for (&pane, views) in &self.panes {
            let explorer = explorer::explorer(cx).read(cx);
            let folder = explorer.pane_tab(pane).map(|tab| tab.location.to_path_buf());
            views
                .git
                .update(cx, |line, cx| line.follow(folder.unwrap_or_default(), cx));
        }
    }

    /// The tabs changed. If another one is active, its files have the keyboard: it may still be in the other pane, or
    /// in what was used to get there.
    pub(crate) fn follow_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let active = explorer::explorer(cx).read(cx).active_tab_id();
        if self.active_tab.replace(active) != Some(active) && !window.has_active_dialog(cx) {
            // Once the panes have followed too.
            cx.defer_in(window, Self::focus_first);
        }
    }

    /// The active pane's views.
    pub(crate) fn active_views(&self, cx: &App) -> Option<&PaneViews> {
        self.views_of(explorer::explorer(cx).read(cx).active_pane())
    }

    /// Gives the keyboard to the files, or to the window on the home page, whose tiles take it when tabbed to.
    pub(crate) fn focus_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.active_views(cx).is_some_and(|views| views.focus(window, cx)) {
            window.focus(&self.focus, cx);
        }
    }

    /// Pane `pane`'s card, with its view and its status line; `split` where it is one of two.
    fn card(&self, pane: usize, split: bool, p: &FilesPalette, cx: &App) -> AnyElement {
        let bright = Self::bright(pane, cx);
        col()
            .id(("fg-page", pane))
            .test_support()
            .size_full()
            .rounded(PAGE_RADIUS)
            .border_1()
            .border_color(p.card_stroke)
            .relative()
            .bg(if bright { p.file_area } else { p.file_area_inactive })
            .children(wallpaper::pane(cx))
            .when(bright && split, |card| card.shadow(theme::elevation::raised(cx)))
            .overflow_hidden()
            // A press anywhere in a pane makes it the active one, before what is pressed hears of it: what that does,
            // and what the buttons on the mouse's side do, is then done there.
            .capture_any_mouse_down(move |_, _, cx| {
                let model = explorer::explorer(cx);
                if model.read(cx).active_pane() != pane {
                    model.update(cx, |e, cx| e.focus_pane(pane, cx));
                }
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .children(self.views_of(pane).map(|views| views.view(cx))),
            )
            .when(self.has_status_line(pane, cx), |card| {
                let git = self.views_of(pane).map(|views| views.git.clone());
                card.child(status_line::status_line(pane, div().children(git), cx))
            })
            .into_any_element()
    }

    /// Whether pane `pane` has its status line. A window that answers a dialog has the dialog's strip instead.
    fn has_status_line(&self, pane: usize, cx: &App) -> bool {
        !Self::shows_a_page_in(pane, cx) && choices(cx).status_bar && self.answers.is_none()
    }

    fn page(&self, p: &FilesPalette, wide: bool, cx: &App) -> impl IntoElement {
        let home = Self::shows_home(cx);
        let beside = if self.sidebar_shown && !sidebar::is_left_out(cx) {
            BY_SIDEBAR
        } else {
            BY_WINDOW
        };
        let rtl = i18n::is_rtl();
        let shown = pairs::shown(wide, cx);
        let split = shown.count() > 1;
        let cards = shown
            .panes()
            .into_iter()
            .map(|pane| (pane, self.card(pane, split, p, cx)));
        let cards = panes(&shown, cards.collect(), |event, _, cx| pairs::on_seam(event, cx));
        let cards = match self.info.clone() {
            Some(pane) => WithInfo { page: cards, pane }.into_any_element(),
            None => cards,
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
            .when(!home && choices(cx).toolbar && !compact::is_on(), |page| {
                page.child(div().flex_none().pb(UNDER_COMMANDS).child(self.commands.clone()))
            })
            .when(!home && choices(cx).filter_bar, |page| {
                page.child(div().flex_none().pb(UNDER_COMMANDS).child(self.filter.clone()))
            })
            .child(
                row_start()
                    .items_stretch()
                    .flex_1()
                    .min_h_0()
                    .gap(SEAM)
                    .child(div().flex_1().min_w_0().h_full().child(cards))
                    .children(self.shelf.clone()),
            )
    }
}

impl Render for FilesWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        look::follow(self, cx);
        // Drawings are made for the pixels of the screen the window is on, and those that nothing shows any more leave
        // the memory (`Workspace::render`).
        art::set_scale(window.scale_factor());
        picture::release_retired(window);
        release_images(window, art::take_evicted());
        let p = palette(cx);
        let tokens = theme::tokens(cx);
        let foreground = tokens.foreground;
        // Pixels in a rem follow the text-size setting; rem-based sizes scale with it.
        let rem = theme::rem_size(cx);
        if window.rem_size() != rem {
            window.set_rem_size(rem);
        }
        let root = col()
            .id("fg-window")
            // Glint's keys are bound in its workspace's context.
            .key_context(if self.answers.is_some() {
                "Workspace FileDialog"
            } else {
                "Workspace"
            })
            .track_focus(&self.focus)
            .relative()
            .size_full()
            // The window's color, or as much of it as goes over what shows through.
            .bg(theme::window_fill(cx))
            // Under everything: the picture, and a theme's color for the window over it.
            .children(wallpaper::backdrop(window, cx))
            .child(div().absolute().inset_0().bg(p.window))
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
                    .child(self.column.clone())
                    .when(self.sidebar_shown && !sidebar::is_left_out(cx), |body| {
                        body.child(self.sidebar.clone())
                    })
                    .child(self.page(&p, pairs::has_room(window, cx), cx)),
            )
            .children(
                self.answers
                    .as_ref()
                    .map(|answers| div().flex_none().child(answers.strip.clone())),
            )
            // Over the page: the copy queue, while it has jobs.
            .child(self.queue.clone())
            // Over everything: an open menu, and what has just closed, on its way out.
            .child(self.menus.clone())
            .child(afterimages())
            // Hop mode's hints, over the rest.
            .child(self.hop.clone())
    }
}

/// The panel of the copies hangs from the toolbar under the title bar, which is lower while the tabs are at the side.
fn hang_queue(queue: &Entity<CopyQueue>, tabs: &Entity<TabBar>, window: &Window, cx: &mut App) {
    let top = tabs.read(cx).height(window, cx) + nav_toolbar::HEIGHT + OVER_QUEUE;
    queue.update(cx, |queue, cx| queue.hang_from(top, cx));
}

/// Closes the windows that go with the main one.
fn close_beside(cx: &mut App) {
    properties::close_all(cx);
    database::close_all(cx);
    previews::close_all(cx);
}
