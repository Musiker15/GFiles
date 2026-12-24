//! Files' navigation toolbar: the sidebar's switch, Back, Forward, Up and Refresh, and the omnibar, which is Glint's
//! address bar (crumbs, typed paths, search) drawn as Files' pill. Measures are Files v4.4's
//! (`UserControls/NavigationToolbar.xaml`, `Files.App.Controls/Omnibar/Omnibar.xaml`).

use crate::choices::{Chosen, choices};
use crate::hop;
use fg_theme::{FilesPalette, palette};
use glint_explorer::explorer;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::format::format_count;
use glint_model::num::{nearest_f32, usize_from_u64};
use glint_views::components::address_bar::{AddressBar, AddressBarEvent, FieldLook};
use glint_views::components::copy_queue::Progress;
use glint_views::components::wallpaper;
use gpui_kit::component::progress::ProgressCircle;

/// The toolbar's height, its padding at the ends and the room between its parts (`NavigationToolbar.xaml:67-71`).
pub const HEIGHT: Pixels = px(48.);
const ENDS: Pixels = px(4.);
const GAP: Pixels = px(4.);
/// A button of it and its sign (`NavigationToolbar.xaml:50-60, 130`).
const BUTTON_WIDTH: Pixels = px(36.);
const BUTTON_HEIGHT: Pixels = px(32.);
const SIGN: Pixels = px(14.);
/// The omnibar: `OmnibarDefaultHeight` and `OmnibarDefaultCornerRadius` (`Omnibar.xaml:8, 19`).
const OMNIBAR: FieldLook = FieldLook {
    height: px(38.),
    radius: px(19.),
    fills_the_bar: true,
};

/// The ring that shows how far the queue is. The buttons are 32 px high, as `ProgressRing` is by default.
const RING: Pixels = px(24.);
const COUNT: Pixels = px(10.);

/// What the toolbar asks of the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavToolbarEvent {
    /// Show the sidebar, or hide it.
    ToggleSidebar,
    /// Read again what the page shows.
    Refresh,
    /// Show the copy queue's panel, or hide it.
    ShowQueue,
    /// Show the Shelf, or hide it.
    ToggleShelf,
    /// What Glint's address bar says: see [`AddressBarEvent`].
    Address(AddressBarEvent),
}

/// The navigation toolbar of a window.
pub struct NavToolbar {
    address: Entity<AddressBar>,
    /// How the copy queue is getting on, while it has anything to show.
    queue: Option<Progress>,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<NavToolbarEvent> for NavToolbar {}

impl NavToolbar {
    /// The toolbar for the tab shown. Needs `explorer::init` and `core_bridge::init` to have run.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let address = cx.new(|cx| AddressBar::new(window, cx));
        Self::with_address(address, cx)
    }

    /// [`NavToolbar::new`] around an address bar of your own (tests).
    pub fn with_address(address: Entity<AddressBar>, cx: &mut Context<Self>) -> Self {
        address.update(cx, |address, cx| {
            address.show_navigation(false, cx);
            address.set_field_look(OMNIBAR, cx);
        });
        let explorer = explorer::explorer(cx);
        let subscriptions = [
            cx.observe(&explorer, |_, _, cx| cx.notify()),
            cx.observe_global::<Chosen>(|_, cx| cx.notify()),
            cx.subscribe(&address, |_, _, event: &AddressBarEvent, cx| {
                cx.emit(NavToolbarEvent::Address(event.clone()));
            }),
        ];
        Self {
            address,
            queue: None,
            _subscriptions: subscriptions,
        }
    }

    /// The omnibar, to give it the keyboard (`focus`, `focus_search`) or refresh through it.
    #[must_use]
    pub fn address(&self) -> &Entity<AddressBar> {
        &self.address
    }

    /// The status button shows `queue`, and is there while there is one to show.
    pub fn set_queue(&mut self, queue: Option<Progress>, cx: &mut Context<Self>) {
        if self.queue != queue {
            self.queue = queue;
            cx.notify();
        }
    }

