//! What a place is called and the picture it carries, the same in a tab, the sidebar and the home page.

use crate::settings;
use glint_core::fsx::{Drive, DriveKind};
use glint_explorer::explorer::{Explorer, Tab, drive_at};
use glint_kit::kit::prelude::*;
use glint_kit::{art, t, theme};
use glint_model::location::{Location, Place};
use glint_model::paths::KnownId;

/// The orange of Files' home sign.
fn home_tone() -> Hsla {
    theme::hsl(24., 90., 55.)
}

/// What `location` is called. Glint's This PC is where Files' home page is, and carries its name.
#[must_use]
pub fn name(explorer: &Explorer, location: &Location) -> SharedString {
    if location.is_this_pc() {
        t!("Home page")
    } else {
        explorer.tab_name(location).into()
    }
}

/// What a tab is called: like where it is, or "Settings" while it shows them.
#[must_use]
pub fn tab_name(explorer: &Explorer, tab: &Tab, cx: &App) -> SharedString {
    if settings::shows(tab, cx) {
        t!("Settings")
    } else {
        name(explorer, &tab.location)
    }
}

/// What a place's picture shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    /// The home page.
    Home,
    /// A drive of this kind.
    Drive(DriveKind),
    /// A drive that `BitLocker` keeps locked.
    LockedDrive,
    /// Desktop, Documents and the others Windows knows.
    Known(KnownId),
    /// Any other folder.
    Folder,
    /// The Recycle Bin.
    RecycleBin,
    /// Glint's own Recent page.
    Recent,
    /// Glint's own Gallery page.
    Gallery,
    /// The network's page.
    Network,
    /// Another computer, with the folders it shares.
    Computer,
    /// The settings.
    Settings,
}

/// Which picture `tab` has.
#[must_use]
pub fn tab_glyph(explorer: &Explorer, tab: &Tab, cx: &App) -> Glyph {
    if settings::shows(tab, cx) {
        Glyph::Settings
    } else {
        glyph(explorer, &tab.location)
    }
}

/// Which picture `location` has.
#[must_use]
pub fn glyph(explorer: &Explorer, location: &Location) -> Glyph {
    match location {
        Location::Place(Place::ThisPc) => Glyph::Home,
        Location::Place(Place::RecycleBin) => Glyph::RecycleBin,
        Location::Place(Place::Recent) => Glyph::Recent,
        Location::Place(Place::Gallery) => Glyph::Gallery,
        Location::Place(Place::Network) => Glyph::Network,
        Location::Disk(path) => match drive_at(explorer.drives(), location) {
            Some(drive) => drive_glyph(drive),
            None if location.keeper().is_some() => Glyph::Computer,
            None => explorer.known_id_of(path).map_or(Glyph::Folder, Glyph::Known),
        },
        // One that was unplugged is no drive any more.
        Location::Device(_) if location.is_root() => Glyph::Drive(DriveKind::Device),
        Location::Archive { .. } | Location::Device(_) => Glyph::Folder,
    }
}

/// What a drive says that `BitLocker` keeps locked.
#[must_use]
pub fn locked() -> SharedString {
    // For translators: said of a drive that needs its password before it opens.
    t!("Locked")
}

/// Which picture `drive` has.
#[must_use]
pub fn drive_glyph(drive: &Drive) -> Glyph {
    if drive.locked {
        Glyph::LockedDrive
    } else {
        Glyph::Drive(drive.kind)
    }
}

/// The picture itself, `across` wide and high.
#[must_use]
pub fn picture(glyph: Glyph, across: Pixels, cx: &App) -> AnyElement {
    let sign = |name: IconName, tone: Hsla| icon(name).size(across).text_color(tone).into_any_element();
    match glyph {
        Glyph::Home => sign(IconName::House, home_tone()),
        Glyph::Drive(kind) => sign(drive_icon(kind), theme::tokens(cx).muted_foreground),
        Glyph::LockedDrive => sign(IconName::Lock, theme::tokens(cx).muted_foreground),
        Glyph::Known(id) => art::known_folder(id, across, cx).into_any_element(),
        Glyph::Folder => art::folder(across, theme::folder_tone(cx), None, cx).into_any_element(),
        Glyph::RecycleBin => sign(IconName::Trash, theme::place_tone(theme::Place::RecycleBin, cx)),
        Glyph::Recent => sign(IconName::Clock, theme::place_tone(theme::Place::Recent, cx)),
        Glyph::Network => sign(IconName::Network, theme::tokens(cx).muted_foreground),
        Glyph::Computer => sign(IconName::Monitor, theme::tokens(cx).muted_foreground),
        Glyph::Settings => sign(IconName::Settings, theme::tokens(cx).muted_foreground),
        Glyph::Gallery => sign(IconName::Images, theme::place_tone(theme::Place::Gallery, cx)),
    }
}
