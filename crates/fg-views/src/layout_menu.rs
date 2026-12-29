//! Files' layout flyout (`UserControls/Toolbar.xaml:238-760`): the views, the size of the rows or the tiles, and which
//! items and how much of their names show. Choosing a view closes it, as in Files; the slider and the checkboxes leave
//! it open.
//!
//! The disk map, which Files doesn't have, takes a place beside its layouts (`docs/feature-parity.md`).

use crate::check_box::check_box;
use crate::choices::{self, choices};
use crate::settings;
use fg_import::WindowLook;
use fg_theme::palette;
use glint_explorer::explorer;
use glint_explorer::platform::file_dialog;
use glint_explorer::state;
use glint_kit::kit::prelude::*;
use glint_kit::theme::{elevation, size, tokens};
use glint_kit::{actions, i18n, t};
use glint_model::grid::{self, CARDS_SIZES, NAMES_SIZES, TILE_SIZES};
use glint_model::habits::{FirstLayout, Habits};
use glint_model::store::ViewMode;
use glint_views::components::command_bar::keyed;
use glint_views::components::preview::Cover;
use glint_views::components::shown::{Shown, shown_in};
use glint_views::components::{disk_usage, file_list, time_machine};
use std::cell::Cell;
use std::rc::Rc;

/// The row heights of the size slider's five steps, in px at the usual text size
/// (`LayoutSizeKindHelper.cs:63-72`): compact, small, medium, large, extra large.
const ROW_HEIGHTS: [f32; 5] = [28., 36., 40., 44., 48.];
/// A button's picture (`Toolbar.xaml:279`), and what is between it and its name (`:277`).
const SIGN: Pixels = px(28.);
const SIGN_GAP: Pixels = px(4.);
/// Between two buttons, and between the parts of the flyout (`:262-265`).
const BUTTON_GAP: Pixels = px(8.);
const PART_GAP: Pixels = px(12.);
/// The slider: `WinUI`'s thumb and track (`Slider_themeresources.xaml:177-186`).
const THUMB: Pixels = px(18.);
const TRACK: Pixels = px(4.);

gpui_kit::actions!(
    gfiles,
    [
        /// The layout that suits what is in the folder, or the one shown, for good.
        LayoutAdaptive
    ]
);

/// A layout the flyout offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutChoice {
    /// Rows with columns.
    Details,
    /// Names in columns.
    List,
    /// A picture and what there is to say of an item, on a card.
    Cards,
    /// Tiles.
    Grid,
    /// Pictures and videos side by side, each in its own shape.
    Photos,
    /// The list between the folder above and the one selected.
    Columns,
    /// Rows with columns, where folders open in place.
    Tree,
    /// The one that suits what is in the folder.
    Adaptive,
    /// What fills the folder.
    DiskMap,
}

impl LayoutChoice {
    /// In the order the flyout has them.
    pub const ALL: [Self; 9] = [
        Self::Details,
        Self::List,
        Self::Cards,
        Self::Grid,
        Self::Photos,
        Self::Columns,
        Self::Tree,
        Self::Adaptive,
        Self::DiskMap,
    ];

    /// The one chosen for the active tab.
    #[must_use]
    pub fn of(cx: &App) -> Self {
        let shown = Self::shown(cx);
        if shown != Self::DiskMap && explorer::explorer(cx).read(cx).follows_the_folder(None, cx) {
            Self::Adaptive
        } else {
            shown
        }
    }

    /// The one the active tab is drawn in, which is never [`Self::Adaptive`].
    #[must_use]
    pub fn shown(cx: &App) -> Self {
        let model = explorer::explorer(cx).read(cx);
        if disk_usage::visible(cx, model.active_tab_id()) {
            return Self::DiskMap;
        }
        match model.active_tab().map(|tab| tab.view) {
            Some(ViewMode::Names) => Self::List,
            Some(ViewMode::Cards) => Self::Cards,
            Some(ViewMode::Grid) => Self::Grid,
            Some(ViewMode::Photos) => Self::Photos,
            Some(ViewMode::Columns) => Self::Columns,
            Some(ViewMode::Tree) => Self::Tree,
            _ => Self::Details,
        }
    }

