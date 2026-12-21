//! Files' navigation toolbar: the sidebar's switch, Back, Forward, Up and Refresh, and the omnibar, which is Glint's
//! address bar (crumbs, typed paths, search) drawn as Files' pill. Measures are Files v4.4's
//! (`UserControls/NavigationToolbar.xaml`, `Files.App.Controls/Omnibar/Omnibar.xaml`).

use fg_theme::palette;
use glint_explorer::explorer;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_views::components::address_bar::{AddressBar, AddressBarEvent, FieldLook};

/// The toolbar's height, its padding at the ends and the room between its parts (`NavigationToolbar.xaml:67-71`).
const HEIGHT: Pixels = px(48.);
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

/// What the toolbar asks of the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavToolbarEvent {
    /// Show the sidebar, or hide it.
    ToggleSidebar,
    /// Read again what the page shows.
    Refresh,
    /// What Glint's address bar says: see [`AddressBarEvent`].
    Address(AddressBarEvent),
}

/// The navigation toolbar of a window.
pub struct NavToolbar {
    address: Entity<AddressBar>,
    _subscriptions: [Subscription; 2],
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
            cx.subscribe(&address, |_, _, event: &AddressBarEvent, cx| {
                cx.emit(NavToolbarEvent::Address(event.clone()));
            }),
        ];
        Self {
            address,
            _subscriptions: subscriptions,
        }
    }

    /// The omnibar, to give it the keyboard (`focus`, `focus_search`) or refresh through it.
    #[must_use]
    pub fn address(&self) -> &Entity<AddressBar> {
        &self.address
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
            .bg(p.mica_layer)
            .child(
                Self::button("fg-nav-sidebar", IconName::PanelLeft, t!("Show or hide the sidebar"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(NavToolbarEvent::ToggleSidebar))),
            )
            .child(
                Self::button("fg-nav-back", back_icon(), t!("Back"))
                    .disabled(!back)
                    .on_click(move |_, _, cx| to_back.update(cx, |e, cx| e.go_back(cx).detach())),
            )
            .child(
                Self::button("fg-nav-forward", forward_icon(), t!("Forward"))
                    .disabled(!forward)
                    .on_click(move |_, _, cx| to_forward.update(cx, |e, cx| e.go_forward(cx).detach())),
            )
            .child(
                Self::button("fg-nav-up", IconName::ArrowUp, t!("Up"))
                    .disabled(!up)
                    .on_click(move |_, _, cx| to_up.update(cx, |e, cx| e.go_up(cx).detach())),
            )
            .child(
                Self::button("fg-nav-refresh", IconName::RotateCw, t!("Refresh"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(NavToolbarEvent::Refresh))),
            )
            .child(
                row()
                    .id("fg-omnibar")
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .child(self.address.clone()),
            )
    }
}
