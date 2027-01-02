//! How the files are called that say how a folder looks: its `desktop.ini`, and GFiles' own icons for folders. Such an icon is
//! a folder in a color, with a sign on it or none. It is a file in the folder that has it, so it goes wherever the folder goes,
//! and the file's name says how it looks.

use std::fmt::Write as _;

/// Where Windows keeps how a folder looks.
const INI: &str = "desktop.ini";
/// How the names of these files begin and end.
const BEGINS: &str = ".gfiles-folder-";
/// How those begin that Glint draws. They look alike and are taken for our own.
const BEGINS_IN_GLINT: &str = ".glint-folder-";
const ENDS: &str = ".ico";
/// The most characters in the name of a sign.
const MOST: usize = 64;

/// How an icon of GFiles' own for a folder looks.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Drawn {
    /// The color of the folder, as `0xRRGGBB`.
    pub color: u32,
    /// What the sign on it is called in Lucide's set.
    pub sign: Option<String>,
}

impl Drawn {
    /// The one that the file called `name` is.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        let look = name
            .strip_prefix(BEGINS)
            .or_else(|| name.strip_prefix(BEGINS_IN_GLINT))?
            .strip_suffix(ENDS)?;
        let (color, sign) = match look.split_once('-') {
            Some((color, sign)) => (color, Some(sign)),
            None => (look, None),
        };
        let is_color = color.len() == 6 && color.bytes().all(|digit| matches!(digit, b'0'..=b'9' | b'a'..=b'f'));
        let is_sign = |sign: &str| {
            let is_in_one = |letter: u8| matches!(letter, b'a'..=b'z' | b'0'..=b'9' | b'-');
            (1..=MOST).contains(&sign.len()) && sign.bytes().all(is_in_one)
        };
        (is_color && sign.is_none_or(is_sign)).then_some(())?;
        Some(Self {
            color: u32::from_str_radix(color, 16).ok()?,
            sign: sign.map(str::to_owned),
        })
    }

    /// What its file is called.
    #[must_use]
    pub fn file_name(&self) -> String {
        let mut name = format!("{BEGINS}{:06x}", self.color & 0x00ff_ffff);
        if let Some(sign) = &self.sign {
            // Writing to a text can't fail.
            let _ = write!(name, "-{sign}");
        }
        name.push_str(ENDS);
        name
    }
}

/// Whether the file called `name` in a folder says how the folder looks, as its `desktop.ini` and an icon that GFiles has drawn
/// for it do. It is the folder's own then, and nothing that somebody keeps in it.
#[must_use]
pub fn is_of_the_look(name: &str) -> bool {
    name.eq_ignore_ascii_case(INI) || Drawn::named(name).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_files_name_says_how_the_icon_looks() {
        for (color, sign, name) in [
            (0x003b_82f6, None, ".gfiles-folder-3b82f6.ico"),
            (0x0000_00ff, Some("star"), ".gfiles-folder-0000ff-star.ico"),
            (0x003b_82f6, Some("gamepad-2"), ".gfiles-folder-3b82f6-gamepad-2.ico"),
        ] {
            let drawn = Drawn {
                color,
                sign: sign.map(str::to_owned),
            };
            assert_eq!(drawn.file_name(), name);
            assert_eq!(Drawn::named(name), Some(drawn));
        }
        let same = |name: &str| Drawn::named(name).expect("it is one");
        assert_eq!(
            same(".glint-folder-3b82f6-star.ico"),
            same(".gfiles-folder-3b82f6-star.ico")
        );
        for other in [
            "folder.ico",
            ".gfiles-folder-.ico",
            ".gfiles-folder-3b82f.ico",
            ".gfiles-folder-3B82F6.ico",
            ".gfiles-folder-+3b82f.ico",
            ".gfiles-folder-3b82f6-.ico",
            r".gfiles-folder-3b82f6-..\a.ico",
            ".gfiles-folder-3b82f6-star.png",
        ] {
            assert_eq!(Drawn::named(other), None, "{other}");
        }
    }

    #[test]
    fn what_says_how_a_folder_looks_is_known_by_its_name() {
        for name in [
            "desktop.ini",
            "Desktop.ini",
            ".gfiles-folder-3b82f6-star.ico",
            ".gfiles-folder-3b82f6.ico",
        ] {
            assert!(is_of_the_look(name), "{name}");
        }
        for name in [
            "folder.ico",
            "desktop.ini.txt",
            ".glint-marks",
            ".gfiles-folder-red.ico",
        ] {
            assert!(!is_of_the_look(name), "{name}");
        }
    }
}