    /// Shows the active tab so, and no other tab.
    pub fn choose(self, cx: &mut App) {
        match self {
            Self::Details => choose_view(ViewMode::List, cx),
            Self::List => choose_view(ViewMode::Names, cx),
            Self::Cards => choose_view(ViewMode::Cards, cx),
            Self::Grid => choose_view(ViewMode::Grid, cx),
            Self::Photos => choose_view(ViewMode::Photos, cx),
            Self::Columns => choose_view(ViewMode::Columns, cx),
            Self::Tree => choose_view(ViewMode::Tree, cx),
            Self::Adaptive => suit_the_folder(cx),
            Self::DiskMap if Self::of(cx) != Self::DiskMap => toggle_disk_usage(cx),
            Self::DiskMap => {}
        }
    }

    /// Whether the active tab can be shown so.
    fn offered(self, cx: &App) -> bool {
        match self {
            Self::Adaptive => explorer::explorer(cx).read(cx).can_follow_the_folder(None, cx),
            Self::DiskMap => can_map(cx),
            _ => true,
        }
    }

    pub(crate) fn sign(self) -> IconName {
        match self {
            Self::Details => IconName::TextAlignJustify,
            Self::List => IconName::List,
            Self::Cards => IconName::LayoutList,
            Self::Grid => IconName::LayoutGrid,
            Self::Photos => IconName::Images,
            Self::Columns => IconName::Columns3,
            Self::Tree => IconName::ListTree,
            Self::Adaptive => IconName::WandSparkles,
            Self::DiskMap => IconName::LayoutDashboard,
        }
    }

    pub(crate) fn name(self) -> SharedString {
        match self {
            Self::Details => t!("Details"),
            Self::List => t!("List"),
            Self::Cards => t!("Cards"),
            Self::Grid => t!("Grid"),
            Self::Photos => t!("Photos"),
            Self::Columns => t!("Columns"),
            Self::Tree => t!("Tree"),
            Self::Adaptive => t!("Adaptive"),
            Self::DiskMap => t!("Disk usage"),
        }
    }

    fn tip(self, cx: &App) -> SharedString {
        match self {
            Self::Adaptive if !state::settings(cx).folder.per_folder_views => {
                t!("Adaptive isn't available while all folders share one layout")
            }
            Self::Adaptive => keyed("Adaptive ({0})", &[&LayoutAdaptive]),
            Self::Details => keyed("Details ({0})", &[&actions::ListView]),
            Self::List => keyed("List ({0})", &[&actions::NamesView]),
            Self::Cards => keyed("Cards ({0})", &[&actions::CardsView]),
            Self::Grid => keyed("Grid ({0})", &[&actions::GridView]),
            Self::Photos => keyed("Photos ({0})", &[&actions::PhotosView]),
            Self::Columns => keyed("Columns ({0})", &[&actions::ColumnsView]),
            Self::Tree => keyed("Tree ({0})", &[&actions::TreeView]),
            Self::DiskMap => keyed("Disk usage ({0})", &[&actions::DiskUsage]),
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Details => "fg-layout-details",
            Self::List => "fg-layout-list",
            Self::Cards => "fg-layout-cards",
            Self::Grid => "fg-layout-grid",
            Self::Photos => "fg-layout-photos",
            Self::Columns => "fg-layout-columns",
            Self::Tree => "fg-layout-tree",
            Self::Adaptive => "fg-layout-adaptive",
            Self::DiskMap => "fg-layout-map",
        }
    }
}

