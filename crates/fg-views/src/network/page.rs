//! The page of the network: its devices in groups as File Explorer has them. A computer opens its shares, and a device
//! with a page of its own opens that in the browser.

use super::{found, groups, is_looking, look, look_if_old, matching, why_not};
use crate::home::HomeEvent;
use crate::hop;
use crate::sidebar::{asks_for_menu, id_of};
use fg_theme::{FilesPalette, palette};
use glint_explorer::explorer::{self, NavOptions};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::format::plural_sentence;
use glint_model::location::Location;
use glint_win::shell::network::{Device, DeviceKind};
use gpui_kit::component::tooltip::Tooltip;
use std::cell::Cell;
use std::rc::Rc;

/// The page's measures are the home page's.
const BESIDE: Pixels = px(20.);
const BETWEEN: Pixels = px(16.);
const GAP: Pixels = px(8.);
const TILE_WIDTH: Pixels = px(260.);
const TILE_HEIGHT: Pixels = px(64.);
const RADIUS: Pixels = px(4.);
const PICTURE: Pixels = px(28.);
const TEXT: Pixels = px(14.);
const SMALL: Pixels = px(12.);

/// Where Windows has the switch for network discovery.
const SETTINGS: &str = "ms-settings:network";

/// The page of the network in a pane.
pub struct NetworkPage {
    pane: usize,
    focus: FocusHandle,
    scroll: ScrollHandle,
    _follows: [Subscription; 2],
}

/// It asks for the same as the home page.
impl EventEmitter<HomeEvent> for NetworkPage {}

/// What a press on a device does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Opens {
    /// Shows its shares.
    Shares(Location),
    /// Opens its page in the browser.
    Page(String),
    /// Nothing: it has neither.
    Nothing,
}

impl Opens {
    pub(super) fn of(device: &Device) -> Self {
        if let Some(server) = &device.server {
            Self::Shares(Location::from_path(server))
        } else if let Some(page) = &device.page {
            Self::Page(page.clone())
        } else {
            Self::Nothing
        }
    }

    /// The line under the device's name.
    fn says(&self, device: &Device) -> SharedString {
        let does = match self {
            Self::Shares(_) => t!("Shared folders"),
            // For translators: under the name of a printer or a router that has a page for its settings.
            Self::Page(_) => t!("Opens in the browser"),
            Self::Nothing => return device.address.clone().unwrap_or_default().into(),
        };
        // A computer without a name is called by its address.
        match device.address.as_ref().filter(|address| **address != device.name) {
            Some(address) => format!("{address} · {does}").into(),
            None => does,
        }
    }
}

fn title(kind: DeviceKind) -> SharedString {
    match kind {
        DeviceKind::Computer => t!("Computers"),
        DeviceKind::Media => t!("Media devices"),
        DeviceKind::Storage => t!("Storage"),
        DeviceKind::Printer => t!("Printers"),
        DeviceKind::Scanner => t!("Scanners"),
        DeviceKind::Multifunction => t!("Multifunction devices"),
        DeviceKind::Camera => t!("Cameras"),
        DeviceKind::Display => t!("Displays"),
        DeviceKind::Infrastructure => t!("Network infrastructure"),
        DeviceKind::Other => t!("Other devices"),
    }
}

fn sign(kind: DeviceKind) -> IconName {
    match kind {
        DeviceKind::Computer => IconName::Monitor,
        DeviceKind::Media => IconName::MonitorPlay,
        DeviceKind::Storage => IconName::HardDrive,
        DeviceKind::Printer | DeviceKind::Multifunction => IconName::Printer,
        DeviceKind::Scanner => IconName::ScanLine,
        DeviceKind::Camera => IconName::Camera,
        DeviceKind::Display => IconName::Tv,
        DeviceKind::Infrastructure => IconName::Router,
        DeviceKind::Other => IconName::Network,
    }
}

