//! `extension.json`: what an extension is, what it adds and what it wants to be allowed.

use crate::Error;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The most commands, or previews, one extension adds.
const MOST_PARTS: usize = 50;
/// The most endings one of them is for, and the most hosts.
const MOST_WORDS: usize = 100;
/// The most servers: the person is to read all of them.
const MOST_HOSTS: usize = 10;
/// The most letters of a name or a title.
const MOST_NAME: usize = 80;
/// The most letters of a longer text.
const MOST_TEXT: usize = 500;

/// A text, the same in every language or one for each.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Text {
    /// The same in all.
    One(String),
    /// By the languages' codes, as `en` and `de`.
    Each(BTreeMap<String, String>),
}

impl Default for Text {
    fn default() -> Self {
        Self::One(String::new())
    }
}

impl Text {
    /// The text in `language`, else in English, else the first there is.
    #[must_use]
    pub fn in_language(&self, language: &str) -> &str {
        match self {
            Self::One(text) => text,
            Self::Each(texts) => {
                let short = language.split(['-', '_']).next().unwrap_or(language);
                let found = [language, short, "en"].into_iter().find_map(|code| texts.get(code));
                found.or_else(|| texts.values().next()).map_or("", String::as_str)
            }
        }
    }

    /// Whether there is one for those whose language isn't among them.
    fn is_for_all(&self) -> bool {
        match self {
            Self::One(_) => true,
            Self::Each(texts) => texts.contains_key("en"),
        }
    }

    fn all(&self) -> Vec<&str> {
        match self {
            Self::One(text) => vec![text],
            Self::Each(texts) => texts.values().map(String::as_str).collect(),
        }
    }
}

/// What an extension may read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reads {
    /// Nothing. It gets the names of what is selected.
    #[default]
    Nothing,
    /// What is selected, and what is in the folders among it.
    Selection,
    /// Everything in the folder shown and below it.
    Folder,
}

/// What an extension wants to be allowed. A right that isn't known here is refused with the manifest: it must not go
/// unsaid.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Rights {
    /// What it may read.
    pub read: Reads,
    /// It may make new files and folders in the folder shown, and give what is selected another name.
    pub write: bool,
    /// The servers it may talk to.
    pub hosts: BTreeSet<String>,
    /// It may put text on the clipboard.
    pub clipboard: bool,
}

impl Rights {
    /// Whether `old` allowed all of this already.
    #[must_use]
    pub fn within(&self, old: &Self) -> bool {
        self.read <= old.read
            && (!self.write || old.write)
            && (!self.clipboard || old.clipboard)
            && self.hosts.is_subset(&old.hosts)
    }

    /// Whether it wants nothing at all.
    #[must_use]
    pub fn is_nothing(&self) -> bool {
        self.within(&Self::default())
    }
}

/// What a command is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum On {
    /// Files.
    #[default]
    Files,
    /// Folders.
    Folders,
    /// Both.
    Any,
    /// The folder shown, with nothing selected.
    Background,
}

/// A command.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Command {
    /// The name of its function in `commands`.
    pub id: String,
    /// What it is called.
    pub title: Text,
    /// What it is for.
    #[serde(default)]
    pub on: On,
    /// The endings of the files it is for, without the dot. None for all.
    #[serde(default)]
    pub endings: Vec<String>,
    /// The most items it takes at once. None for any number.
    #[serde(default)]
    pub most: Option<usize>,
}

impl Command {
    /// Whether it is for these items: whether each is a folder, and its ending in small letters.
    pub fn fits<'a>(&self, mut items: impl ExactSizeIterator<Item = (bool, &'a str)>) -> bool {
        let count = items.len();
        if self.on == On::Background || count == 0 {
            return self.on == On::Background && count == 0;
        }
        self.most.is_none_or(|most| count <= most)
            && items.all(|(folder, ending)| {
                let kind = match self.on {
                    On::Files => !folder,
                    On::Folders => folder,
                    On::Any | On::Background => true,
                };
                kind && (folder || self.endings.is_empty() || self.endings.iter().any(|own| own == ending))
            })
    }
}

/// A preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    /// The name of its function in `previews`.
    pub id: String,
    /// The endings of the files it shows, without the dot.
    pub endings: Vec<String>,
}

/// An `extension.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// What it is kept under: small letters, digits and hyphens.
    pub id: String,
    /// What it is called.
    pub name: Text,
    /// Its version.
    pub version: String,
    /// What it does, in a sentence.
    #[serde(default)]
    pub description: Text,
    /// Who made it.
    #[serde(default)]
    pub author: String,
    /// Its JavaScript.
    #[serde(default = "main")]
    pub main: String,
    /// What it wants to be allowed.
    #[serde(default)]
    pub rights: Rights,
    /// What it adds to the menus and the palette.
    #[serde(default)]
    pub commands: Vec<Command>,
    /// What it shows files with.
    #[serde(default)]
    pub previews: Vec<Preview>,
}

fn main() -> String {
    "main.js".into()
}

impl Manifest {
    /// One of nothing, until the real one is read.
    pub(crate) fn empty() -> Self {
        Self {
            id: String::new(),
            name: Text::default(),
            version: String::new(),
            description: Text::default(),
            author: String::new(),
            main: main(),
            rights: Rights::default(),
            commands: Vec::new(),
            previews: Vec::new(),
        }
    }