/// What a folder without a layout of its own can open as, in the order of the flyout, each with its name.
#[must_use]
pub fn first_layouts() -> [(FirstLayout, SharedString); 7] {
    [
        (FirstLayout::Details, LayoutChoice::Details),
        (FirstLayout::Names, LayoutChoice::List),
        (FirstLayout::Cards, LayoutChoice::Cards),
        (FirstLayout::Grid, LayoutChoice::Grid),
        (FirstLayout::Columns, LayoutChoice::Columns),
        (FirstLayout::Tree, LayoutChoice::Tree),
        (FirstLayout::Adaptive, LayoutChoice::Adaptive),
    ]
    .map(|(layout, choice)| (layout, choice.name()))
}

/// The active tab's view, and out of its map or Time Machine (`Workspace::choose_view`).
pub fn choose_view(view: ViewMode, cx: &mut App) {
    let tab = explorer::explorer(cx).read(cx).active_tab_id();
    disk_usage::set(cx, tab, false);
    time_machine::set(cx, tab, false);
    explorer::explorer(cx).update(cx, |e, cx| e.set_view(view, None, cx));
}

/// Shows the active tab's folder as suits what is in it, whatever was chosen there.
fn suit_the_folder(cx: &mut App) {
    let model = explorer::explorer(cx);
    let tab = model.read(cx).active_tab_id();
    if model.read(cx).can_follow_the_folder(None, cx) {
        disk_usage::set(cx, tab, false);
        time_machine::set(cx, tab, false);
        model.update(cx, |e, cx| e.follow_the_folder(None, cx));
    }
}

/// [`LayoutChoice::Adaptive`], or, where that is chosen, the layout shown for good (`LayoutAction.cs:145-152`).
pub fn toggle_adaptive(cx: &mut App) {
    if LayoutChoice::of(cx) == LayoutChoice::Adaptive {
        LayoutChoice::shown(cx).choose(cx);
    } else {
        suit_the_folder(cx);
    }
}

/// Whether the active tab can show a map or Time Machine: a folder on a drive or a share, not on a phone, and no search in it.
#[must_use]
pub fn can_map(cx: &App) -> bool {
    // A window that answers a program's dialog shows the files to choose from.
    if file_dialog::is_one(cx) {
        return false;
    }
    explorer::explorer(cx)
        .read(cx)
        .active_tab()
        .is_some_and(|tab| tab.shows_a_folder() && !tab.location.is_on_device())
}

/// The disk map, or back to the files (`Workspace::toggle_disk_usage`).
pub fn toggle_disk_usage(cx: &mut App) {
    if can_map(cx) {
        let tab = explorer::explorer(cx).read(cx).active_tab_id();
        time_machine::set(cx, tab, false);
        disk_usage::toggle(cx, tab);
    }
}

/// Which of the five sizes the rows have, 1 to 5.
#[must_use]
pub fn row_size(_: &App) -> usize {
    let height = file_list::row_height().0 * 16.;
    // The nearest, whatever a rem's rounding made of it.
    let off = |step: &usize| (ROW_HEIGHTS[*step] - height).abs();
    (0..ROW_HEIGHTS.len())
        .min_by(|a, b| off(a).total_cmp(&off(b)))
        .unwrap_or_default()
        + 1
}

/// Gives the rows of every list size `step`, 1 to 5.
pub fn set_row_size(cx: &mut App, step: usize) {
    let height = ROW_HEIGHTS[step.clamp(1, ROW_HEIGHTS.len()) - 1];
    file_list::set_row_height(cx, rems(height / 16.));
}