    /// Files' status centre button (`NavigationToolbar.xaml:456-494`): how many tasks run in a ring that shows how far
    /// they are, or its sign once all are done.
    fn status_button(queue: Progress, p: &FilesPalette, cx: &Context<Self>) -> Div {
        let label = queue.label();
        let button = if queue.running == 0 {
            Self::button("fg-status-center", IconName::Copy, label.clone())
        } else {
            let ring = ProgressCircle::new("fg-status-ring")
                .value(nearest_f32(usize_from_u64(queue.percent)))
                .color(p.accent)
                .size(RING);
            let count = row()
                .absolute()
                .inset_0()
                .justify_center()
                .text_size(COUNT)
                .child(if queue.asking {
                    "?".into()
                } else {
                    format_count(queue.running)
                });
            Button::new("fg-status-center")
                .ghost()
                .w(BUTTON_WIDTH)
                .h(BUTTON_HEIGHT)
                .accessibility_label(label.clone())
                .tooltip(label.clone())
                .child(div().relative().size(RING).child(ring).child(count))
        };
        let show = cx.listener(|_, _, _, cx| cx.emit(NavToolbarEvent::ShowQueue));
        hop::button(button, label, true, show)
    }

    fn button(id: &'static str, sign: IconName, label: SharedString) -> Button {
        Button::new(id)
            .ghost()
            .w(BUTTON_WIDTH)
            .h(BUTTON_HEIGHT)
            .icon(icon(sign).size(SIGN))
            .accessibility_label(label.clone())
            .tooltip(label)
    }
}

impl Render for NavToolbar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let (back, forward, up) = explorer::explorer(cx)
            .read(cx)
            .active_tab()
            .map_or((false, false, false), |tab| {
                (
                    !tab.back.is_empty(),
                    !tab.forward.is_empty(),
                    !tab.location.is_this_pc(),
                )
            });
        let explorer = explorer::explorer(cx);
        let (to_back, to_forward, to_up) = (explorer.clone(), explorer.clone(), explorer);
        row_start()
            .id("fg-nav")
            .role(Role::Toolbar)
            .aria_label(t!("Navigation"))
            .test_support()
            .flex_none()
            .w_full()
            .h(HEIGHT)
            .px(ENDS)
            .gap(GAP)
            .relative()
            .bg(p.address_bar)
            .children(wallpaper::pane(cx))
            .child(hop::button(
                Self::button("fg-nav-sidebar", IconName::PanelLeft, t!("Show or hide the sidebar")),
                t!("Show or hide the sidebar"),
                true,
                cx.listener(|_, _, _, cx| cx.emit(NavToolbarEvent::ToggleSidebar)),
            ))
            .child(hop::button(
                Self::button("fg-nav-back", back_icon(), t!("Back")),
                t!("Back"),
                back,
                move |_, _, cx| to_back.update(cx, |e, cx| e.go_back(cx).detach()),
            ))
            .child(hop::button(
                Self::button("fg-nav-forward", forward_icon(), t!("Forward")),
                t!("Forward"),
                forward,
                move |_, _, cx| to_forward.update(cx, |e, cx| e.go_forward(cx).detach()),
            ))
            .child(hop::button(
                Self::button("fg-nav-up", IconName::ArrowUp, t!("Up")),
                t!("Up"),
                up,
                move |_, _, cx| to_up.update(cx, |e, cx| e.go_up(cx).detach()),
            ))
            .child(hop::button(
                Self::button("fg-nav-refresh", IconName::RotateCw, t!("Refresh")),
                t!("Refresh"),
                true,
                cx.listener(|_, _, _, cx| cx.emit(NavToolbarEvent::Refresh)),
            ))
            .child(
                row()
                    .id("fg-omnibar")
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .child(self.address.clone()),
            )
            .children(choices(cx).shelf_button.then(|| {
                hop::button(
                    Self::button("fg-nav-shelf", IconName::Inbox, t!("Shelf")).selected(choices(cx).shelf),
                    t!("Shelf"),
                    true,
                    cx.listener(|_, _, _, cx| cx.emit(NavToolbarEvent::ToggleShelf)),
                )
            }))
            .children(match self.queue {
                Some(queue) => Some(Self::status_button(queue, &p, cx)),
                None => choices(cx).status_center.then(|| {
                    let says = t!("Nothing is being copied, moved or deleted");
                    let button = Self::button("fg-status-center", IconName::Copy, says.clone());
                    hop::button(button, says, false, |_, _, _| {})
                }),
            })
    }
}
