//! Starting a program that a person typed into the address bar, as in `cmd` or `code .`.

use super::super::Error;
use super::command::{RUNNABLE, find_program};
use super::open::CREATE_NEW_CONSOLE;
use glint_win::shell::open::{ProgramError, program};
use std::ffi::OsStr;
use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::Win32::Foundation::ERROR_ELEVATION_REQUIRED;
use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

/// Starts the program that `line` begins with, in `folder` and with the rest of the line. Whether there is one of that
/// name.
///
/// # Errors
///
/// When it is there and doesn't start.
pub(crate) fn start_typed(line: &str, folder: &Path) -> Result<bool, Error> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let path: Vec<PathBuf> = std::env::split_paths(&path).collect();
    let Some((file, arguments)) = meant(line, &path, app_path) else {
        return Ok(false);
    };
    // In place of a network folder Command Prompt starts in Windows' own.
    if by_prompt(&file) && folder.as_os_str().as_encoded_bytes().starts_with(br"\\") {
        return Err(Error::TypedInNetworkFolder);
    }
    let started = command_for(&file, arguments, folder)
        .creation_flags(CREATE_NEW_CONSOLE)
        .spawn();
    let failed = |error| Error::Program {
        name: file.display().to_string(),
        error,
    };
    match started {
        Ok(_) => Ok(true),
        // It wants to be an administrator. Windows asks for that, as it does wherever the program is started.
        Err(error) if error.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED.0.cast_signed()) => {
            match program(&file, OsStr::new(arguments), Some(folder)) {
                // Whoever says no knows why nothing started.
                Ok(()) | Err(ProgramError::AccessDenied) => Ok(true),
                Err(error) => Err(failed(io::Error::other(error))),
            }
        }
        Err(error) => Err(failed(error)),
    }
}

/// The program that `line` begins with, and the rest of the line. It is looked for by its name alone: in `path`, the
/// folders on the PATH, and then where `app_path` says that Windows knows one. The folder shown is never looked in, as
/// anyone could have put a `cmd.exe` there.
fn meant<'a>(
    line: &'a str,
    path: &[PathBuf],
    app_path: impl Fn(&str) -> Option<PathBuf>,
) -> Option<(PathBuf, &'a str)> {
    let line = line.trim();
    let (name, arguments) = match line.strip_prefix('"') {
        Some(quoted) => quoted.split_once('"')?,
        None => line.split_once(char::is_whitespace).unwrap_or((line, "")),
    };
    if name.is_empty() || name.contains(['\\', '/', ':', '%']) || name.chars().all(|c| c == '.') {
        return None;
    }
    let runs = |file: &PathBuf| {
        file.extension()
            .is_some_and(|own| RUNNABLE.iter().any(|extension| own.eq_ignore_ascii_case(extension)))
    };
    let file = find_program(name, path)
        .filter(runs)
        .or_else(|| app_path(name).filter(runs))?;
    Some((file, arguments.trim()))
}

/// Where Windows' list of apps ("App Paths") has the program `name`, as it has `chrome` and `excel`.
fn app_path(name: &str) -> Option<PathBuf> {
    let file = if Path::new(name)
        .extension()
        .is_some_and(|own| own.eq_ignore_ascii_case("exe"))
    {
        name.to_owned()
    } else {
        format!("{name}.exe")
    };
    let key = format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{file}");
    [CURRENT_USER, LOCAL_MACHINE]
        .iter()
        .filter_map(|root| root.open(&key).ok()?.get_string("").ok())
        .filter_map(|found| listed(&found))
        .find(|file| file.is_file())
}

/// The file that an entry of that list names, which can be in quotes and have variables in it. One that isn't whole would
/// be looked for wherever this app was started.
fn listed(entry: &str) -> Option<PathBuf> {
    let entry = entry.trim().trim_matches('"');
    if !Path::new(entry).is_absolute() && !entry.starts_with('%') {
        return None;
    }
    let file = PathBuf::from(crate::fsx::normalize(entry).ok()?);
    // A variable that isn't set stays as it is.
    let unset = entry.starts_with('%') && file.ends_with(entry);
    (!unset).then_some(file)
}

/// Whether Command Prompt runs `file`, or it is that itself.
fn by_prompt(file: &Path) -> bool {
    is_script(file)
        || file
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("cmd.exe"))
}

fn is_script(file: &Path) -> bool {
    let is = |extension: &str| file.extension().is_some_and(|own| own.eq_ignore_ascii_case(extension));
    is("bat") || is("cmd")
}