/// The size of the layout the active tab is drawn in, from 0, and how many it has. None where there is none to choose.
fn size_of(cx: &App) -> Option<(usize, usize)> {
    match LayoutChoice::shown(cx) {
        LayoutChoice::Details | LayoutChoice::Columns | LayoutChoice::Tree => {
            Some((row_size(cx) - 1, ROW_HEIGHTS.len()))
        }
        LayoutChoice::List => Some((grid::names_size() - 1, NAMES_SIZES)),
        LayoutChoice::Cards => Some((grid::cards_size() - 1, CARDS_SIZES)),
        LayoutChoice::Grid | LayoutChoice::Photos => {
            let size = explorer::explorer(cx).read(cx).tile_size(None, cx);
            let at = TILE_SIZES.iter().position(|spec| spec.size == size);
            Some((at.unwrap_or_default(), TILE_SIZES.len()))
        }
        LayoutChoice::Adaptive | LayoutChoice::DiskMap => None,
    }
}

/// Gives the layout the active tab is drawn in the size `to`, from 0, or the biggest there is.
fn set_size(to: usize, cx: &mut App) {
    let Some((at, steps)) = size_of(cx) else { return };
    let to = to.min(steps - 1);
    if to == at {
        return;
    }
    match LayoutChoice::shown(cx) {
        LayoutChoice::Grid | LayoutChoice::Photos => {
            let size = TILE_SIZES[to].size;
            explorer::explorer(cx).update(cx, |e, cx| e.set_tile_size(size, None, cx));
        }
        LayoutChoice::List => grid::set_names_size(to + 1),
        LayoutChoice::Cards => grid::set_cards_size(to + 1),
        _ => set_row_size(cx, to + 1),
    }
    // Only the tiles' is a setting of Glint's, so nobody hears of the others.
    cx.refresh_windows();
}

/// Draws the active tab's items `steps` sizes bigger, smaller below zero, and in the usual size for 0. Nothing happens
/// where no files are shown: on the home page, in the settings and on the disk map.
pub fn resize(steps: i64, cx: &mut App) {
    let pane = explorer::explorer(cx).read(cx).active_pane();
    let files = matches!(shown_in(pane, cx), Some(Shown::Grid | Shown::List | Shown::Columns));
    if !files || settings::in_front(cx).is_some() {
        return;
    }
    let shown = LayoutChoice::shown(cx);
    if matches!(shown, LayoutChoice::Grid | LayoutChoice::Photos) {
        // It passes over the sizes that come to the same tiles in the room there is.
        explorer::explorer(cx).update(cx, |e, cx| e.zoom_grid(steps, None, cx));
        return;
    }
    let Some((at, _)) = size_of(cx) else { return };
    let to = match (steps, shown) {
        (0, LayoutChoice::List) => grid::NAMES_DEFAULT - 1,
        (0, LayoutChoice::Cards) => grid::CARDS_DEFAULT - 1,
        (0, _) => WindowLook::default().row_size - 1,
        (steps, _) => at.saturating_add_signed(isize::try_from(steps).unwrap_or_default()),
    };
    set_size(to, cx);
}

/// A step or a count of them, for drawing.
fn small(n: usize) -> f32 {
    f32::from(u8::try_from(n).unwrap_or(u8::MAX))
}

/// The flyout. Its owner draws it at the layout button and drops it when it says it is done.
pub struct LayoutMenu {
    focus: FocusHandle,
    slider: FocusHandle,
    /// Where the slider was drawn last.
    track: Rc<Cell<Bounds<Pixels>>>,
    /// The pointer holds the thumb.
    held: bool,
    _cover: Cover,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<DismissEvent> for LayoutMenu {}

impl Focusable for LayoutMenu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl LayoutMenu {
    /// The flyout for the active tab.
    pub fn new(cx: &mut Context<Self>) -> Self {
        let (model, usage) = (explorer::explorer(cx), disk_usage::shared(cx));
        Self {
            focus: cx.focus_handle(),
            slider: cx.focus_handle().tab_stop(true),
            track: Rc::default(),
            held: false,
            _cover: Cover::new(cx),
            _subscriptions: vec![
                cx.observe(&model, |_, _, cx| cx.notify()),
                cx.observe(&usage, |_, _, cx| cx.notify()),
                cx.observe_global::<state::UiState>(|_, cx| cx.notify()),
            ],
        }
    }

