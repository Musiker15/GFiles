//! Themes: colors for the parts of the window, in place of the ones it has, as `AppResourcesService.cs` of Files has
//! them. A theme has one set for a light window and one for a dark one. A color that isn't set stays as it is.

use glint_model::english;
use serde_json::{Map, Value, json};

/// A part of the window that a theme colors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    /// All of the window, behind everything else.
    Window,
    /// The address bar, with the tab in front.
    AddressBar,
    /// The toolbar and the filter bar.
    Toolbar,
    /// The sidebar.
    Sidebar,
    /// The files.
    Files,
    /// The files in the panes the keyboard isn't in.
    OtherFiles,
    /// The info pane and the Shelf.
    InfoPane,
}

impl Area {
    /// Every one, as the dialog lists them.
    pub const ALL: [Self; 7] = [
        Self::Window,
        Self::AddressBar,
        Self::Toolbar,
        Self::Sidebar,
        Self::Files,
        Self::OtherFiles,
        Self::InfoPane,
    ];

    /// Its key in a theme's file.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Window => "window",
            Self::AddressBar => "address-bar",
            Self::Toolbar => "toolbar",
            Self::Sidebar => "sidebar",
            Self::Files => "files",
            Self::OtherFiles => "other-files",
            Self::InfoPane => "info-pane",
        }
    }

    /// Its name in Files' settings.
    #[must_use]
    pub fn in_files(self) -> &'static str {
        match self {
            Self::Window => "AppThemeBackgroundColor",
            Self::AddressBar => "AppThemeAddressBarBackgroundColor",
            Self::Toolbar => "AppThemeToolbarBackgroundColor",
            Self::Sidebar => "AppThemeSidebarBackgroundColor",
            Self::Files => "AppThemeFileAreaBackgroundColor",
            Self::OtherFiles => "AppThemeFileAreaSecondaryBackgroundColor",
            Self::InfoPane => "AppThemeInfoPaneBackgroundColor",
        }
    }
}

/// The colors of a window, each `0xAARRGGBB`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Colors([Option<u32>; Area::ALL.len()]);

impl Colors {
    /// The color of `area`, if it has one of its own.
    #[must_use]
    pub fn get(self, area: Area) -> Option<u32> {
        self.0[area as usize]
    }

    /// Gives `area` this color, or its usual one.
    pub fn set(&mut self, area: Area, color: Option<u32>) {
        self.0[area as usize] = color;
    }

    /// Whether everything has its usual color.
    #[must_use]
    pub fn is_empty(self) -> bool {
        self == Self::default()
    }

    /// Those of `read`, by the keys of the areas. What is no color is left out.
    fn read(read: &Value) -> Self {
        let mut colors = Self::default();
        for area in Area::ALL {
            colors.set(area, read[area.key()].as_str().and_then(color));
        }
        colors
    }

    fn write(self) -> Value {
        let one = |area: Area| Some((area.key().to_string(), json!(written(self.get(area)?))));
        Value::Object(Area::ALL.into_iter().filter_map(one).collect::<Map<_, _>>())
    }
}

/// The color that `text` is: `#RRGGBB`, or `#AARRGGBB` as XAML writes it. `None` for anything else, and for one that
/// can't be seen.
#[must_use]
pub fn color(text: &str) -> Option<u32> {
    let digits = text.trim().strip_prefix('#')?;
    if !digits.chars().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    let number = u32::from_str_radix(digits, 16).ok()?;
    let color = match digits.len() {
        6 => number | 0xFF00_0000,
        8 => number,
        _ => return None,
    };
    (color >> 24 != 0).then_some(color)
}

/// `color` as [`color`] reads it.
#[must_use]
pub fn written(color: u32) -> String {
    if color >> 24 == 0xFF {
        format!("#{:06X}", color & 0x00FF_FFFF)
    } else {
        format!("#{color:08X}")
    }
}

/// A theme.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Theme {
    /// What someone called it.
    pub name: String,
    /// The colors of a light window.
    pub light: Colors,
    /// The colors of a dark one.
    pub dark: Colors,
}

/// Why a file is no theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoTheme {
    /// It is something else.
    #[error("not a theme")]
    Other,
    /// It has no color this version knows.
    #[error("no colors")]
    Empty,
}

/// The longest name a theme has, in characters.
const LONGEST: usize = 60;
/// A theme's file is a few lines. Nothing longer is read.
pub const BIGGEST_FILE: u64 = 64 * 1024;
/// What a theme's file is told by, with the version of what is in it.
const KIND: &str = "gfiles-theme";

/// A name as it is kept: in one line, and not too long.
#[must_use]
pub fn theme_name(name: &str) -> String {
    // What can't be seen, or turns the direction of what follows, would make one name look like another.
    let hidden =
        |c: char| matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}');
    let name: String = name.chars().filter(|c| !hidden(*c)).collect();
    let words = name.split(|c: char| c.is_whitespace() || c.is_control());
    let name = words.filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ");
    name.chars().take(LONGEST).collect::<String>().trim_end().to_string()
}

