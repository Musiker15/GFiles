//! The connections to servers and clouds as the sidebar shows them. The window that makes them says here how each
//! stands.

use glint_kit::kit::prelude::*;
use glint_model::location::Location;

/// How a connection stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Not connected.
    Off,
    /// On its way there, or away from it.
    Busy,
    /// Connected, at this place on this PC.
    On(Location),
    /// It didn't work, or ended by itself.
    Failed,
}

/// A connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    /// Names it for good.
    pub id: String,
    /// What it is called.
    pub name: String,
    /// It leads to a cloud, not to a server.
    pub cloud: bool,
    /// How it stands.
    pub state: State,
}

impl Shown {
    /// The place it is at, once it is connected.
    #[must_use]
    pub fn place(&self) -> Option<&Location> {
        match &self.state {
            State::On(place) => Some(place),
            _ => None,
        }
    }
}

/// All of them, in every window of the app.
#[derive(Default)]
pub(crate) struct Connections(Vec<Shown>);

impl Global for Connections {}

/// The connections there are.
#[must_use]
pub fn shown(cx: &App) -> &[Shown] {
    cx.try_global::<Connections>().map_or(&[], |all| &all.0)
}

/// Whether `place` is the drive or the folder of one of them.
#[must_use]
pub fn is_at(place: &Location, cx: &App) -> bool {
    shown(cx).iter().filter_map(Shown::place).any(|own| own.same(place))
}

/// Shows these.
pub fn show(all: Vec<Shown>, cx: &mut App) {
    if shown(cx) != all {
        cx.set_global(Connections(all));
    }
}
