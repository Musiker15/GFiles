//! What becomes of each file, before anything does.

use crate::files::File;
use crate::limits::{is_in, real, refused_target};
use crate::rule::{Action, Folder};
use glint_win::volumes::NoDiskDialogs;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// A file and the rule it goes by, by its place among the folder's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chosen {
    /// The file.
    pub file: File,
    /// The rule, counted from 0.
    pub rule: usize,
}

/// What becomes of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// The file as it was found.
    pub file: File,
    /// The rule, counted from 0.
    pub rule: usize,
    /// What becomes of it.
    pub becomes: Becomes,
}

/// What becomes of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Becomes {
    /// It will be here, a place that nothing has yet.
    At(PathBuf),
    /// It goes to the Recycle Bin.
    Recycled,
    /// It stays, though a rule fits.
    Stays(Why),
}

/// Why a file stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The folder it would go to isn't there: its drive or server may be away. None is made, as this can be the place of
    /// one that is only closed.
    NoFolder,
    /// No rule may put a file into that folder.
    Refused,
    /// Windows gives it no place there.
    NoPlace,
    /// The pattern makes no name that Windows takes.
    NoName,
    /// The pattern asks for something the file doesn't say, like the title of a song that has none.
    NoDetail,
    /// The Recycle Bin of its drive doesn't take it, so it would be gone.
    NoBin,
}

/// The name that a pattern makes for a file, where `{n}` is the number, or why there is none.
pub type Names<'a> = dyn Fn(&File, &str, i64) -> Result<String, Why> + 'a;

/// Where folders lead, each asked once.
#[derive(Default)]
pub(crate) struct Real(HashMap<PathBuf, PathBuf>);

impl Real {
    fn of(&mut self, folder: &Path) -> &Path {
        self.0.entry(folder.to_path_buf()).or_insert_with(|| real(folder))
    }

    /// Whether `folder` is `other` or in it, whichever ways lead to the two.
    fn is_in(&mut self, folder: &Path, other: &Path) -> bool {
        let other = self.of(other).to_path_buf();
        is_in(self.of(folder), &other)
    }
}

impl Action {
    /// Whether nothing is left to do for `file`: it is where it would go to, or has a name as the pattern makes them.
    /// Without that, a rule that runs by itself would put the date in front of a name every time.
    pub(crate) fn is_done(&self, file: &File, places: &mut Real) -> bool {
        match self {
            Self::Move(to) => file.path.parent().is_some_and(|folder| places.is_in(folder, to)),
            Self::Rename(pattern) => {
                let (stem, extension) = file.name.rsplit_once('.').unwrap_or((&file.name, ""));
                let is_made = |stem: &str| {
                    if pattern.contains("{ext}") {
                        looks_like(pattern, &format!("{stem}.{extension}"))
                    } else {
                        looks_like(pattern, stem)
                    }
                };
                is_made(stem) || without_number(stem).is_some_and(is_made)
            }
            Self::Recycle => false,
        }
    }
}

/// `stem` without the number that a file gets whose name was taken: `Trip` for `Trip (2)`.
fn without_number(stem: &str) -> Option<&str> {
    let (stem, number) = stem.strip_suffix(')')?.rsplit_once(" (")?;
    number.parse::<u32>().is_ok().then_some(stem)
}

/// Whether `pattern` could have made `name`: its own text, its dates and its numbers are there and in that order. A
/// pattern with none of these makes any name, and says nothing.
fn looks_like(pattern: &str, name: &str) -> bool {
    let mut asked = String::from("(?i)^");
    let mut says = false;
    let mut rest = pattern;
    while let Some((before, (token, behind))) = rest
        .split_once('{')
        .and_then(|(before, after)| Some((before, after.split_once('}')?)))
    {
        asked.push_str(&regex::escape(before));
        says |= !before.trim().is_empty();
        let (word, format) = token.split_once(':').unwrap_or((token, "yyyy-MM-dd"));
        let made = match word {
            "date" | "now" | "taken" => Some(moment(format)),
            "n" | "nn" | "nnn" | "track" => Some(r"\d+".into()),
            _ => None,
        };
        says |= made.is_some();
        asked.push_str(made.as_deref().unwrap_or(".*"));
        rest = behind;
    }
    asked.push_str(&regex::escape(rest));
    asked.push('$');
    says |= !rest.trim().is_empty();
    says && Regex::new(&asked).is_ok_and(|asked| asked.is_match(name))
}

/// What a moment in `format` looks like, as Batch rename writes it: each run of a date's or clock's letters is a number.
fn moment(format: &str) -> String {
    let mut made = String::new();
    let mut last = None;
    for character in format.chars() {
        if !matches!(character, 'y' | 'M' | 'd' | 'H' | 'm' | 's') {
            made.push_str(&regex::escape(character.encode_utf8(&mut [0; 4])));
        } else if last != Some(character) {
            made.push_str(r"\d+");
        }
        last = Some(character);
    }
    made
}

