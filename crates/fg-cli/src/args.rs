//! What the arguments ask for.

use fg_convert::{Options, Quality, Target};
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

/// The most results of a search when nobody says how many.
const RESULTS: usize = 100;

/// The names a kind of file goes by, beside its own ending.
const OTHER_NAMES: [(&str, Target); 7] = [
    ("jpeg", Target::Jpeg),
    ("tiff", Target::Tiff),
    ("h264", Target::Mp4),
    ("h265", Target::Hevc),
    ("hevc", Target::Hevc),
    ("markdown", Target::Markdown),
    ("text", Target::Txt),
];

/// A command line that was understood.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    /// Opens folders, archives and the folders of files, or only shows GFiles.
    Open {
        paths: Vec<PathBuf>,
        new_window: bool,
    },
    /// Opens the folders of these and selects them there.
    Select {
        paths: Vec<PathBuf>,
    },
    /// Says what is open.
    State {
        json: bool,
    },
    /// Makes files into another kind.
    Convert {
        paths: Vec<PathBuf>,
        to: Target,
        options: Options,
        json: bool,
    },
    /// Finds files and folders by their names, with instant search.
    Search(Search),
    Help(Option<Topic>),
    Version,
}

/// A search.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Search {
    pub words: String,
    /// The folders to search below. None are all drives.
    pub folders: Vec<PathBuf>,
    pub most: usize,
    pub hidden: bool,
    pub json: bool,
}

/// A command with a page of help.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Topic {
    Open,
    Select,
    State,
    Convert,
    Search,
}

impl Topic {
    /// The command called `word`.
    fn of(word: &OsStr) -> Option<Self> {
        Some(match word.to_str()? {
            "open" => Self::Open,
            "select" => Self::Select,
            "state" => Self::State,
            "convert" => Self::Convert,
            "search" => Self::Search,
            _ => return None,
        })
    }
}

