//! How Windows runs an older program: the words it keeps for a program's path in the registry
//! (`Data/Items/WindowsCompatibilityOptions.cs`).

use crate::elevated::{as_administrator, code_of, failure, needs_administrator};
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_INVALID_PARAMETER, ERROR_REVISION_MISMATCH, WIN32_ERROR};
use windows::Win32::System::Registry::{KEY_QUERY_VALUE, KEY_SET_VALUE};
use windows_registry::{Key, LOCAL_MACHINE};

/// The key that has a value for each program, named by its path.
const LAYERS: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers";

/// What a start that only sets how a program runs for all users begins with.
pub(crate) const SET_COMPATIBILITY: &str = "--set-compatibility";

/// The Windows that a program is to find (`WindowsCompatModeKind`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// This one.
    #[default]
    None,
    /// Windows Vista.
    Vista,
    /// Windows Vista with Service Pack 1.
    VistaSp1,
    /// Windows Vista with Service Pack 2.
    VistaSp2,
    /// Windows 7.
    Seven,
    /// Windows 8.
    Eight,
    /// One that isn't offered here, such as Windows XP.
    Other,
}

impl Mode {
    /// Those that can be chosen, in the order they are listed.
    pub const ALL: [Self; 6] = [
        Self::None,
        Self::Vista,
        Self::VistaSp1,
        Self::VistaSp2,
        Self::Seven,
        Self::Eight,
    ];

    fn word(self) -> Option<&'static str> {
        match self {
            Self::None | Self::Other => None,
            Self::Vista => Some("VISTARTM"),
            Self::VistaSp1 => Some("VISTASP1"),
            Self::VistaSp2 => Some("VISTASP2"),
            Self::Seven => Some("WIN7RTM"),
            Self::Eight => Some("WIN8RTM"),
        }
    }
}

/// How many colors a program gets (`WindowsCompatReducedColorModeKind`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Colors {
    /// All.
    #[default]
    All,
    /// 256.
    Eight,
    /// 65536.
    Sixteen,
}

impl Colors {
    /// All of them, in the order they are listed.
    pub const ALL: [Self; 3] = [Self::All, Self::Eight, Self::Sixteen];

    fn word(self) -> Option<&'static str> {
        match self {
            Self::All => None,
            Self::Eight => Some("256COLOR"),
            Self::Sixteen => Some("16BITCOLOR"),
        }
    }
}

/// When the size of the main screen's dots is taken that a program draws for (`WindowsCompatDPIOptionKind`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DpiFrom {
    /// As Windows does it.
    #[default]
    None,
    /// When the user signs in.
    SignIn,
    /// When the program starts.
    Start,
}

impl DpiFrom {
    /// All of them, in the order they are listed.
    pub const ALL: [Self; 3] = [Self::None, Self::SignIn, Self::Start];

    fn word(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::SignIn => Some("PERPROCESSSYSTEMDPIFORCEOFF"),
            Self::Start => Some("PERPROCESSSYSTEMDPIFORCEON"),
        }
    }
}

/// Who makes a program larger on a screen with small dots (`WindowsCompatDpiOverrideKind`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DpiBy {
    /// Whoever the program says.
    #[default]
    None,
    /// Windows, with sharp text where it can, for what the program says it does itself.
    Advanced,
    /// The program.
    Application,
    /// Windows.
    System,
    /// Windows, with sharp text where it can.
    SystemEnhanced,
}

impl DpiBy {
    /// All of them, in the order they are listed.
    pub const ALL: [Self; 5] = [
        Self::None,
        Self::Advanced,
        Self::Application,
        Self::System,
        Self::SystemEnhanced,
    ];

    fn words(self) -> &'static [&'static str] {
        match self {
            Self::None => &[],
            Self::Advanced => &["GDIDPISCALING"],
            Self::Application => &["HIGHDPIAWARE"],
            Self::System => &["DPIUNAWARE"],
            Self::SystemEnhanced => &["GDIDPISCALING", "DPIUNAWARE"],
        }
    }
}

/// What is on or off for a program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    /// It runs on a screen of 640 × 480.
    SmallScreen,
    /// Windows doesn't run it in a window where it wants the whole screen.
    WholeScreen,
    /// It is started as administrator.
    Admin,
    /// Windows starts it again after a restart.
    Restart,
}