impl NetworkPage {
    /// The page in pane `pane`. What it shows is looked for with the sources of the sidebar.
    pub fn new(pane: usize, cx: &mut Context<Self>) -> Self {
        Self {
            pane,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            _follows: [
                cx.observe_global::<super::Network>(|_, cx| cx.notify()),
                // What is typed into the search box filters the devices.
                cx.observe(&explorer::explorer(cx), |_, _, cx| cx.notify()),
            ],
        }
    }

    /// What has the keyboard while nothing on the page has it.
    #[must_use]
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// The page came on screen.
    pub fn shown(cx: &mut App) {
        look_if_old(cx);
    }

    /// Looks again.
    pub fn refresh(cx: &mut App) {
        look(cx);
    }

    /// A button with a word on it.
    fn button(id: &'static str, says: SharedString, p: &FilesPalette, act: fn(&mut App)) -> impl IntoElement + use<> {
        let (hover, held, ring) = (p.control_secondary, p.control_tertiary, p.accent);
        let button = row()
            .id(id)
            .role(Role::Button)
            .aria_label(says.clone())
            .tab_index(0)
            .relative()
            .flex_none()
            .h(px(32.))
            .px(px(12.))
            .rounded(RADIUS)
            .border_1()
            .border_color(p.card_stroke)
            .bg(p.control)
            .text_size(TEXT)
            .text_color(p.text)
            .hover(move |style| style.bg(hover))
            .active(move |style| style.bg(held))
            .focus_visible(move |style| style.border_color(ring))
            .child(says.clone());
        hop::pressed(button, says, move |_, _, cx| act(cx)).test_support()
    }

    /// The line over the groups: whether it looks, what it found, and looking again.
    fn head(count: usize, p: &FilesPalette, cx: &App) -> impl IntoElement + use<> {
        let looking = is_looking(cx);
        let says = if looking {
            t!("Looking for devices on the network…")
        } else {
            plural_sentence(count, "{n} device", "{n} devices", &[]).into()
        };
        row_start()
            .flex_none()
            .h(px(32.))
            .gap(GAP)
            .children(looking.then(|| Spinner::new().small()))
            .child(
                div()
                    .id("fg-network-state")
                    .role(Role::Status)
                    .aria_label(says.clone())
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(TEXT)
                    .text_color(p.text_secondary)
                    .child(says),
            )
            .children((!looking).then(|| Self::button("fg-network-again", t!("Search again"), p, look)))
    }

