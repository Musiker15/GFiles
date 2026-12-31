//! Which buttons the toolbar has: Files' own, or those someone chose. They come in groups by occasion, one that is always
//! there and others for archives, pictures and so on.

mod dialog;

use crate::choices::choices;
use crate::commands::{self, Command};
use fg_import::{ALWAYS, OCCASIONS, OTHERWISE, Stands, ToolItem, Toolbar, first_toolbar};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::english;
use std::sync::LazyLock;

pub use dialog::open as customize;
#[cfg(test)]
pub(crate) use dialog::open_with;

/// The group with everything that can be made.
pub(crate) const NEW: &str = "NewItem";

/// Several commands behind one button (`Data/Commands/Manager/CommandGroupManager.cs`).
pub(crate) struct Group {
    /// Files' name for it.
    pub(crate) name: &'static str,
    /// What it is called, in English.
    pub(crate) what: &'static str,
    pub(crate) sign: IconName,
    codes: &'static [&'static str],
}

impl Group {
    pub(crate) fn commands(&self) -> impl Iterator<Item = &'static Command> + use<> {
        self.codes.iter().filter_map(|code| commands::of(code))
    }
}

pub(crate) static GROUPS: &[Group] = &[
    Group {
        name: NEW,
        what: english!("New"),
        sign: IconName::Plus,
        codes: &[
            "CreateFolder",
            "CreateFile",
            "CreateShortcutFromDialog",
            "NewDatabase",
            "AddItem",
        ],
    },
    Group {
        name: "Extract",
        what: english!("Extract"),
        sign: IconName::ArchiveRestore,
        codes: &[
            "DecompressArchive",
            "DecompressArchiveHereSmart",
            "DecompressArchiveHere",
            "DecompressArchiveToChildFolder",
        ],
    },
    Group {
        name: "SetAs",
        what: english!("Set as"),
        sign: IconName::Wallpaper,
        codes: &[
            "SetAsWallpaperBackground",
            "SetAsLockscreenBackground",
            "SetAsAppBackground",
            "SetAsSlideshowBackground",
        ],
    },
];

/// The group called `name`.
pub(crate) fn group(name: &str) -> Option<&'static Group> {
    GROUPS.iter().find(|group| group.name == name)
}

static FIRST: LazyLock<Toolbar> = LazyLock::new(first_toolbar);

/// The buttons for each occasion, as chosen.
pub(crate) fn toolbar(cx: &App) -> &Toolbar {
    choices(cx).toolbar_items.as_ref().unwrap_or(&FIRST)
}

/// What an occasion is called.
pub(crate) fn name_of(occasion: &str) -> SharedString {
    match occasion {
        "ArchiveFiles" => t!("Archives"),
        "BatchFiles" => t!("Scripts"),
        "PowerShellFiles" => t!("PowerShell scripts"),
        "ImageFiles" => t!("Pictures"),
        "MediaFiles" => t!("Music and videos"),
        "FontFiles" => t!("Fonts"),
        "DriverFiles" => t!("Drivers"),
        "CertificateFiles" => t!("Certificates"),
        "RecycleBin" => t!("Recycle Bin"),
        OTHERWISE => t!("Everything else"),
        _ => t!("Always there"),
    }
}

/// The commands a place in the toolbar stands for: one, those of its group, or none for a line and for what this version
/// doesn't know.
fn commands_of(item: &ToolItem) -> Vec<&'static Command> {
    match &item.stands {
        Stands::Command(code) => commands::of(code).into_iter().collect(),
        Stands::Group(name) => group(name).map(|group| group.commands().collect()).unwrap_or_default(),
        Stands::Line => Vec::new(),
    }
}

/// A place in the toolbar, with its commands and which of them can do something.
#[derive(Clone)]
pub(crate) struct Place {
    pub(crate) item: ToolItem,
    pub(crate) commands: Vec<&'static Command>,
    pub(crate) can: Vec<bool>,
}

/// What is to be in the toolbar now, with a line between the occasions. An occasion is there when one of the commands that
/// Files has for it can do something, whatever someone chose for it.
pub(crate) fn shown(cx: &App) -> Vec<Place> {
    let toolbar = toolbar(cx);
    let places = |items: Option<&Vec<ToolItem>>| -> Vec<Place> {
        let all = items.into_iter().flatten().cloned();
        all.map(|item| Place {
            commands: commands_of(&item),
            can: Vec::new(),
            item,
        })
        .collect()
    };
    let mut all: Vec<(Vec<Place>, Vec<&'static Command>)> = OCCASIONS
        .into_iter()
        .map(|occasion| {
            let telling = FIRST.get(occasion).into_iter().flatten().flat_map(commands_of);
            (places(toolbar.get(occasion)), telling.collect())
        })
        .collect();
    // All of them are asked for at once: what is selected can be a hundred thousand files.
    let asked = all.iter().flat_map(|(places, telling)| {
        let of_places = places.iter().flat_map(|place| place.commands.iter().copied());
        of_places.chain(telling.iter().copied())
    });
    let mut can = commands::can(&asked.collect::<Vec<_>>(), cx).into_iter();
    let mut told = Vec::new();
    for (places, telling) in &mut all {
        for place in places {
            place.can = can.by_ref().take(place.commands.len()).collect();
        }
        let tells: Vec<bool> = can.by_ref().take(telling.len()).collect();
        told.push(tells.contains(&true));
    }
    let special = |occasion: &str| ![ALWAYS, OTHERWISE].contains(&occasion);
    let any = OCCASIONS
        .iter()
        .zip(&told)
        .any(|(occasion, told)| special(occasion) && *told);
    let mut shown = Vec::new();
    for ((occasion, told), (places, _)) in OCCASIONS.iter().zip(told).zip(all) {
        let fits = match *occasion {
            ALWAYS => true,
            OTHERWISE => !any,
            _ => told,
        };
        if fits {
            shown.push(Place {
                item: ToolItem::new(Stands::Line),
                commands: Vec::new(),
                can: Vec::new(),
            });
            shown.extend(places);
        }
    }
    shown
}