fn command_for(file: &Path, arguments: &str, folder: &Path) -> Command {
    let mut start = Command::new(file);
    start.current_dir(folder);
    if is_script(file) {
        // Command Prompt looks for what a script calls in the folder shown before the PATH. Many scripts call `node`, and
        // anyone could have put a `node.exe` there.
        start.env("NoDefaultCurrentDirectoryInExePath", "1");
    }
    if !arguments.is_empty() {
        // As it was typed: a person writes a line for the program, not words.
        start.raw_arg(arguments);
    }
    start
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// Keeps a console program's window off the screen.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    /// A folder of this test's own with two in it, `tools` and `shown`, removed when dropped.
    struct Dirs(PathBuf);

    impl Dirs {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("glint-typed-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join("tools")).unwrap();
            fs::create_dir_all(dir.join("shown")).unwrap();
            Self(dir)
        }

        fn put(&self, file: &str, text: &str) -> PathBuf {
            let file = self.0.join(file);
            fs::write(&file, text).unwrap();
            file
        }

        /// What `line` means with `tools` on the PATH, along with entries that name no folder of their own.
        fn meant<'a>(&self, line: &'a str) -> Option<(PathBuf, &'a str)> {
            let path = [PathBuf::from("."), PathBuf::new(), self.0.join("tools")];
            meant(line, &path, |_| None)
        }
    }

    impl Drop for Dirs {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_program_is_found_by_its_name_with_what_comes_after() {
        let dirs = Dirs::new("names");
        let edit = dirs.put(r"tools\edit.cmd", "");
        dirs.put(r"tools\edit", "for other shells");
        dirs.put(r"tools\notes.txt", "");
        dirs.put(r"tools\plain", "");
        let two = dirs.put(r"tools\two words.exe", "");
        assert_eq!(dirs.meant("edit"), Some((edit.clone(), "")));
        assert_eq!(dirs.meant("  edit .  "), Some((edit.clone(), ".")));
        assert_eq!(dirs.meant(r#"edit.cmd "a b" -x"#), Some((edit, r#""a b" -x"#)));
        assert_eq!(dirs.meant(r#""two words" 1"#), Some((two, "1")));
        // What doesn't run isn't started, and neither is what a path leads to.
        let whole = dirs.0.join(r"tools\edit.cmd").display().to_string();
        assert_eq!(dirs.meant(&format!("\"{whole}\"")), None);
        for line in [
            "notes.txt",
            "plain",
            "none",
            "",
            "\"",
            "\"edit",
            ".",
            "..",
            r".\edit",
            r"tools\edit",
            // From the folder on the PATH there is one there.
            r"..\tools\edit",
            "../tools/edit",
            "%edit%",
        ] {
            assert_eq!(dirs.meant(line), None, "{line}");
        }
    }

    #[test]
    fn a_program_in_the_folder_shown_is_never_meant() {
        let dirs = Dirs::new("planted");
        let planted = dirs.put(r"shown\cmd.exe", "");
        let shown = planted.parent().unwrap();
        assert_eq!(dirs.meant("cmd"), None);
        // The real one is, whatever lies in the folder.
        let path = std::env::var_os("PATH").unwrap();
        let path: Vec<PathBuf> = std::env::split_paths(&path).collect();
        let (file, _) = meant("cmd", &path, |_| None).unwrap();
        assert!(file.is_absolute() && !file.starts_with(shown), "{}", file.display());
    }

    #[test]
    fn windows_list_of_apps_comes_after_the_path() {
        let dirs = Dirs::new("listed");
        let edit = dirs.put(r"tools\edit.exe", "");
        let app = dirs.put(r"shown\app.exe", "");
        let path = [dirs.0.join("tools")];
        let list = |_: &str| Some(app.clone());
        assert_eq!(meant("edit", &path, list), Some((edit, "")));
        assert_eq!(meant("app -n", &path, list), Some((app.clone(), "-n")));
        assert_eq!(listed(&format!("\"{}\"", app.display())), Some(app.clone()));
        assert_eq!(listed(r"%SystemRoot%\x.exe").map(|file| file.is_absolute()), Some(true));
        assert_eq!(
            (listed("app.exe"), listed(""), listed(r"%NONE_SUCH%\x.exe")),
            (None, None, None)
        );
    }

    /// It would start in Windows' own folder, and what is typed there next would meet the wrong files.
    #[test]
    fn a_prompt_does_not_start_in_a_network_folder() {
        for line in ["cmd", "cmd /c exit"] {
            let started = start_typed(line, Path::new(r"\\localhost\none-such-share"));
            assert!(matches!(started, Err(Error::TypedInNetworkFolder)), "{started:?}");
        }
        assert!(by_prompt(Path::new(r"C:\t\EDIT.CMD")) && by_prompt(Path::new(r"C:\t\a.bat")));
        assert!(!by_prompt(Path::new(r"C:\t\pwsh.exe")));
    }

    #[test]
    fn it_starts_in_the_folder_shown_with_the_line_as_it_was_typed() {
        let dirs = Dirs::new("runs");
        let script = dirs.put(r"tools\say.cmd", "@echo %CD%>said.txt\r\n@>>said.txt echo %*\r\n");
        let shown = dirs.0.join("shown");
        let (file, arguments) = dirs.meant(r#"say "a b" --x=1"#).unwrap();
        assert_eq!(file, script);
        let ended = command_for(&file, arguments, &shown)
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .unwrap();
        assert!(ended.success());
        let said = fs::read_to_string(shown.join("said.txt")).unwrap();
        let said: Vec<&str> = said.lines().map(str::trim).collect();
        assert!(said[0].ends_with("shown"), "{said:?}");
        assert_eq!(said[1], r#""a b" --x=1"#);
    }

    #[test]
    fn a_script_from_the_path_doesnt_run_what_lies_in_the_folder_shown() {
        let dirs = Dirs::new("shim");
        dirs.put(r"tools\shim.cmd", "@call helper\r\n@echo ran>shim.txt\r\n");
        dirs.put(r"shown\helper.cmd", "@echo planted>ran.txt\r\n");
        let shown = dirs.0.join("shown");
        let (file, arguments) = dirs.meant("shim").unwrap();
        let start = command_for(&file, arguments, &shown);
        // Not what these tests were started with, which can have it set.
        let mut own = Command::new(start.get_program());
        own.current_dir(&shown).env_remove("NoDefaultCurrentDirectoryInExePath");
        for (name, value) in start.get_envs() {
            own.env(name, value.unwrap());
        }
        own.creation_flags(CREATE_NO_WINDOW).status().unwrap();
        assert!(shown.join("shim.txt").exists(), "it ran");
        assert!(!shown.join("ran.txt").exists());
    }
}