/// What becomes of each of `chosen` by the rules of `folder`, with the names that `names` makes. Nothing goes where
/// something is or where another one goes: its name gets a number.
#[must_use]
pub fn plan(folder: &Folder, chosen: Vec<Chosen>, names: &Names) -> Vec<Step> {
    let mut places = Places::default();
    let mut numbers: HashMap<usize, i64> = HashMap::new();
    let mut targets: HashMap<PathBuf, Option<Why>> = HashMap::new();
    let step = |Chosen { file, rule }: Chosen| {
        let becomes = match &folder.rules.get(rule)?.then {
            Action::Recycle => Becomes::Recycled,
            Action::Move(to) => match targets.entry(to.clone()).or_insert_with(|| closed(to)) {
                Some(why) => Becomes::Stays(*why),
                None => places
                    .free(to, &file.name)
                    .map_or(Becomes::Stays(Why::NoPlace), Becomes::At),
            },
            Action::Rename(pattern) => {
                let number = numbers.entry(rule).or_insert(1);
                match renamed(&file, pattern, number, &mut places, names) {
                    Ok(place) => Becomes::At(place),
                    Err(why) => Becomes::Stays(why),
                }
            }
        };
        Some(Step { file, rule, becomes })
    };
    chosen.into_iter().filter_map(step).collect()
}

/// Why no file goes into `to`.
fn closed(to: &Path) -> Option<Why> {
    let _no_dialogs = NoDiskDialogs::on_this_thread();
    if refused_target(to).is_some() {
        Some(Why::Refused)
    } else {
        (!to.is_dir()).then_some(Why::NoFolder)
    }
}

/// The place `file` gets by `pattern`. `number` is what `{n}` starts at, and what the next file's does.
///
/// # Errors
///
/// Why it stays.
fn renamed(file: &File, pattern: &str, number: &mut i64, places: &mut Places, names: &Names) -> Result<PathBuf, Why> {
    let folder = file.path.parent().ok_or(Why::NoPlace)?;
    let counts = ["{n}", "{nn}", "{nnn}"].iter().any(|token| pattern.contains(token));
    let made = |number: i64| {
        names(file, pattern, number).and_then(|name| (name != file.name).then_some(name).ok_or(Why::NoName))
    };
    if !counts {
        let name = made(*number)?;
        // Its own name in other letters is no other file's.
        return if name.to_lowercase() == file.name.to_lowercase() {
            Ok(folder.join(&name))
        } else {
            places.free(folder, &name).ok_or(Why::NoPlace)
        };
    }
    for _ in 0..MOST_TRIES {
        let name = made(*number);
        *number += 1;
        match places.take(folder.join(name?)) {
            Taking::Free(place) => return Ok(place),
            Taking::Taken => {}
            Taking::Refused => break,
        }
    }
    Err(Why::NoPlace)
}

/// How many numbers are tried for a name that is taken.
const MOST_TRIES: u32 = 100_000;

/// The most characters that Windows takes in a name.
const LONGEST: usize = 255;

/// What became of the wish for a place.
enum Taking {
    /// Nothing is there, and nothing else goes there.
    Free(PathBuf),
    /// Something is there or goes there.
    Taken,
    /// Windows doesn't say what is there, or there can't be anything called so.
    Refused,
}

/// The places that files get.
#[derive(Default)]
struct Places {
    /// In small letters.
    given: HashSet<String>,
}

impl Places {
    /// `place` if nothing is there and nothing goes there.
    fn take(&mut self, place: PathBuf) -> Taking {
        match place.symlink_metadata() {
            Ok(_) => Taking::Taken,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                let key = glint_model::paths::into_text(&place).to_lowercase();
                if self.given.insert(key) {
                    Taking::Free(place)
                } else {
                    Taking::Taken
                }
            }
            Err(_) => Taking::Refused,
        }
    }

    /// The place in `folder` for something called `name`, with a number where that is taken.
    fn free(&mut self, folder: &Path, name: &str) -> Option<PathBuf> {
        for number in 1..=MOST_TRIES {
            match self.take(folder.join(numbered(name, number))) {
                Taking::Free(place) => return Some(place),
                Taking::Taken => {}
                Taking::Refused => return None,
            }
        }
        None
    }
}

/// `name` with a number before its extension, as Windows gives one: `a (2).txt`. The first is `name` itself. A name that
/// gets too long with it loses its end.
fn numbered(name: &str, number: u32) -> String {
    if number == 1 {
        return name.into();
    }
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name, String::new()),
    };
    let behind = format!(" ({number}){extension}");
    let mut room = LONGEST.saturating_sub(behind.encode_utf16().count());
    let kept: String = stem
        .chars()
        .take_while(|character| {
            let left = room.checked_sub(character.len_utf16());
            room = left.unwrap_or(0);
            left.is_some()
        })
        .collect();
    format!("{kept}{behind}")
}

/// Those of `steps` that can still be done as they were planned. One whose file changed or is gone since the preview is
/// left alone, as is one whose place was taken or whose folder went away.
#[must_use]
pub fn still_there(steps: Vec<Step>) -> Vec<Step> {
    let _no_dialogs = NoDiskDialogs::on_this_thread();
    let is_same = |file: &File| File::at(&file.path).is_some_and(|now| now == *file);
    let has_place = |step: &Step| match &step.becomes {
        Becomes::At(place) => {
            let free = matches!(place.symlink_metadata(), Err(error) if error.kind() == ErrorKind::NotFound);
            // Another spelling of its own name is there already: itself.
            (free || is_in(place, &step.file.path)) && place.parent().is_some_and(Path::is_dir)
        }
        Becomes::Recycled | Becomes::Stays(_) => true,
    };
    let still = |step: &Step| is_same(&step.file) && has_place(step);
    steps.into_iter().filter(still).collect()
}
