//! How lists behave where people differ: what they leave out, what a click does, and how dates and sizes are written.
//!
//! [`Habits::default`] is how Glint behaves. An app that offers a choice sets its own with [`set_habits`]; they count
//! for the whole process. Drawing a row reads them, so they lie in one atomic number.

use std::sync::atomic::{AtomicU32, Ordering};

/// How dates are written in a list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Dates {
    /// "Today 21:31", then the short date and the time.
    #[default]
    Named,
    /// "5 minutes ago" for a week, then the long date.
    Relative,
    /// The short date and the time, as Windows writes them.
    System,
    /// "2026-12-23 21:31:07".
    Universal,
}

impl Dates {
    /// All of them, in the order they are offered.
    pub const ALL: [Self; 4] = [Self::Named, Self::Relative, Self::System, Self::Universal];

    /// The word it is kept as.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Named => "named",
            Self::Relative => "relative",
            Self::System => "system",
            Self::Universal => "universal",
        }
    }

    /// The one kept as `key`.
    #[must_use]
    pub fn of_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|dates| dates.key() == key)
    }
}

/// How sizes are written in a list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Sizes {
    /// 1 KB is 1024 bytes, as Windows writes it.
    #[default]
    Windows,
    /// 1 KiB is 1024 bytes.
    Binary,
    /// 1 KB is 1000 bytes.
    Decimal,
}

impl Sizes {
    /// All of them, in the order they are offered.
    pub const ALL: [Self; 3] = [Self::Windows, Self::Binary, Self::Decimal];

    /// The word it is kept as.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Binary => "binary",
            Self::Decimal => "decimal",
        }
    }

    /// The one kept as `key`.
    #[must_use]
    pub fn of_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|sizes| sizes.key() == key)
    }
}

/// How a folder opens that has no layout of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FirstLayout {
    /// As the tab showed the one before.
    #[default]
    AsLeft,
    /// As suits what is in it: a grid for pictures, videos and music, and rows with columns for the rest.
    Adaptive,
    /// Rows with columns.
    Details,
    /// Names in columns.
    Names,
    /// Cards.
    Cards,
    /// Tiles.
    Grid,
    /// The folder between the ones above and below it.
    Columns,
    /// Rows with columns, where folders open in place.
    Tree,
}

impl FirstLayout {
    /// Every one.
    pub const ALL: [Self; 8] = [
        Self::AsLeft,
        Self::Adaptive,
        Self::Details,
        Self::Names,
        Self::Cards,
        Self::Grid,
        Self::Columns,
        Self::Tree,
    ];

    /// The word it is kept as.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::AsLeft => "as_left",
            Self::Adaptive => "adaptive",
            Self::Details => "details",
            Self::Names => "names",
            Self::Cards => "cards",
            Self::Grid => "grid",
            Self::Columns => "columns",
            Self::Tree => "tree",
        }
    }

    /// The one kept as `key`.
    #[must_use]
    pub fn of_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|layout| layout.key() == key)
    }
}

/// How lists behave.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "each is a switch of its own")]
pub struct Habits {
    /// Names that start with a dot are shown.
    pub dot_files: bool,
    /// Protected system files are shown where hidden items are.
    pub system_files: bool,
    /// Files' names are shown with their extension.
    pub extensions: bool,
    /// Changing a file's extension asks first.
    pub warn_extension: bool,
    /// One click opens a file.
    pub click_opens_files: bool,
    /// One click opens a folder.
    pub click_opens_folders: bool,
    /// Resting the pointer on an item selects it.
    pub hover_selects: bool,
    /// A double click on empty space goes to the folder above.
    pub blank_goes_up: bool,
    /// Selected items have a check box.
    pub check_boxes: bool,
    /// A folder opens in a tab of its own.
    pub folders_in_new_tab: bool,
    /// A tab opened beside the one in front comes to the front.
    pub follow_new_tab: bool,
    /// Going up selects the folder that was left.
    pub select_left_folder: bool,
    /// An item's label and its tags are named after its name.
    pub mark_names: bool,
    /// Where a folder's layout goes by what is in it, pictures and videos are shown side by side, not as a grid.
    pub adaptive_photos: bool,
    /// A second click on the name of the item that is selected renames it, once it can't be a double click.
    pub slow_click_renames: bool,
    /// Ctrl+Tab goes to the tab that was used last, and further back while Ctrl is held.
    pub tabs_by_use: bool,
    /// An archive goes to the Recycle Bin once everything in it was extracted.
    pub recycle_extracted: bool,
    /// Every layout is offered, the names and the cards too. The app says so, not the person: it is no [`Switch`].
    pub all_layouts: bool,
    /// Every column is offered, those for properties of Windows too, in any order. The app says so, as above.
    pub all_columns: bool,
    /// How a folder without a layout of its own opens, while each folder can have one.
    pub first_layout: FirstLayout,
    /// How dates are written.
    pub dates: Dates,
    /// How sizes are written.
    pub sizes: Sizes,
}

