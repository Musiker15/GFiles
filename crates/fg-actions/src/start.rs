//! Starting programs with a file, and having Windows do what it can do with one ("run as another user").

use glint_win::volumes::{self, DriveType, drive_type, volume_names};
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::process::CommandExt as _;
use std::path::{Component, Path, PathBuf, Prefix};
use std::process::Command;
use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::UI::Shell::{
    SEE_MASK_CLASSNAME, SEE_MASK_FLAG_NO_UI, SEE_MASK_INVOKEIDLIST, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
    ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR};

/// Why something didn't start.
#[derive(Debug)]
pub enum Failure {
    /// The person said no to Windows' question. Nothing more needs to be said.
    Declined,
    /// What Windows answered.
    Windows(io::Error),
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        if error.raw_os_error() == Some(ERROR_CANCELLED.0.cast_signed()) {
            Self::Declined
        } else {
            Self::Windows(error)
        }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Declined => f.write_str("declined"),
            Self::Windows(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Failure {}

/// Does with the item at `path` what its menu in Windows has as `verb`, over the window `owner`: "runasuser" for a
/// program, "pintostartscreen".
///
/// # Errors
///
/// When Windows has no such verb for it, or it fails.
pub fn verb(owner: isize, verb: &str, path: &Path) -> Result<(), Failure> {
    // The verbs of menu handlers are found with the item's id list.
    execute(owner, Some(verb), path.as_os_str(), None, As::Item)
}

/// Opens Windows' own steps for installing the certificate at `path`, over the window `owner`. Its menu has them only
/// where no other program opens certificates.
///
/// # Errors
///
/// When Windows can't.
pub fn certificate(owner: isize, path: &Path) -> Result<(), Failure> {
    execute(owner, Some("add"), path.as_os_str(), None, As::Class(class_of(path)))
}

/// What Windows itself calls files like the certificate at `path`.
fn class_of(path: &Path) -> &'static str {
    let with_key = |extension: &OsStr| extension.eq_ignore_ascii_case("pfx") || extension.eq_ignore_ascii_case("p12");
    if path.extension().is_some_and(with_key) {
        "PFXFile"
    } else {
        "CERFile"
    }
}

/// What Windows' installer can do with a package.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setup {
    Install,
    /// Puts back what is missing or damaged.
    Repair,
    Uninstall,
}

impl Setup {
    /// What Windows itself calls it, in the menu of packages.
    const fn verb(self) -> &'static str {
        match self {
            Self::Install => "Open",
            Self::Repair => "Repair",
            Self::Uninstall => "Uninstall",
        }
    }
}

/// What Windows itself calls installer packages.
const PACKAGE: &str = "Msi.Package";

/// Has Windows' installer do `what` with the package at `path`, over the window `owner`. It asks in windows of its own, also
/// for an administrator, and Windows warns of a package from the internet as it does in File Explorer. Another program that
/// opens packages has no say in it.
///
/// # Errors
///
/// When Windows can't start it, `Declined` when the person said no to the warning.
pub fn set_up(owner: isize, what: Setup, path: &Path) -> Result<(), Failure> {
    execute(owner, Some(what.verb()), path.as_os_str(), None, As::Class(PACKAGE))
}

/// Shows Windows' window that asks for the password of the drive at `root` (`E:\`), which `BitLocker` keeps locked, and waits
/// until it is closed. Whether the drive is open then. The password goes to nobody but Windows.
///
/// # Errors
///
/// When the window can't be shown, or the drive isn't one of this PC with a letter.
pub fn unlock_drive(root: &Path) -> io::Result<bool> {
    let is_locked = || volume_names(root).is_err_and(|error| volumes::is_locked(&error));
    if !has_letter(root) || drive_type(root) == DriveType::Remote {
        // Windows' window is about the drives of this PC, and names them by their letters.
        return Err(io::ErrorKind::Unsupported.into());
    }
    // Unlocked in the meantime: the window has nothing to ask then.
    if is_locked() {
        unlock_command(root).status()?;
    }
    Ok(!is_locked())
}

/// Whether `root` is the top of a drive with a letter: `E:\`.
fn has_letter(root: &Path) -> bool {
    let mut parts = root.components();
    let first = parts.next();
    let is_drive = matches!(first, Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)));
    is_drive && parts.next() == Some(Component::RootDir) && parts.next().is_none()
}