    fn tile(kind: DeviceKind, device: &Device, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let opens = Opens::of(device);
        let name: SharedString = device.name.clone().into();
        let says = opens.says(device);
        // Two can be called the same, and one can be in two groups.
        let key = format!(
            "{kind:?}/{name}/{}/{}",
            device.address.as_deref().unwrap_or_default(),
            device.page.as_deref().unwrap_or_default()
        );
        let whole = name.clone();
        let tile = row_start()
            .id(id_of("fg-network-device", &key))
            .aria_label(name.clone())
            .aria_description(says.clone())
            .relative()
            .flex_none()
            .w(TILE_WIDTH)
            .h(TILE_HEIGHT)
            .p(GAP)
            .gap(GAP)
            .rounded(RADIUS)
            .border_1()
            .border_color(p.card_stroke)
            .bg(p.control)
            .text_color(p.text)
            .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx))
            .child(icon(sign(kind)).size(PICTURE).flex_none().text_color(p.text_secondary))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(TEXT)
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(name.clone()),
                    )
                    .child(
                        div()
                            .text_size(SMALL)
                            .text_color(p.text_secondary)
                            .truncate()
                            .child(says),
                    ),
            );
        let (hover, held, ring) = (p.control_secondary, p.control_tertiary, p.accent);
        let pressable = |tile: Stateful<Div>| {
            tile.role(Role::Button)
                .tab_index(0)
                .hover(move |style| style.bg(hover))
                .active(move |style| style.bg(held))
                .focus_visible(move |style| style.border_color(ring))
        };
        match opens {
            Opens::Shares(server) => Self::with_menu(pressable(tile), &server, name, cx),
            Opens::Page(page) => hop::pressed(pressable(tile), name, move |_, _, cx| cx.open_url(&page)),
            Opens::Nothing => tile.role(Role::Label),
        }
        .test_support()
        .into_any_element()
    }

    /// The tile of a computer: a press opens its shares, the wheel's button does so in a new tab, the right one and the
    /// menu key open the menu of a folder.
    fn with_menu(tile: Stateful<Div>, server: &Location, name: SharedString, cx: &Context<Self>) -> Stateful<Div> {
        let (pointed, chosen, aside, pressed) = (server.clone(), server.clone(), server.clone(), server.clone());
        // Where the tile was drawn, for the menu that the keyboard opens.
        let place = Rc::new(Cell::new(Bounds::default()));
        let drawn = place.clone();
        let tile = tile
            .child(
                canvas(move |bounds, _, _| drawn.set(bounds), |_, (), _, _| {})
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(HomeEvent::ContextMenu(pointed.clone(), event.position));
                }),
            )
            .on_key_down(cx.listener(move |_, event: &KeyDownEvent, _, cx| {
                if asks_for_menu(event) {
                    cx.stop_propagation();
                    cx.emit(HomeEvent::ContextMenu(chosen.clone(), place.get().center()));
                }
            }))
            .on_mouse_up(MouseButton::Middle, move |_, _, cx| {
                explorer::explorer(cx).update(cx, |e, cx| e.open_in_new_tab(aside.clone(), cx));
            });
        hop::pressed(tile, name, move |_, _, cx| {
            explorer::explorer(cx).update(cx, |e, cx| e.navigate(pressed.clone(), NavOptions::default(), cx));
        })
    }

    fn group(kind: DeviceKind, devices: &[&Device], p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        col()
            .id(id_of("fg-network-group", &format!("{kind:?}")))
            .role(Role::Group)
            .aria_label(title(kind))
            .test_support()
            .flex_none()
            .gap(px(4.))
            .child(
                div()
                    .text_size(SMALL)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text_secondary)
                    .child(title(kind)),
            )
            .child(
                row_start()
                    .flex_wrap()
                    .gap(GAP)
                    .children(devices.iter().map(|device| Self::tile(kind, device, p, cx))),
            )
            .into_any_element()
    }

    /// What the page says when nothing was found, or Windows couldn't look.
    fn nothing(p: &FilesPalette, cx: &App) -> AnyElement {
        let says: SharedString = match why_not(cx) {
            Some(error) => t!("The network couldn't be searched: {error}", error = error),
            None => t!("No devices found. Windows only finds them while network discovery is turned on."),
        };
        col()
            .id("fg-network-nothing")
            .test_support()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .child(
                div()
                    .max_w(px(480.))
                    .text_center()
                    .text_size(TEXT)
                    .text_color(p.text_secondary)
                    .child(says),
            )
            .child(Self::button("fg-network-settings", t!("Network settings"), p, |cx| {
                cx.open_url(SETTINGS);
            }))
            .into_any_element()
    }
}

impl Render for NetworkPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let filter = explorer::explorer(cx)
            .read(cx)
            .pane_tab(self.pane)
            .map(|tab| tab.filter.clone());
        let all = matching(found(cx), &filter.unwrap_or_default());
        let empty = found(cx).is_empty() && !is_looking(cx);
        let shown = groups(&all).into_iter();
        let shown: Vec<AnyElement> = shown
            .map(|(kind, devices)| Self::group(kind, &devices, &p, cx))
            .collect();
        col()
            .id("fg-network")
            .role(Role::Group)
            .aria_label(t!("Network"))
            .test_support()
            .track_focus(&self.focus)
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .p(BESIDE)
            .gap(BETWEEN)
            .child(Self::head(all.len(), &p, cx))
            .children(shown)
            .children(empty.then(|| Self::nothing(&p, cx)))
    }
}