    fn step(up: bool, cx: &mut App) {
        if let Some((at, _)) = size_of(cx) {
            set_size(if up { at + 1 } else { at.saturating_sub(1) }, cx);
        }
    }

    /// Puts the size where the pointer at `x` is on the track.
    fn put_at(&self, x: Pixels, cx: &mut App) {
        let Some((_, steps)) = size_of(cx) else { return };
        let track = self.track.get();
        let along = if i18n::is_rtl() {
            track.right() - x
        } else {
            x - track.left()
        };
        let share = (f32::from(along) / f32::from(track.size.width).max(1.)).clamp(0., 1.);
        let off = |step: &usize| (share - small(*step) / small(steps - 1).max(1.)).abs();
        let nearest = (0..steps).min_by(|a, b| off(a).total_cmp(&off(b)));
        set_size(nearest.unwrap_or_default(), cx);
    }

    fn dragged(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        // A button let go outside the window never said so.
        if event.pressed_button == Some(MouseButton::Left) {
            self.put_at(event.position.x, cx);
        } else {
            self.held = false;
            cx.notify();
        }
    }

    fn slider_key(event: &KeyDownEvent, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let rtl = i18n::is_rtl();
        match event.keystroke.key.as_str() {
            "up" => Self::step(true, cx),
            "down" => Self::step(false, cx),
            "right" => Self::step(!rtl, cx),
            "left" => Self::step(rtl, cx),
            "home" => set_size(0, cx),
            "end" => set_size(usize::MAX, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn slider(&self, at: usize, steps: usize, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = palette(cx);
        let ring = tokens(cx).ring;
        let share = small(at) / small(steps - 1).max(1.);
        let by_keyboard = self.slider.is_focused(window) && window.last_input_was_keyboard();
        let half = THUMB / 2.;
        let filled = div()
            .absolute()
            .top(half - TRACK / 2.)
            .h(TRACK)
            .w(relative(share))
            .rounded_full()
            .bg(p.accent);
        let thumb = div()
            .absolute()
            .top_0()
            .size(THUMB)
            .rounded_full()
            .bg(p.accent)
            .border_2()
            .border_color(if by_keyboard { ring } else { tokens(cx).background })
            .shadow(elevation::raised(cx));
        let (filled, thumb) = if i18n::is_rtl() {
            (filled.right_0(), thumb.right(relative(share)).mr(-half))
        } else {
            (filled.left_0(), thumb.left(relative(share)).ml(-half))
        };
        let (track, held, this) = (self.track.clone(), self.held, cx.weak_entity());
        let probe = canvas(
            move |bounds, _, _| track.set(bounds),
            move |_, (), window, _| {
                if !held {
                    return;
                }
                // Every move in the window while the thumb is held, not only those over the track.
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        this.update(cx, |menu, cx| menu.dragged(event, cx)).ok();
                    }
                });
            },
        )
        .absolute()
        .size_full();
        let stepper = |up: bool| {
            let this = cx.weak_entity();
            move |_: Option<&_>, _: &mut Window, cx: &mut App| {
                this.update(cx, |_, cx| Self::step(up, cx)).ok();
            }
        };
        let let_go = |menu: &mut Self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>| {
            menu.held = false;
            cx.notify();
        };
        div()
            .id("fg-layout-size")
            .role(Role::Slider)
            .aria_label(t!("Size"))
            .aria_numeric_value(f64::from(small(at + 1)))
            .aria_min_numeric_value(1.)
            .aria_max_numeric_value(f64::from(small(steps)))
            .aria_numeric_value_step(1.)
            .on_a11y_action(AccessibleAction::Increment, stepper(true))
            .on_a11y_action(AccessibleAction::Decrement, stepper(false))
            .test_support()
            .track_focus(&self.slider)
            .on_key_down(cx.listener(|_, event, _, cx| Self::slider_key(event, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|menu, event: &MouseDownEvent, window, cx| {
                    window.focus(&menu.slider, cx);
                    menu.held = true;
                    menu.put_at(event.position.x, cx);
                    cx.notify();
                }),
            )
            .on_mouse_up(MouseButton::Left, cx.listener(let_go))
            .on_mouse_up_out(MouseButton::Left, cx.listener(let_go))
            .w_full()
            .h(THUMB)
            // Half a thumb at each end, so it stays inside at both.
            .px(half)
            .cursor_pointer()
            .child(
                div()
                    .relative()
                    .size_full()
                    .child(probe)
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(half - TRACK / 2.)
                            .h(TRACK)
                            .rounded_full()
                            .bg(p.track),
                    )
                    .child(filled)
                    .child(thumb),
            )
    }
}

/// A line of the flyout's own words, which starts where reading does.
fn heading(id: &'static str, words: SharedString) -> Div {
    row_start().child(div().id(id).test_support().child(words))
}

impl Render for LayoutMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let t = tokens(cx).clone();
        let now = LayoutChoice::of(cx);
        let hidden = state::settings(cx).show_hidden;
        let mut habits = choices(cx).habits;
        let mut habit = |id: &'static str, label: SharedString, field: fn(&mut Habits) -> &mut bool| {
            check_box(id)
                .label(label)
                .checked(*field(&mut habits))
                .on_click(move |on, _, cx| {
                    let on = *on;
                    choices::change(cx, |choices| *field(&mut choices.habits) = on);
                })
        };
        let layouts = LayoutChoice::ALL.map(|choice| {
            let on = choice == now;
            Button::new(choice.id())
                .ghost()
                .toggled(on)
                .selected(on)
                .disabled(!choice.offered(cx))
                .accessibility_label(choice.name())
                .tooltip(choice.tip(cx))
                .h_auto()
                .min_w(px(72.))
                .py(px(8.))
                .child(
                    col()
                        .items_center()
                        .gap(SIGN_GAP)
                        .child(icon(choice.sign()).size(SIGN))
                        .child(div().text_size(size::XS).child(choice.name())),
                )
                .on_click(cx.listener(move |_, _, _, cx| {
                    choice.choose(cx);
                    cx.emit(DismissEvent);
                }))
        });
        col()
            .id("fg-layout-menu")
            .role(Role::Dialog)
            .aria_label(t!("Layout"))
            .test_support()
            .track_focus(&self.focus)
            .occlude()
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(DismissEvent);
                }
            }))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(DismissEvent)))
            .p(PART_GAP)
            .gap(PART_GAP)
            .rounded(size::RADIUS_SHEET)
            .bg(t.popover)
            .border_1()
            .border_color(p.card_stroke)
            .shadow(elevation::floating(cx))
            .child(heading("fg-layout-title", t!("Layout")).font_weight(FontWeight::MEDIUM))
            .child(row_start().gap(BUTTON_GAP).children(layouts))
            .children(size_of(cx).map(|(at, steps)| {
                col()
                    .gap(BUTTON_GAP)
                    .child(heading("fg-layout-size-title", t!("Size")).text_size(size::SM))
                    .child(self.slider(at, steps, window, cx))
            }))
            .child(div().h(px(1.)).w_full().bg(p.divider))
            .child(
                check_box("fg-layout-hidden")
                    .label(t!("Show hidden items"))
                    .checked(hidden)
                    .on_click(|on, _, cx| {
                        let on = *on;
                        state::update(cx, |settings| settings.show_hidden = on);
                    }),
            )
            .child(habit("fg-layout-dots", t!("Show files starting with a dot"), |h| {
                &mut h.dot_files
            }))
            .child(habit(
                "fg-layout-extensions",
                t!("Show extensions for known file types"),
                |h| &mut h.extensions,
            ))
    }
}