/// The program of Windows with that window, for the drive at `root`.
fn unlock_command(root: &Path) -> Command {
    let mut asks = Command::new(system("bdeunlock.exe"));
    asks.arg(root).creation_flags(glint_win::process::WITH_ERROR_BOXES);
    asks
}

/// Which verbs of a file Windows looks through.
#[derive(Clone, Copy)]
enum As {
    /// Those of the program for it.
    File,
    /// Those of the whole menu, which handlers add to.
    Item,
    /// Those of files that Windows calls this, whichever program opens this one.
    Class(&'static str),
}

/// Installs the driver that the `.inf` file at `path` describes, once an administrator agrees.
///
/// # Errors
///
/// When Windows can't, or nobody agrees.
pub fn driver(owner: isize, path: &Path) -> Result<(), Failure> {
    let given = OsString::from_wide_line(&[path.as_os_str()]);
    execute(
        owner,
        Some("runas"),
        &system("InfDefaultInstall.exe"),
        Some(&given),
        As::File,
    )
}

/// Opens a terminal in `folder` as an administrator, once someone agrees: Windows Terminal, or PowerShell where that
/// isn't installed.
///
/// # Errors
///
/// When neither starts, or nobody agrees.
pub fn terminal_as_admin(owner: isize, folder: &Path) -> Result<(), Failure> {
    let given = OsString::from_wide_line(&["-d".as_ref(), &for_terminal(folder)]);
    // By its whole path: a name alone would be looked for in whatever folder is current first.
    let terminal = std::env::var_os("LOCALAPPDATA").map(|dir| PathBuf::from(dir).join(r"Microsoft\WindowsApps\wt.exe"));
    let started = match terminal {
        Some(terminal) => execute(owner, Some("runas"), terminal.as_os_str(), Some(&given), As::File),
        None => Err(io::Error::from(io::ErrorKind::NotFound).into()),
    };
    match started {
        Err(Failure::Windows(error)) if error.kind() == io::ErrorKind::NotFound => {
            // What is started so has neither our environment nor our folder, so the folder goes along in the command.
            let given = OsString::from_wide_line(&[
                "-NoExit".as_ref(),
                "-EncodedCommand".as_ref(),
                encoded_change_to(folder).as_ref(),
            ]);
            execute(
                owner,
                Some("runas"),
                power_shell_exe().as_os_str(),
                Some(&given),
                As::File,
            )
        }
        done => done,
    }
}

/// Runs the script at `script` in PowerShell, in a window of its own that starts in `folder`. Like Windows' own menu it
/// lets this one script run where scripts aren't signed, unless only signed ones may.
///
/// # Errors
///
/// When PowerShell doesn't start.
pub fn power_shell(script: &Path, folder: &Path) -> Result<(), Failure> {
    power_shell_command(script, folder).spawn()?;
    Ok(())
}

/// Opens each of `files` in Windows' own editor.
///
/// # Errors
///
/// When it doesn't start.
pub fn notepad(files: &[PathBuf]) -> Result<(), Failure> {
    for file in files {
        Command::new(system("notepad.exe")).arg(file).spawn()?;
    }
    Ok(())
}

fn power_shell_command(script: &Path, folder: &Path) -> Command {
    const CREATE_NEW_CONSOLE: u32 = 0x10;
    /// The path comes from the environment: it is a value there, never code. Brackets in it would stand for letters.
    const RUN: &str = "if ((Get-ExecutionPolicy) -ne 'AllSigned') { Set-ExecutionPolicy -Scope Process Bypass -Force }; \
                       & ([Management.Automation.WildcardPattern]::Escape($env:GFILES_SCRIPT))";
    let mut command = Command::new(power_shell_exe());
    command
        .args(["-Command", RUN])
        .env("GFILES_SCRIPT", script)
        // Set by PowerShell 7 when it started this app: its modules don't load in Windows' own.
        .env_remove("PSModulePath")
        .current_dir(folder)
        .creation_flags(CREATE_NEW_CONSOLE | glint_win::process::WITH_ERROR_BOXES);
    command
}

/// `folder` as Windows Terminal takes it: a semicolon begins another command there, in quotes too.
fn for_terminal(folder: &Path) -> OsString {
    use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
    let mut units = Vec::new();
    for unit in folder.as_os_str().encode_wide() {
        if unit == u16::from(b';') {
            units.push(u16::from(b'\\'));
        }
        units.push(unit);
    }
    OsString::from_wide(&units)
}

/// The command that goes to `folder`, as `-EncodedCommand` takes it.
fn encoded_change_to(folder: &Path) -> String {
    use std::os::windows::ffi::OsStrExt as _;
    let quote = u16::from(b'\'');
    let mut units: Vec<u16> = "Set-Location -LiteralPath '".encode_utf16().collect();
    for unit in folder.as_os_str().encode_wide() {
        // PowerShell ends a text at each of these, and takes two as one within it.
        if [quote, 0x2018, 0x2019, 0x201A, 0x201B].contains(&unit) {
            units.push(unit);
        }
        units.push(unit);
    }
    units.push(quote);
    base64(&units.iter().flat_map(|unit| unit.to_le_bytes()).collect::<Vec<u8>>())
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let byte = |at: usize| u32::from(three.get(at).copied().unwrap_or(0));
        let all = (byte(0) << 16) | (byte(1) << 8) | byte(2);
        for at in 0..4 {
            let letter = LETTERS.get(((all >> (18 - 6 * at)) & 63) as usize).copied();
            text.push(if at <= three.len() {
                char::from(letter.unwrap_or(b'='))
            } else {
                '='
            });
        }
    }
    text
}