impl Flag {
    /// All of them, in the order they are listed.
    pub const ALL: [Self; 4] = [Self::SmallScreen, Self::WholeScreen, Self::Admin, Self::Restart];

    fn word(self) -> &'static str {
        match self {
            Self::SmallScreen => "640X480",
            Self::WholeScreen => "DISABLEDXMAXIMIZEDWINDOWEDMODE",
            Self::Admin => "RUNASADMIN",
            Self::Restart => "REGISTERAPPRESTART",
        }
    }
}

/// How Windows runs a program.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layers {
    /// The Windows it finds.
    pub mode: Mode,
    /// The colors it gets.
    pub colors: Colors,
    /// When the size of the dots is taken.
    pub dpi_from: DpiFrom,
    /// Who makes it larger.
    pub dpi_by: DpiBy,
    flags: [bool; Flag::ALL.len()],
    /// What was there, word for word. What isn't known here stays, where it stands.
    words: Vec<String>,
}

impl Layers {
    /// Whether `flag` is on.
    #[must_use]
    pub fn has(&self, flag: Flag) -> bool {
        self.flags[flag as usize]
    }

    /// Turns `flag` `on` or off.
    pub fn set(&mut self, flag: Flag, on: bool) {
        self.flags[flag as usize] = on;
    }

    /// The word of a Windows that isn't offered here, such as `WINXPSP3`.
    #[must_use]
    pub fn other_mode(&self) -> Option<&str> {
        self.words.iter().map(String::as_str).find(|word| is_other_mode(word))
    }

    /// These for a program that has none yet: what isn't known here doesn't come along.
    #[must_use]
    pub fn known_only(&self) -> Self {
        let mut known_only = Self {
            words: Vec::new(),
            ..self.clone()
        };
        if known_only.mode == Mode::Other {
            known_only.mode = Mode::None;
        }
        known_only
    }

    /// The words that say what is chosen, in the order of Files.
    fn wanted(&self) -> Vec<&'static str> {
        let one = [self.mode.word(), self.colors.word(), self.dpi_from.word()];
        let flags = Flag::ALL.into_iter().filter(|flag| self.has(*flag)).map(Flag::word);
        one.into_iter()
            .flatten()
            .chain(self.dpi_by.words().iter().copied())
            .chain(flags)
            .collect()
    }
}

/// Every word that is understood here.
fn known() -> impl Iterator<Item = &'static str> {
    let one = Mode::ALL
        .into_iter()
        .map(Mode::word)
        .chain(Colors::ALL.into_iter().map(Colors::word))
        .chain(DpiFrom::ALL.into_iter().map(DpiFrom::word));
    one.flatten()
        .chain(DpiBy::ALL.into_iter().flat_map(|by| by.words().iter().copied()))
        .chain(Flag::ALL.into_iter().map(Flag::word))
}

/// Whether `word` is one of the signs in front that say who wrote the rest, such as `~`.
fn is_sign(word: &str) -> bool {
    !word.contains(char::is_alphanumeric)
}

/// Whether `word` names a Windows that isn't offered here.
fn is_other_mode(word: &str) -> bool {
    let upper = word.to_ascii_uppercase();
    (upper.starts_with("WIN") || upper.starts_with("VISTA")) && known().all(|known| known != upper)
}

/// What the words `text` say, `~ WORD WORD`.
#[must_use]
pub fn parse(text: &str) -> Layers {
    let words: Vec<String> = text.split_whitespace().map(str::to_owned).collect();
    let has = |wanted: &str| words.iter().any(|word| word.eq_ignore_ascii_case(wanted));
    let one = |word: Option<&str>| word.is_some_and(has);
    // The longer one of those with a word in common comes last.
    let by = |by: &DpiBy| !by.words().is_empty() && by.words().iter().all(|word| has(word));
    let mode = Mode::ALL.into_iter().rfind(|mode| one(mode.word()));
    let other = words.iter().any(|word| is_other_mode(word));
    Layers {
        mode: mode.unwrap_or(if other { Mode::Other } else { Mode::None }),
        colors: Colors::ALL
            .into_iter()
            .rfind(|colors| one(colors.word()))
            .unwrap_or_default(),
        dpi_from: DpiFrom::ALL
            .into_iter()
            .rfind(|from| one(from.word()))
            .unwrap_or_default(),
        dpi_by: DpiBy::ALL.into_iter().rfind(by).unwrap_or_default(),
        flags: Flag::ALL.map(|flag| has(flag.word())),
        words,
    }
}