/// `name`, or with a number after it where a theme in `themes` has it already. It is as long as a kept name may be.
#[must_use]
pub fn free_name(name: &str, themes: &[Theme]) -> String {
    let name = theme_name(name);
    let taken = |name: &str| themes.iter().any(|theme| theme.name == name);
    let mut free = name.clone();
    let mut number = 1usize;
    while taken(&free) {
        number += 1;
        let end = format!(" {number}");
        let start: String = name.chars().take(LONGEST - end.len()).collect();
        free = format!("{}{end}", start.trim_end());
    }
    free
}

impl Theme {
    /// The same colors in the light and in the dark.
    #[must_use]
    pub fn of_both(name: &str, colors: Colors) -> Self {
        Self {
            name: theme_name(name),
            light: colors,
            dark: colors,
        }
    }

    /// The theme in the file with these `bytes`. One without a name has an empty one.
    ///
    /// # Errors
    ///
    /// When it is no theme, or has no colors.
    pub fn read_file(bytes: &[u8]) -> Result<Self, NoTheme> {
        // Editors on Windows may write a mark before the text.
        let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
        let read: Value = serde_json::from_slice(bytes).map_err(|_| NoTheme::Other)?;
        if !read[KIND].is_number() {
            return Err(NoTheme::Other);
        }
        Self::read(&read).ok_or(NoTheme::Empty)
    }

    /// The theme's file.
    #[must_use]
    pub fn file(&self) -> String {
        let mut written = Map::from_iter([(KIND.to_string(), json!(1))]);
        if let Value::Object(own) = self.write() {
            written.extend(own);
        }
        // An object of texts can always be written.
        serde_json::to_string_pretty(&Value::Object(written)).unwrap_or_default()
    }

    /// The theme as it is kept among the settings. `None` without any color.
    #[must_use]
    pub fn read(read: &Value) -> Option<Self> {
        let theme = Self {
            name: theme_name(read["name"].as_str().unwrap_or_default()),
            light: Colors::read(&read["light"]),
            dark: Colors::read(&read["dark"]),
        };
        (!theme.light.is_empty() || !theme.dark.is_empty()).then_some(theme)
    }

    /// As [`Theme::read`] reads it.
    #[must_use]
    pub fn write(&self) -> Value {
        json!({ "name": self.name, "light": self.light.write(), "dark": self.dark.write() })
    }
}

/// The colors that Files offers for the window (`Data/Factories/AppThemeResourcesFactory.cs`), each with its word in the
/// settings and its name.
pub const PRESETS: &[(&str, &str, u32)] = &[
    ("yellow-gold", english!("Yellow gold"), 0x32FF_B900),
    ("orange-bright", english!("Orange bright"), 0x32F7_630C),
    ("brick-red", english!("Brick red"), 0x32D1_3438),
    ("mod-red", english!("Mod red"), 0x32FF_4343),
    ("red", english!("Red"), 0x32EA_005E),
    ("blue", english!("Blue"), 0x3200_78D7),
    ("iris-pastel", english!("Iris pastel"), 0x3287_64B8),
    ("violet-red-light", english!("Violet red light"), 0x32B1_46C2),
    ("cool-blue-bright", english!("Cool blue bright"), 0x3200_99BC),
    ("seafoam", english!("Seafoam"), 0x3200_B7C3),
    ("mint-light", english!("Mint light"), 0x3200_B294),
    ("gray", english!("Gray"), 0x327A_7574),
    ("green", english!("Green"), 0x3210_7C10),
    ("overcast", english!("Overcast"), 0x3276_7676),
    ("storm", english!("Storm"), 0x324C_4A48),
    ("blue-gray", english!("Blue gray"), 0x3269_797E),
    ("gray-dark", english!("Gray dark"), 0x324A_5459),
    ("camouflage", english!("Camouflage"), 0x327E_735F),
];

/// Which colors the window has.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Coloring {
    /// Its own.
    #[default]
    Usual,
    /// One of [`PRESETS`], by its word.
    Preset(String),
    /// A theme of the person's, by its name.
    Own(String),
}

/// The colors that are chosen, with the themes there are: what one choice in Files' settings can change here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Colored {
    /// Which the window has.
    pub coloring: Coloring,
    /// The person's themes.
    pub themes: Vec<Theme>,
}

/// What marks a preset among the names of themes, none of which begins with a tab.
const PRESET: char = '\t';

impl Coloring {
    /// As it is kept.
    #[must_use]
    pub fn write(&self) -> String {
        match self {
            Self::Usual => String::new(),
            Self::Preset(word) => format!("{PRESET}{word}"),
            Self::Own(name) => name.clone(),
        }
    }

    /// As [`Coloring::write`] wrote it.
    #[must_use]
    pub fn read(kept: &str) -> Self {
        match kept.strip_prefix(PRESET) {
            Some(word) => Self::Preset(word.into()),
            None if kept.is_empty() => Self::Usual,
            None => Self::Own(kept.into()),
        }
    }