fn system(program: &str) -> OsString {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    PathBuf::from(windows).join("System32").join(program).into()
}

fn power_shell_exe() -> PathBuf {
    PathBuf::from(system(r"WindowsPowerShell\v1.0\powershell.exe"))
}

/// A line made of arguments that is taken apart into the same again.
trait FromLine {
    fn from_wide_line(args: &[&OsStr]) -> OsString;
}

impl FromLine for OsString {
    fn from_wide_line(args: &[&OsStr]) -> OsString {
        let mut line = fg_properties::command_line(args);
        // The zero at its end, which an `HSTRING` has anyway.
        line.pop();
        glint_win::text::from_wide(&line)
    }
}

/// # Errors
///
/// When Windows doesn't do it, `Declined` when the person said no.
fn execute(owner: isize, verb: Option<&str>, file: &OsStr, given: Option<&OsStr>, by: As) -> Result<(), Failure> {
    let [verb, given] = [verb.map(HSTRING::from), given.map(HSTRING::from)];
    let file = HSTRING::from(file);
    let (mask, class) = match by {
        As::File => (0, None),
        As::Item => (SEE_MASK_INVOKEIDLIST, None),
        As::Class(class) => (SEE_MASK_CLASSNAME, Some(HSTRING::from(class))),
    };
    let pointer = |text: &Option<HSTRING>| text.as_ref().map_or(PCWSTR::null(), |text| PCWSTR(text.as_ptr()));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: u32::try_from(size_of::<SHELLEXECUTEINFOW>()).unwrap_or_default(),
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI | mask,
        hwnd: HWND(std::ptr::with_exposed_provenance_mut(owner.cast_unsigned())),
        lpVerb: pointer(&verb),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: pointer(&given),
        nShow: SW_SHOWNORMAL.0,
        lpClass: pointer(&class),
        ..Default::default()
    };
    // The verbs of menu handlers want the apartment a window's thread has.
    let _apartment = glint_win::com::Sta::enter().map_err(io::Error::other)?;
    // SAFETY: `info` has its size set and points to NUL-terminated `HSTRING`s that outlive the call.
    unsafe { ShellExecuteExW(&raw mut info) }.map_err(|error| fg_properties::os_error(error).into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcut::tests::Dir;
    use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};

    /// Names that a careless command line would trip over.
    fn awkward() -> Vec<OsString> {
        let mut lone: Vec<u16> = "lone ".encode_utf16().collect();
        lone.push(0xD800);
        let names = [
            "it's & me",
            "100 % %TEMP%",
            "a;b",
            "Größe ‘so’",
            "$(calc)",
            "`tick",
            "end ",
            "a[1]",
        ];
        names
            .iter()
            .map(OsString::from)
            .chain([OsString::from_wide(&lone)])
            .collect()
    }

    #[test]
    fn a_certificate_is_added_by_windows_itself() {
        for name in ["a.cer", "a.CRT", "a.der", "a.pfx", "a.P12"] {
            let key = format!(r"{}\shell\add\command", class_of(name.as_ref()));
            let command = windows_registry::CLASSES_ROOT
                .open(key)
                .unwrap()
                .get_string("")
                .unwrap();
            let wanted = if name.to_lowercase().contains(".p") {
                "AddPFX"
            } else {
                "AddCER"
            };
            assert!(command.contains(wanted), "{name}: {command}");
        }
    }

    /// The verbs are Windows' own, and each does what its name says.
    #[test]
    fn a_package_goes_to_windows_installer() {
        for (what, switch) in [(Setup::Install, "/i"), (Setup::Repair, "/f"), (Setup::Uninstall, "/x")] {
            let key = format!(r"{PACKAGE}\shell\{}\command", what.verb());
            let command = windows_registry::CLASSES_ROOT
                .open(key)
                .unwrap()
                .get_string("")
                .unwrap()
                .to_lowercase();
            let wanted = command.contains("msiexec") && command.contains(switch) && command.contains("\"%1\"");
            assert!(wanted, "{what:?}: {command}");
        }
    }

    #[test]
    fn a_script_runs_whatever_it_is_called() {
        let dir = Dir::new("scripts");
        // What brackets would stand for.
        std::fs::write(dir.join("a1.ps1"), "'wrong' | Out-File -LiteralPath $env:FG_TEST_OUT").unwrap();
        for name in awkward() {
            let mut file = name.clone();
            file.push(".ps1");
            let (script, out) = (dir.join(&file), dir.join("out.txt"));
            std::fs::write(
                &script,
                "(Get-Location).Path | Out-File -Encoding utf8 -LiteralPath $env:FG_TEST_OUT",
            )
            .unwrap();
            let mut command = power_shell_command(&script, &dir);
            // Without a window of its own, and without the person's profile.
            command.creation_flags(0x0800_0000).env("FG_TEST_OUT", &out);
            let status = command.status().unwrap();
            assert!(status.success(), "{name:?}");
            let said = std::fs::read_to_string(&out).unwrap_or_else(|_| panic!("{name:?} didn't run"));
            assert!(
                said.trim().ends_with(dir.file_name().unwrap().to_str().unwrap()),
                "{said}"
            );
            std::fs::remove_file(&out).unwrap();
        }
    }

    #[test]
    fn the_command_for_an_administrator_goes_to_that_folder() {
        let dir = Dir::new("folders");
        // PowerShell can't be told a name that isn't valid Unicode, and Windows drops a space at the end.
        for name in awkward().into_iter().filter_map(|name| name.into_string().ok()) {
            if name.ends_with(' ') {
                continue;
            }
            let folder = dir.join(&name);
            std::fs::create_dir(&folder).unwrap();
            let output = Command::new(power_shell_exe())
                .args(["-NoProfile", "-OutputFormat", "Text", "-EncodedCommand"])
                .arg(encoded_change_to(&folder))
                .env_remove("PSModulePath")
                .creation_flags(0x0800_0000)
                .output()
                .unwrap();
            // It writes its progress there, too.
            let said = String::from_utf8_lossy(&output.stderr);
            assert!(
                output.status.success() && !said.contains("S=\"Error\""),
                "{name:?}: {said}"
            );
        }
    }

    #[test]
    fn a_semicolon_doesnt_begin_another_command_in_the_terminal() {
        assert_eq!(for_terminal(Path::new(r"C:\a;b")), r"C:\a\;b");
        let line = OsString::from_wide_line(&["-d".as_ref(), &for_terminal(Path::new(r"C:\"))]);
        assert_eq!(line, "\"-d\" \"C:\\\\\"", "the last backslash doesn't eat the quote");
        assert!(!line.encode_wide().any(|unit| unit == 0));
    }

    #[test]
    fn bytes_become_base64() {
        for (bytes, text) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
        ] {
            assert_eq!(base64(bytes.as_bytes()), text);
        }
    }

    /// The window itself is never opened here.
    #[test]
    fn only_a_locked_drive_of_this_pc_is_asked_for() {
        let asks = unlock_command(Path::new(r"E:\"));
        assert!(Path::new(asks.get_program()).ends_with(r"System32\bdeunlock.exe"));
        assert_eq!(asks.get_args().collect::<Vec<_>>(), [r"E:\"]);
        for root in [r"\\nas\share\", r"\\?\Volume{0}\", r"C:\Windows", "C:"] {
            let error = unlock_drive(Path::new(root)).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::Unsupported, "{root}");
        }
        // The drive that Windows runs from is open, so there is nothing to ask.
        let windows = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        assert!(unlock_drive(windows.ancestors().last().unwrap()).unwrap());
    }

    #[test]
    fn a_verb_windows_doesnt_have_is_said() {
        let dir = Dir::new("verb");
        let file = dir.file("a.fg-none");
        assert!(matches!(verb(0, "no-such-verb", &file), Err(Failure::Windows(_))));
    }
}
