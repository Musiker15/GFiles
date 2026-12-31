//! What can be wrong with a model.

use glint_model::{english, i18n};
use serde::{Deserialize, Serialize};
use std::io;

/// Why a file isn't shown as a model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Trouble {
    /// It is something else that has the same ending, such as a compiled `.obj` file.
    NotOne,
    /// There is nothing in it to be seen.
    Empty,
    /// It can't be read any further.
    Damaged,
    /// A file that it is made of isn't beside it.
    Missing(String),
    /// Its triangles are packed in a way that isn't read here.
    Packed(String),
    /// It is bigger than what is read.
    TooBig,
    /// The file couldn't be read: Windows' number for it, or what is known of it.
    Io(Option<i32>, String),
}

/// Of a name that a file says no more letters are repeated.
const MOST_SAID: usize = 100;

impl Trouble {
    /// The file called `name` isn't there. What is said of it is one short line, whatever the model says.
    pub(crate) fn missing(name: &str) -> Self {
        // What breaks the line or turns the letters after it around.
        let turns = |sign: char| matches!(sign, '\u{61C}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}');
        let last = name
            .rsplit(['/', '\\'])
            .find(|part| !part.is_empty())
            .unwrap_or_default();
        let mut letters = last.chars().filter(|sign| !sign.is_control() && !turns(*sign));
        let mut short: String = letters.by_ref().take(MOST_SAID).collect();
        if letters.next().is_some() {
            short.push('…');
        }
        Self::Missing(short)
    }
}

impl From<io::Error> for Trouble {
    fn from(error: io::Error) -> Self {
        // What a reader of a file in the file says of what it reads.
        match error.kind() {
            io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidInput => Self::Damaged,
            _ => Self::Io(error.raw_os_error(), error.to_string()),
        }
    }
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let said = |text, with: &[(&str, &str)]| i18n::t(i18n::current(), text, with).into_owned();
        f.write_str(&match self {
            Self::NotOne => said(english!("This isn't a 3D model."), &[]),
            Self::Empty => said(english!("There is nothing to see in this 3D model."), &[]),
            Self::Damaged => said(english!("This 3D model is damaged."), &[]),
            Self::Missing(name) => said(
                english!("This 3D model needs the file {name}, which isn't in its folder."),
                &[("name", name)],
            ),
            Self::Packed(way) => said(
                english!("This 3D model is packed in a way that can't be read here ({way})."),
                &[("way", way)],
            ),
            Self::TooBig => said(english!("This 3D model is too big to be shown."), &[]),
            Self::Io(_, why) => why.clone(),
        })
    }
}