    /// Reads one, and says what is wrong with it.
    ///
    /// # Errors
    ///
    /// When it isn't JSON, lacks something or has something in it that can't be.
    pub fn read(text: &str) -> Result<Self, Error> {
        let mut read: Self = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|error| Error::Manifest(tame(&error.to_string())))?;
        let all = read
            .commands
            .iter_mut()
            .map(|command| &mut command.endings)
            .chain(read.previews.iter_mut().map(|preview| &mut preview.endings));
        for ending in all.flatten() {
            *ending = ending.to_lowercase();
        }
        read.check().map_err(|why| Error::Manifest(tame(&why)))?;
        Ok(read)
    }

    /// Whether everything in it can be.
    ///
    /// # Errors
    ///
    /// What can't.
    fn check(&self) -> Result<(), String> {
        if !is_id(&self.id) {
            return Err(["the id can't be “", &self.id, "”: small letters, digits and hyphens"].concat());
        }
        let titles = self.commands.iter().flat_map(|command| command.title.all());
        for name in self.name.all().into_iter().chain(titles) {
            if !name.contains(char::is_alphanumeric) || !is_plain(name, MOST_NAME) {
                return Err(["not a name: “", name, "”"].concat());
            }
        }
        let mut texts = [&self.name, &self.description].into_iter();
        if !texts.all(Text::is_for_all) || !self.commands.iter().all(|command| command.title.is_for_all()) {
            return Err("a text for each language needs one for “en”".into());
        }
        for text in self.description.all().into_iter().chain([self.author.as_str()]) {
            if !is_plain(text, MOST_TEXT) {
                return Err("the description or the author can't be shown".into());
            }
        }
        if self.version.trim().is_empty() || !is_plain(&self.version, 40) {
            return Err("it has no version".into());
        }
        if !is_script(&self.main) {
            return Err(["not a script: “", &self.main, "”"].concat());
        }
        if let Some(host) = self.rights.hosts.iter().find(|host| !is_host(host)) {
            return Err(["not the name of a server: “", host, "”"].concat());
        }
        if self.commands.is_empty() && self.previews.is_empty() {
            return Err("it adds no commands and no previews".into());
        }
        let endings = || {
            let commands = self.commands.iter().map(|command| &command.endings);
            commands.chain(self.previews.iter().map(|preview| &preview.endings))
        };
        if self.commands.len() > MOST_PARTS
            || self.previews.len() > MOST_PARTS
            || self.rights.hosts.len() > MOST_HOSTS
            || endings().any(|endings| endings.len() > MOST_WORDS)
        {
            return Err("it adds too much".into());
        }
        if let Some(ending) = endings().flatten().find(|ending| !is_ending(ending)) {
            return Err(["not an ending: “", ending, "”"].concat());
        }
        let ids = |ids: Vec<&String>| {
            let known: BTreeSet<&String> = ids.iter().copied().collect();
            known.len() == ids.len() && ids.iter().all(|id| is_word(id))
        };
        let commands = ids(self.commands.iter().map(|command| &command.id).collect());
        if !commands || !ids(self.previews.iter().map(|preview| &preview.id).collect()) {
            return Err("each command and each preview needs an id of its own".into());
        }
        if self.previews.iter().any(|preview| preview.endings.is_empty()) {
            return Err("a preview needs endings".into());
        }
        Ok(())
    }
}

/// Whether `id` can be the name of a folder everywhere.
pub(crate) fn is_id(id: &str) -> bool {
    let letters = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    let short = !id.is_empty() && id.len() <= 64;
    short && !is_device(id) && id.chars().all(letters) && id.starts_with(|c: char| c != '-')
}

/// Whether `c` can't be seen, or moves, hides or turns around what stands beside it.
fn hides(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{ad}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}' | '\u{feff}' | '\u{ffa0}'
            | '\u{e0000}'..='\u{e0fff}')
}

/// Whether `text` can be shown as it is.
fn is_plain(text: &str, most: usize) -> bool {
    text.chars().count() <= most && !text.contains(hides)
}

/// `text` with parts of a manifest in it, so that it can be shown: its beginning, without what hides.
pub(crate) fn tame(text: &str) -> String {
    text.chars().filter(|c| !hides(*c)).take(300).collect()
}

/// Whether Windows takes `name` for a device, with any ending: `con`, `com1.txt`.
pub(crate) fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim_end().to_lowercase();
    let numbered = ["com", "lpt"].iter().any(|port| {
        let number = stem.strip_prefix(port);
        number.is_some_and(|number| number.chars().count() == 1 && number.chars().all(char::is_numeric))
    });
    numbered || ["con", "prn", "aux", "nul"].contains(&stem.as_str())
}

/// Whether `id` can be a function's name, in a menu's row and in a log.
fn is_word(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '$'))
}

fn is_ending(ending: &str) -> bool {
    let fits = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '+' | '~');
    !ending.is_empty() && ending.len() <= 32 && ending.chars().all(fits)
}

/// Whether `name` is a script in the extension's folder.
pub(crate) fn is_script(name: &str) -> bool {
    let js = [".js", ".mjs"].iter().any(|ending| name.ends_with(ending));
    js && is_inside(name)
}

/// Whether `name` leads to a file in the extension's folder, with `/` between the folders.
pub(crate) fn is_inside(name: &str) -> bool {
    let part = |part: &str| {
        let fits = |c: char| !c.is_control() && !matches!(c, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|');
        !part.is_empty()
            && part != ".."
            && part != "."
            && part.chars().all(fits)
            && !part.ends_with(['.', ' '])
            && !is_device(part)
    };
    name.len() <= 200 && name.split('/').all(part)
}

/// Whether `host` is the name of a server, and of one only: no number, and no name of a computer at home.
fn is_host(host: &str) -> bool {
    let part = |part: &str| {
        let fits = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        !part.is_empty() && part.len() <= 63 && part.chars().all(fits)
    };
    let last = host.rsplit('.').next().unwrap_or("");
    host.len() <= 253
        && host.contains('.')
        && host.split('.').all(part)
        && last.starts_with(|c: char| c.is_ascii_lowercase())
        && !["local", "localhost", "internal", "lan"].contains(&last)
}