impl fmt::Display for Layers {
    /// The words for the registry. Nothing where nothing is chosen.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut wanted = self.wanted();
        let mut out: Vec<&str> = Vec::new();
        for word in &self.words {
            if let Some(at) = wanted.iter().position(|wanted| word.eq_ignore_ascii_case(wanted)) {
                wanted.remove(at);
                out.push(word);
            } else if is_other_mode(word) {
                if self.mode == Mode::Other {
                    out.push(word);
                }
            } else if known().all(|known| !word.eq_ignore_ascii_case(known)) {
                out.push(word);
            }
        }
        out.extend(wanted);
        if out.iter().all(|word| is_sign(word)) {
            return Ok(());
        }
        if !out.first().is_some_and(|word| is_sign(word)) {
            out.insert(0, "~");
        }
        f.write_str(&out.join(" "))
    }
}

/// The name of the value for `program`, which is its path.
///
/// # Errors
///
/// When the path is no valid Unicode, which the registry's names have to be here.
fn value_name(program: &Path) -> io::Result<&str> {
    program.to_str().ok_or_else(|| io::ErrorKind::InvalidFilename.into())
}

/// How `program` is run, as it stands under `root`: that of the user, or of all users.
///
/// # Errors
///
/// When the registry can't be read. That nothing is there is no error.
pub fn layers(root: &Key, program: &Path) -> io::Result<Layers> {
    let (name, missing) = (value_name(program)?, ERROR_FILE_NOT_FOUND.to_hresult());
    let read = root
        .options()
        .access(KEY_QUERY_VALUE.0)
        .open(LAYERS)
        .and_then(|key| key.get_string(name));
    match read {
        Ok(text) => Ok(parse(&text)),
        Err(error) if error.code() == missing => Ok(Layers::default()),
        Err(error) => Err(error.into()),
    }
}

/// What the page of `program` shows, `root` being the key of the user.
///
/// # Errors
///
/// When the registry can't be read.
pub fn compatibility(root: &Key, program: &Path) -> io::Result<Compatibility> {
    Ok(Compatibility {
        layers: layers(root, program)?,
        for_everyone: layers(LOCAL_MACHINE, program).ok(),
        troubleshooter: troubleshooter().is_some(),
    })
}

/// Has `program` run as `layers` say, for the user whose key `root` is.
///
/// # Errors
///
/// When the registry can't be written.
pub fn set_layers(root: &Key, program: &Path, layers: &Layers) -> io::Result<()> {
    let missing = ERROR_FILE_NOT_FOUND.to_hresult();
    let (name, text) = (value_name(program)?, layers.to_string());
    if text.is_empty() {
        return match root
            .options()
            .access(KEY_SET_VALUE.0)
            .open(LAYERS)
            .and_then(|key| key.remove_value(name))
        {
            Err(error) if error.code() != missing => Err(error.into()),
            _ => Ok(()),
        };
    }
    let key = root.options().access(KEY_SET_VALUE.0).create().open(LAYERS)?;
    Ok(key.set_string(name, text)?)
}

/// Whether `path` is a program by its name, which Windows can run another way.
#[must_use]
pub fn is_program(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
}

/// Has the program that was `from` and is `to` now run as it did. Windows keeps that by the path. What it keeps under the
/// old one stays there, for the name to be given back.
///
/// # Errors
///
/// When the registry can't be read or written.
pub fn copy_layers(root: &Key, from: &Path, to: &Path) -> io::Result<()> {
    let kept = layers(root, from)?;
    if kept == Layers::default() {
        return Ok(());
    }
    set_layers(root, to, &kept)
}

/// The code of [`is_outdated`]'s errors: `ERROR_REVISION_MISMATCH`, which the registry never gives.
const OUTDATED: WIN32_ERROR = ERROR_REVISION_MISMATCH;

/// Whether [`set_layers_for_everyone`] failed because something else is set by now than what was read before.
#[must_use]
pub fn is_outdated(error: &io::Error) -> bool {
    error.raw_os_error() == Some(OUTDATED.0.cast_signed())
}