/// Why a command line isn't understood.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum Wrong {
    #[error("there is no option {0}")]
    Option(String),
    #[error("{0} needs something after it")]
    Missing(&'static str),
    #[error("{option} can't be “{value}”{}", hint(option))]
    Value { option: &'static str, value: String },
    #[error("there is nothing to {0}")]
    Nothing(&'static str),
    #[error("say what to convert to, for example --to pdf")]
    NoTarget,
    #[error("there is no command “{0}”")]
    Topic(String),
}

/// What an option can be, for one that has a list.
fn hint(option: &str) -> String {
    match option {
        "--to" => format!(". It can be {}", kinds()),
        "--quality" => ". It can be small, good or best".into(),
        _ => String::new(),
    }
}

/// The kinds of file `--to` takes, as they are typed.
pub(crate) fn kinds() -> String {
    let own = Target::ALL.iter().map(|&target| typed(target));
    own.collect::<Vec<_>>().join(", ")
}

/// What `target` is called on the command line: its ending, or `hevc` for the second kind of MP4.
fn typed(target: Target) -> &'static str {
    match target {
        Target::Hevc => "hevc",
        other => other.ext(),
    }
}

/// The kind of file called `name`.
fn target(name: &str) -> Option<Target> {
    let name = name.trim_start_matches('.').to_ascii_lowercase();
    let own = Target::ALL.into_iter().find(|&target| typed(target) == name);
    own.or_else(|| {
        let mut others = OTHER_NAMES.into_iter();
        others.find_map(|(other, target)| (other == name).then_some(target))
    })
}

/// The arguments of one command, read from the first to the last.
struct Rest<I> {
    args: I,
    /// After `--` everything is a name, also what begins with a dash.
    names_only: bool,
}

/// One argument.
enum Word {
    /// A path or a word to search for.
    Name(OsString),
    /// An option, with what stands behind its `=`.
    Option(String, Option<OsString>),
}

impl<I: Iterator<Item = OsString>> Rest<I> {
    fn next(&mut self) -> Option<Word> {
        let arg = self.args.next()?;
        let Some(text) = arg.to_str().filter(|text| !self.names_only && is_option(text)) else {
            return Some(Word::Name(arg));
        };
        if text == "--" {
            self.names_only = true;
            return self.next();
        }
        Some(match text.split_once('=') {
            Some((option, value)) => Word::Option(option.to_owned(), Some(value.into())),
            None => Word::Option(text.to_owned(), None),
        })
    }

    /// What `option` is set to: what stood behind its `=`, or else the next argument.
    ///
    /// # Errors
    ///
    /// When there is none.
    fn value(&mut self, option: &'static str, behind: Option<OsString>) -> Result<OsString, Wrong> {
        behind
            .or_else(|| self.args.next())
            .filter(|value| !value.is_empty())
            .ok_or(Wrong::Missing(option))
    }
}

/// Whether `text` is an option: a dash alone isn't.
fn is_option(text: &str) -> bool {
    text.len() > 1 && text.starts_with('-')
}

/// `value` as text for a message.
#[expect(clippy::disallowed_methods, reason = "a message about what was typed")]
fn said(value: &OsStr) -> String {
    value.to_string_lossy().into_owned()
}

/// Reads the arguments (without the program's name and without `--cli`).
///
/// # Errors
///
/// When they make no command.
pub(crate) fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command, Wrong> {
    let mut args = args.into_iter().peekable();
    let topic = match args.peek() {
        None => {
            return Ok(Command::Open {
                paths: Vec::new(),
                new_window: false,
            });
        }
        Some(first) if first == "help" => {
            args.next();
            return help(args.next().as_deref());
        }
        Some(first) if first == "--version" || first == "-V" => return Ok(Command::Version),
        Some(first) => Topic::of(first),
    };
    if topic.is_some() {
        args.next();
    }
    let rest = Rest {
        args,
        names_only: false,
    };
    match topic {
        // `gfiles .` opens the folder.
        None | Some(Topic::Open) => open(rest, topic),
        Some(Topic::Select) => select(rest),
        Some(Topic::State) => state(rest),
        Some(Topic::Convert) => convert(rest),
        Some(Topic::Search) => search(rest),
    }
}

/// `help`, and what it is asked about.
///
/// # Errors
///
/// When there is no such command.
fn help(about: Option<&OsStr>) -> Result<Command, Wrong> {
    match about {
        None => Ok(Command::Help(None)),
        Some(word) => match Topic::of(word) {
            Some(topic) => Ok(Command::Help(Some(topic))),
            None => Err(Wrong::Topic(said(word))),
        },
    }
}

/// Whether `option` asks for help.
fn asks_for_help(option: &str) -> bool {
    matches!(option, "--help" | "-h")
}

/// The arguments of `open`.
///
/// # Errors
///
/// When they make no command.
fn open(mut rest: Rest<impl Iterator<Item = OsString>>, topic: Option<Topic>) -> Result<Command, Wrong> {
    let mut paths = Vec::new();
    let mut new_window = false;
    while let Some(word) = rest.next() {
        match word {
            Word::Name(path) => paths.push(path.into()),
            Word::Option(option, None) if option == "--new-window" => new_window = true,
            Word::Option(option, None) if asks_for_help(&option) => return Ok(Command::Help(topic)),
            Word::Option(option, _) => return Err(Wrong::Option(option)),
        }
    }
    Ok(Command::Open { paths, new_window })
}

/// The arguments of `select`.
///
/// # Errors
///
/// When they make no command.
fn select(mut rest: Rest<impl Iterator<Item = OsString>>) -> Result<Command, Wrong> {
    let mut paths: Vec<PathBuf> = Vec::new();
    while let Some(word) = rest.next() {
        match word {
            Word::Name(path) => paths.push(path.into()),
            Word::Option(option, None) if asks_for_help(&option) => return Ok(Command::Help(Some(Topic::Select))),
            Word::Option(option, _) => return Err(Wrong::Option(option)),
        }
    }
    if paths.is_empty() {
        return Err(Wrong::Nothing("select"));
    }
    Ok(Command::Select { paths })
}

/// The arguments of `state`.
///
/// # Errors
///
/// When they make no command.
fn state(mut rest: Rest<impl Iterator<Item = OsString>>) -> Result<Command, Wrong> {
    let mut json = false;
    while let Some(word) = rest.next() {
        match word {
            Word::Option(option, None) if option == "--json" => json = true,
            Word::Option(option, None) if asks_for_help(&option) => return Ok(Command::Help(Some(Topic::State))),
            Word::Option(option, _) => return Err(Wrong::Option(option)),
            Word::Name(name) => return Err(Wrong::Option(said(&name))),
        }
    }
    Ok(Command::State { json })
}

/// The arguments of `convert`.
///
/// # Errors
///
/// When they make no command.
fn convert(mut rest: Rest<impl Iterator<Item = OsString>>) -> Result<Command, Wrong> {
    let mut paths: Vec<PathBuf> = Vec::new();
    let (mut to, mut options, mut json) = (None, Options::default(), false);
    while let Some(word) = rest.next() {
        let (option, behind) = match word {
            Word::Name(path) => {
                paths.push(path.into());
                continue;
            }
            Word::Option(option, behind) => (option, behind),
        };
        match option.as_str() {
            "--to" => to = Some(one_of("--to", &rest.value("--to", behind)?, target)?),
            "--quality" => {
                options.quality = one_of("--quality", &rest.value("--quality", behind)?, quality)?;
            }
            "--max" => {
                let pixels = |text: &str| text.parse().ok().filter(|&pixels| pixels > 0);
                options.most = Some(one_of("--max", &rest.value("--max", behind)?, pixels)?);
            }
            "--no-metadata" if behind.is_none() => options.facts = false,
            "--json" if behind.is_none() => json = true,
            help if behind.is_none() && asks_for_help(help) => return Ok(Command::Help(Some(Topic::Convert))),
            _ => return Err(Wrong::Option(option)),
        }
    }
    if paths.is_empty() {
        return Err(Wrong::Nothing("convert"));
    }
    Ok(Command::Convert {
        paths,
        to: to.ok_or(Wrong::NoTarget)?,
        options,
        json,
    })
}

/// The arguments of `search`.
///
/// # Errors
///
/// When they make no command.
fn search(mut rest: Rest<impl Iterator<Item = OsString>>) -> Result<Command, Wrong> {
    let mut words: Vec<String> = Vec::new();
    let mut search = Search {
        most: RESULTS,
        ..Search::default()
    };
    while let Some(word) = rest.next() {
        let (option, behind) = match word {
            Word::Name(name) => {
                words.push(said(&name));
                continue;
            }
            Word::Option(option, behind) => (option, behind),
        };
        match option.as_str() {
            "--in" => search.folders.push(rest.value("--in", behind)?.into()),
            "--limit" => {
                let most = |text: &str| text.parse().ok().filter(|&most| most > 0);
                search.most = one_of("--limit", &rest.value("--limit", behind)?, most)?;
            }
            "--hidden" if behind.is_none() => search.hidden = true,
            "--json" if behind.is_none() => search.json = true,
            help if behind.is_none() && asks_for_help(help) => return Ok(Command::Help(Some(Topic::Search))),
            _ => return Err(Wrong::Option(option)),
        }
    }
    search.words = words.join(" ");
    if search.words.trim().is_empty() {
        return Err(Wrong::Nothing("search for"));
    }
    Ok(Command::Search(search))
}

fn quality(name: &str) -> Option<Quality> {
    Some(match name {
        "small" => Quality::Small,
        "good" => Quality::Good,
        "best" => Quality::Best,
        _ => return None,
    })
}

/// What `read` makes of `value`, which `option` was set to.
///
/// # Errors
///
/// When it makes nothing of it.
fn one_of<T>(option: &'static str, value: &OsStr, read: impl FnOnce(&str) -> Option<T>) -> Result<T, Wrong> {
    let wrong = || Wrong::Value {
        option,
        value: said(value),
    };
    value.to_str().and_then(read).ok_or_else(wrong)
}
