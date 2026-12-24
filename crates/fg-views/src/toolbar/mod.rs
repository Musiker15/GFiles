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
        codes: &["CreateFolder", "CreateFile", "CreateShortcutFromDialog", "AddItem"],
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

/// The commands an occasion is told by: it is there when one of those that Files has for it can do something.
fn telling(occasion: &str) -> Vec<&'static Command> {
    let items = FIRST.get(occasion).map(Vec::as_slice).unwrap_or_default();
    items
        .iter()
        .flat_map(|item| match &item.stands {
            Stands::Command(code) => commands::of(code).into_iter().collect(),
            Stands::Group(name) => group(name).map(|group| group.commands().collect()).unwrap_or_default(),
            Stands::Line => Vec::new(),
        })
        .collect()
}

/// What is to be in the toolbar now, with a line between the occasions.
pub(crate) fn shown(cx: &App) -> Vec<ToolItem> {
    let toolbar = toolbar(cx);
    let of = |occasion: &str| toolbar.get(occasion).cloned().unwrap_or_default();
    let mut all = of(ALWAYS);
    let special = OCCASIONS
        .into_iter()
        .filter(|occasion| ![ALWAYS, OTHERWISE].contains(occasion));
    let telling: Vec<_> = special.map(|occasion| (occasion, telling(occasion))).collect();
    let asked: Vec<_> = telling
        .iter()
        .flat_map(|(_, commands)| commands.iter().copied())
        .collect();
    let mut can = commands::can(&asked, cx).into_iter();
    let mut none = true;
    for (occasion, commands) in telling {
        // All of its answers are taken, whether the first is one or not.
        let can: Vec<bool> = can.by_ref().take(commands.len()).collect();
        if can.contains(&true) {
            none = false;
            all.push(ToolItem::new(Stands::Line));
            all.extend(of(occasion));
        }
    }
    if none {
        all.push(ToolItem::new(Stands::Line));
        all.extend(of(OTHERWISE));
    }
    all
}