/// Has `program` run as `layers` say, for all users, where it ran as `before` says. That takes an administrator, whom
/// Windows asks for over the window `owner_window`, and this waits for the answer. To be called on a thread that may
/// wait.
///
/// # Errors
///
/// When something else than `before` is set by now ([`is_outdated`]), and nothing is written then; or when the registry
/// can't be written, with `ERROR_CANCELLED` when the user says no.
pub fn set_layers_for_everyone(
    owner_window: isize,
    program: &Path,
    before: &Layers,
    layers: &Layers,
) -> io::Result<()> {
    match set_where_same(LOCAL_MACHINE, program, before, layers) {
        Err(error) if needs_administrator(&error) => {
            let args = worker_args(program, before, layers);
            as_administrator(owner_window, &args.each_ref().map(OsString::as_os_str))
        }
        done => done,
    }
}

/// What the start as an administrator is told.
pub(crate) fn worker_args(program: &Path, before: &Layers, layers: &Layers) -> [OsString; 4] {
    [
        SET_COMPATIBILITY.into(),
        before.words.join(" ").into(),
        layers.to_string().into(),
        program.into(),
    ]
}

/// [`set_layers`], where `before` is what is set under `root`.
///
/// # Errors
///
/// As [`set_layers_for_everyone`].
fn set_where_same(root: &Key, program: &Path, before: &Layers, layers: &Layers) -> io::Result<()> {
    if self::layers(root, program)? != *before {
        return Err(failure(OUTDATED));
    }
    set_layers(root, program, layers)
}

/// Sets how a program runs for all users, if that is what this app was started for with `args`, which are without its
/// own name. Gives the code to end with then: 0, or that of Windows' error. None for any other start.
pub fn compatibility_worker(args: impl IntoIterator<Item = OsString>) -> Option<i32> {
    worker_under(LOCAL_MACHINE, args)
}

/// [`compatibility_worker`], with what is kept for all users under `root`.
pub(crate) fn worker_under(root: &Key, args: impl IntoIterator<Item = OsString>) -> Option<i32> {
    let mut args = args.into_iter();
    if args.next()? != SET_COMPATIBILITY {
        return None;
    }
    // One more than there may be is enough to know.
    let args: Vec<OsString> = args.take(4).collect();
    Some(code_of(match args.as_slice() {
        [before, text, program] => set_as_told(root, before, text, Path::new(program)),
        _ => Err(failure(ERROR_INVALID_PARAMETER)),
    }))
}

/// Has `program` run as the words `text` say, if they are ones this app writes and the words `before` are set.
///
/// # Errors
///
/// `ERROR_INVALID_PARAMETER` when something isn't what it is to be; or as [`set_where_same`].
fn set_as_told(root: &Key, before: &OsStr, text: &OsStr, program: &Path) -> io::Result<()> {
    let wrong = || failure(ERROR_INVALID_PARAMETER);
    let text = text.to_str().ok_or_else(wrong)?;
    let (before, wanted) = (parse(before.to_str().ok_or_else(wrong)?), parse(text));
    if !program.is_absolute() || !is_program(program) || wanted.to_string() != text {
        return Err(wrong());
    }
    // A word this app doesn't know can only stay, and never come in. That `before` is what is there is seen to below.
    let may = |word: &String| {
        let is = |other: &str| word.eq_ignore_ascii_case(other);
        word == "~" || known().any(is) || before.words.iter().any(|other| is(other))
    };
    if !wanted.words.iter().all(may) {
        return Err(wrong());
    }
    set_where_same(root, program, &before, &wanted)
}

/// What the page of a program shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Compatibility {
    /// What the user has set.
    pub layers: Layers,
    /// What is set for all users, which counts as well. None where that can't be read.
    pub for_everyone: Option<Layers>,
    /// Whether there is a [`troubleshooter`].
    pub troubleshooter: bool,
}

/// Windows' program that looks for settings with which another runs, if there is one.
#[must_use]
pub fn troubleshooter() -> Option<PathBuf> {
    let system = PathBuf::from(std::env::var_os("SystemRoot")?).join("System32");
    Some(system.join("pcwrun.exe")).filter(|path| path.is_file())
}