    /// The colors it stands for, among the person's `themes`. One that is gone stands for the usual ones.
    #[must_use]
    pub fn theme(&self, themes: &[Theme]) -> Theme {
        match self {
            Self::Usual => Theme::default(),
            Self::Preset(word) => {
                let mut colors = Colors::default();
                let preset = PRESETS.iter().find(|(one, ..)| one == word);
                colors.set(Area::Window, preset.map(|(_, _, color)| *color));
                Theme::of_both("", colors)
            }
            Self::Own(name) => themes
                .iter()
                .find(|theme| theme.name == *name)
                .cloned()
                .unwrap_or_default(),
        }
    }
}

/// What of the desktop shows through the window (`Data/Enums/BackdropMaterialType.cs`), where anything does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Material {
    /// Windows 11's Mica Alt, or Mica where there is no other.
    #[default]
    MicaAlt,
    /// Mica, a little lighter.
    Mica,
    /// What is behind the window, blurred.
    Acrylic,
    /// The same with less color over it.
    ThinAcrylic,
}

impl Material {
    /// Every one, as the settings offer them.
    pub const ALL: [Self; 4] = [Self::MicaAlt, Self::Mica, Self::Acrylic, Self::ThinAcrylic];

    /// Whether it is what is behind the window, blurred.
    #[must_use]
    pub fn is_acrylic(self) -> bool {
        matches!(self, Self::Acrylic | Self::ThinAcrylic)
    }

    /// Its word in the settings.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::MicaAlt => "mica-alt",
            Self::Mica => "mica",
            Self::Acrylic => "acrylic",
            Self::ThinAcrylic => "thin-acrylic",
        }
    }

    /// The one with this word.
    #[must_use]
    pub fn of(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|material| material.key() == key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_read_as_files_writes_them() {
        for (text, read) in [
            ("#32FFB900", Some(0x32FF_B900)),
            (" #ffb900 ", Some(0xFFFF_B900)),
            ("#00000000", None),
            ("#00FFFFFF", None),
            ("FFB900", None),
            ("#FFB9", None),
            ("#+FB900", None),
            ("#FFB90G", None),
            ("", None),
        ] {
            assert_eq!(color(text), read, "{text}");
            if let Some(read) = read {
                assert_eq!(color(&written(read)), Some(read));
            }
        }
    }

    #[test]
    fn a_theme_comes_back_from_its_file() {
        let mut colors = Colors::default();
        colors.set(Area::Sidebar, Some(0x8012_3456));
        let theme = Theme {
            name: "Night\tshift".into(),
            dark: colors,
            ..Theme::default()
        };
        let mut marked = b"\xEF\xBB\xBF".to_vec();
        marked.extend(theme.file().bytes());
        let back = Theme::read_file(&marked).unwrap();
        assert_eq!((back.name.as_str(), back.dark), ("Night shift", colors));
        assert!(back.light.is_empty());
    }

    #[test]
    fn a_file_that_is_no_theme_is_told() {
        for (text, why) in [
            ("", NoTheme::Other),
            ("[]", NoTheme::Other),
            (r##"{"light": {"window": "#123456"}}"##, NoTheme::Other),
            (r#"{"gfiles-theme": 1, "name": "x"}"#, NoTheme::Empty),
            (
                r#"{"gfiles-theme": 1, "light": {"window": "red"}, "dark": 7}"#,
                NoTheme::Empty,
            ),
        ] {
            assert_eq!(Theme::read_file(text.as_bytes()), Err(why), "{text}");
        }
        // What a newer version adds is no reason to refuse it.
        let newer = r##"{"gfiles-theme": 2, "light": {"window": "#123456", "clock": "#111111"}}"##;
        assert!(Theme::read_file(newer.as_bytes()).is_ok());
        let long = theme_name(&format!(" a\n{}", "b".repeat(99)));
        assert_eq!(long.chars().count(), LONGEST);
        assert_eq!(theme_name("a\u{202E}gpj\u{200B}"), "agpj");
        assert_eq!(theme_name("\u{200B}"), "");
        // A second one of that name is still itself once it was kept.
        let first = Theme {
            name: long.clone(),
            ..Theme::default()
        };
        let second = free_name(&long, std::slice::from_ref(&first));
        assert!(second.ends_with(" 2") && second != long);
        assert_eq!(theme_name(&second), second);
    }

    #[test]
    fn what_was_chosen_comes_back_and_what_is_gone_is_the_usual() {
        for chosen in [
            Coloring::Usual,
            Coloring::Preset("seafoam".into()),
            Coloring::Own("seafoam".into()),
        ] {
            assert_eq!(Coloring::read(&chosen.write()), chosen);
        }
        let preset = Coloring::Preset("seafoam".into()).theme(&[]);
        assert_eq!(preset.dark.get(Area::Window), Some(0x3200_B7C3));
        assert_eq!(Coloring::Own("gone".into()).theme(&[]), Theme::default());
        assert_eq!(Coloring::Preset("gone".into()).theme(&[]), Theme::default());
        for material in Material::ALL {
            assert_eq!(Material::of(material.key()), Some(material));
        }
    }
}