impl Default for Habits {
    fn default() -> Self {
        GLINT
    }
}

/// How Glint behaves.
const GLINT: Habits = Habits {
    dot_files: true,
    system_files: true,
    extensions: true,
    warn_extension: false,
    click_opens_files: false,
    click_opens_folders: false,
    hover_selects: false,
    blank_goes_up: false,
    check_boxes: false,
    folders_in_new_tab: false,
    follow_new_tab: false,
    select_left_folder: true,
    mark_names: false,
    adaptive_photos: false,
    slow_click_renames: false,
    tabs_by_use: false,
    recycle_extracted: false,
    all_layouts: false,
    all_columns: false,
    first_layout: FirstLayout::AsLeft,
    dates: Dates::Named,
    sizes: Sizes::Windows,
};

/// A switch of [`Habits`], and the word it is kept as.
pub type Switch = (&'static str, fn(&mut Habits) -> &mut bool);

/// Every switch.
pub const SWITCHES: [Switch; 17] = [
    ("dot_files", |habits| &mut habits.dot_files),
    ("system_files", |habits| &mut habits.system_files),
    ("extensions", |habits| &mut habits.extensions),
    ("warn_extension", |habits| &mut habits.warn_extension),
    ("click_opens_files", |habits| &mut habits.click_opens_files),
    ("click_opens_folders", |habits| &mut habits.click_opens_folders),
    ("hover_selects", |habits| &mut habits.hover_selects),
    ("blank_goes_up", |habits| &mut habits.blank_goes_up),
    ("check_boxes", |habits| &mut habits.check_boxes),
    ("folders_in_new_tab", |habits| &mut habits.folders_in_new_tab),
    ("follow_new_tab", |habits| &mut habits.follow_new_tab),
    ("select_left_folder", |habits| &mut habits.select_left_folder),
    ("mark_names", |habits| &mut habits.mark_names),
    ("adaptive_photos", |habits| &mut habits.adaptive_photos),
    ("slow_click_renames", |habits| &mut habits.slow_click_renames),
    ("tabs_by_use", |habits| &mut habits.tabs_by_use),
    ("recycle_extracted", |habits| &mut habits.recycle_extracted),
];

/// Where the two bits of the dates begin, those of the sizes, and the three of the first layout.
const DATES: u32 = 12;
const SIZES: u32 = 14;
const FIRST: u32 = 18;

static NOW: AtomicU32 = AtomicU32::new(GLINT.pack());

impl Habits {
    /// How Glint behaves, for a constant that differs from it.
    pub const GLINT: Self = GLINT;

    const fn pack(self) -> u32 {
        const fn bit(on: bool, at: u32) -> u32 {
            (on as u32) << at
        }
        bit(self.dot_files, 0)
            | bit(self.system_files, 1)
            | bit(self.extensions, 2)
            | bit(self.warn_extension, 3)
            | bit(self.click_opens_files, 4)
            | bit(self.click_opens_folders, 5)
            | bit(self.hover_selects, 6)
            | bit(self.blank_goes_up, 7)
            | bit(self.check_boxes, 8)
            | bit(self.folders_in_new_tab, 9)
            | bit(self.follow_new_tab, 10)
            | bit(self.select_left_folder, 11)
            | bit(self.mark_names, 16)
            | bit(self.all_layouts, 17)
            | bit(self.all_columns, 21)
            | bit(self.adaptive_photos, 22)
            | bit(self.slow_click_renames, 23)
            | bit(self.tabs_by_use, 24)
            | bit(self.recycle_extracted, 25)
            | ((self.dates as u32) << DATES)
            | ((self.sizes as u32) << SIZES)
            | ((self.first_layout as u32) << FIRST)
    }

    const fn unpack(bits: u32) -> Self {
        const fn on(bits: u32, bit: u32) -> bool {
            (bits >> bit) & 1 == 1
        }
        Self {
            dot_files: on(bits, 0),
            system_files: on(bits, 1),
            extensions: on(bits, 2),
            warn_extension: on(bits, 3),
            click_opens_files: on(bits, 4),
            click_opens_folders: on(bits, 5),
            hover_selects: on(bits, 6),
            blank_goes_up: on(bits, 7),
            check_boxes: on(bits, 8),
            folders_in_new_tab: on(bits, 9),
            follow_new_tab: on(bits, 10),
            select_left_folder: on(bits, 11),
            mark_names: on(bits, 16),
            all_layouts: on(bits, 17),
            all_columns: on(bits, 21),
            adaptive_photos: on(bits, 22),
            slow_click_renames: on(bits, 23),
            tabs_by_use: on(bits, 24),
            recycle_extracted: on(bits, 25),
            first_layout: match (bits >> FIRST) & 7 {
                1 => FirstLayout::Adaptive,
                2 => FirstLayout::Details,
                3 => FirstLayout::Names,
                4 => FirstLayout::Cards,
                5 => FirstLayout::Grid,
                6 => FirstLayout::Columns,
                7 => FirstLayout::Tree,
                _ => FirstLayout::AsLeft,
            },
            dates: Dates::ALL[((bits >> DATES) & 3) as usize],
            sizes: match (bits >> SIZES) & 3 {
                1 => Sizes::Binary,
                2 => Sizes::Decimal,
                _ => Sizes::Windows,
            },
        }
    }
}

/// How lists behave now.
#[must_use]
pub fn habits() -> Habits {
    Habits::unpack(NOW.load(Ordering::Relaxed))
}

/// Has lists behave like this from the next frame on. Rows that are there already are made again by whoever sets it.
pub fn set_habits(habits: Habits) {
    NOW.store(habits.pack(), Ordering::Relaxed);
}

/// Held by a test that sets the habits, and by one that needs them to be Glint's: tests of a crate share one process.
#[cfg(test)]
pub(crate) static HABITS_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_first_layout_survives_being_packed_and_kept() {
        for first_layout in FirstLayout::ALL {
            let wanted = Habits { first_layout, ..GLINT };
            assert_eq!(Habits::unpack(wanted.pack()), wanted);
            assert_eq!(FirstLayout::of_key(first_layout.key()), Some(first_layout));
        }
        assert_eq!(FirstLayout::of_key("moon"), None);
    }

    #[test]
    fn every_value_survives_being_packed() {
        for dates in Dates::ALL {
            for sizes in Sizes::ALL {
                let wanted = Habits { dates, sizes, ..GLINT };
                assert_eq!(Habits::unpack(wanted.pack()), wanted);
                assert_eq!(
                    (Dates::of_key(dates.key()), Sizes::of_key(sizes.key())),
                    (Some(dates), Some(sizes))
                );
            }
        }
        for (key, switch) in SWITCHES {
            let mut wanted = GLINT;
            *switch(&mut wanted) ^= true;
            let mut read = Habits::unpack(wanted.pack());
            assert_eq!(read, wanted, "{key}");
            assert_ne!(read, GLINT, "{key} is one of its own");
            *switch(&mut read) ^= true;
            assert_eq!(read, GLINT, "{key} changes nothing else");
        }
    }

    #[test]
    fn what_an_app_offers_survives_being_packed() {
        for (all_layouts, all_columns) in [(true, false), (false, true), (true, true)] {
            let wanted = Habits {
                all_layouts,
                all_columns,
                ..GLINT
            };
            assert_eq!(Habits::unpack(wanted.pack()), wanted);
        }
    }

    #[test]
    fn without_an_app_the_habits_are_glints() {
        let _lock = HABITS_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(habits(), Habits::default());
    }
}
