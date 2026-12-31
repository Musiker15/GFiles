//! Files that can't be deleted, moved or renamed because a program has them open, which programs those are, and closing
//! them.

use crate::fsx::{in_remote_folder, on_other_computer};
use crate::locks::imp::collect_candidate_files;
use crate::locks::{Error, LockingProcess, who_locks_now};
use crate::recycle::runs;
use glint_model::paths::{into_text, is_device_path};
use glint_win::process::image_path;
use glint_win::program::Program;
use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::ERROR_SHARING_VIOLATION;
use windows::Win32::Storage::FileSystem::{
    DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE,
};

/// The longest that many items are looked at. Whatever is left Windows says itself when it comes to it.
const LONGEST: Duration = Duration::from_millis(300);

/// A program that has a file open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holder {
    /// The number of its process.
    pub id: u32,
    /// When that began, which tells it from a later one with its number.
    pub started: u64,
    /// What it is called.
    pub name: String,
    /// It may be closed from here. Not Explorer, a service or a part of Windows, nor a program with more rights than this
    /// one has.
    pub closes: bool,
}

/// What is in the way of deleting, moving or renaming some items.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    /// The items that can't go now, a folder for a file in it.
    pub items: Vec<PathBuf>,
    /// The programs that have them open, or files in them.
    pub by: Vec<Holder>,
}

/// What is done to the items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Going {
    /// They are deleted, which a program that runs is in the way of as well.
    Deleted,
    /// They get another name, or another place on their drive. To another drive they are copied, and deleted after.
    Moved,
}

/// The programs that have the files at `paths` open, or files in the folders there.
///
/// # Errors
///
/// When Windows doesn't say.
pub fn holders(paths: &[PathBuf]) -> Result<Vec<Holder>, Error> {
    let report = who_locks_now(paths)?;
    Ok(report.processes.into_iter().map(Holder::of).collect())
}

/// What is in the way of `paths`, when programs of this PC are that Windows can name.
#[must_use]
pub fn in_the_way(paths: &[PathBuf], going: Going) -> Option<Held> {
    let until = Instant::now() + LONGEST;
    let here = |path: &&PathBuf| {
        let text = into_text(path.as_os_str());
        !is_device_path(&text) && !on_other_computer(&text) && !in_remote_folder(&text)
    };
    let mut found: Vec<(PathBuf, Vec<PathBuf>)> = Vec::new();
    for path in paths.iter().filter(here) {
        if Instant::now() > until {
            break;
        }
        let files = blocked(path, going, until);
        if !files.is_empty() {
            found.push((path.clone(), files));
        }
    }
    let files: Vec<PathBuf> = found.iter().flat_map(|(_, files)| files.iter().cloned()).collect();
    if files.is_empty() {
        return None;
    }
    let by = holders(&files).ok().filter(|by| !by.is_empty())?;
    Some(Held {
        items: found.into_iter().map(|(item, _)| item).collect(),
        by,
    })
}

/// The file at `path`, or those in the folder there, that a program has open in a way that keeps them where they are.
fn blocked(path: &Path, going: Going, until: Instant) -> Vec<PathBuf> {
    let stays = |file: &PathBuf| is_kept(file) || (going == Going::Deleted && runs(file));
    if !path.symlink_metadata().is_ok_and(|found| found.is_dir()) {
        let file = path.to_path_buf();
        return if stays(&file) { vec![file] } else { Vec::new() };
    }
    let files = collect_candidate_files(&[path.to_path_buf()]);
    let kept: Vec<PathBuf> = files
        .iter()
        .take_while(|_| Instant::now() < until)
        .filter(|file| stays(file))
        .cloned()
        .collect();
    // A folder keeps its name and place as long as anything in it is open, however that is shared.
    if kept.is_empty() && going == Going::Moved && holders(&files).is_ok_and(|by| !by.is_empty()) {
        return files;
    }
    kept
}

/// Whether a program has the file at `path` open and doesn't let it be deleted or renamed.
fn is_kept(path: &Path) -> bool {
    let opened = OpenOptions::new()
        .access_mode(DELETE.0)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
        .open(path);
    let violation = ERROR_SHARING_VIOLATION.0.cast_signed();
    opened.is_err_and(|error| error.raw_os_error() == Some(violation))
}

impl Holder {
    fn of(process: LockingProcess) -> Self {
        let LockingProcess {
            pid,
            started,
            name,
            kind,
        } = process;
        let program = matches!(kind.as_str(), "app" | "console")
            .then(|| Program::open(pid, started))
            .flatten();
        let closes = program.is_some_and(|program| {
            kind == "console" || program.has_windows() || image_path(pid).is_some_and(|image| !is_of_windows(&image))
        });
        Self {
            id: pid,
            started,
            name,
            closes,
        }
    }

    /// The program, if it still runs and may be closed.
    #[must_use]
    pub fn program(&self) -> Option<Program> {
        self.closes.then(|| Program::open(self.id, self.started)).flatten()
    }
}

/// Whether the program at `image` comes with Windows. Without a window it does something for other programs, as the host
/// of a preview does.
fn is_of_windows(image: &Path) -> bool {
    let Some(windows) = std::env::var_os("SystemRoot") else {
        return true;
    };
    let lower = |path: &Path| into_text(path.as_os_str()).to_lowercase();
    Path::new(&lower(image)).starts_with(lower(Path::new(&windows)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::extract::testing::Scratch;
    use std::fs;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::process::{Child, Command, Stdio};

    /// The file that `holds` opens, and how it shares it.
    const FILE: &str = "GFILES_TEST_HELD";
    const SHARE: &str = "GFILES_TEST_SHARE";
    const OPENED: &str = "the file is open";

    /// A child process that has a file open until its input ends.
    #[test]
    #[ignore = "the process another test starts"]
    fn holds() {
        let Some(path) = std::env::var_os(FILE) else { return };
        let share = std::env::var(SHARE).ok().and_then(|share| share.parse().ok());
        let _file = OpenOptions::new()
            .read(true)
            .share_mode(share.unwrap_or(0))
            .open(path)
            .expect("the file");
        writeln!(std::io::stdout(), "{OPENED}").expect("a line");
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
    }

    struct Holding(Child);

    impl Holding {
        fn start(file: &Path, share: u32) -> Self {
            let mut child = Command::new(std::env::current_exe().expect("this program"))
                .args(["--exact", "--ignored", "held::tests::holds", "--nocapture"])
                .env(FILE, file)
                .env(SHARE, share.to_string())
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .expect("a child");
            let mut lines = BufReader::new(child.stdout.take().expect("its output")).lines();
            assert!(lines.any(|line| line.is_ok_and(|line| line.contains(OPENED))));
            Self(child)
        }
    }

    impl Drop for Holding {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// A folder whose path is the long one, as the Restart Manager wants it.
    fn scratch(test: &str) -> (Scratch, PathBuf) {
        let dir = Scratch::new(test);
        let long = fs::canonicalize(&*dir).expect("its path");
        let long = into_text(long.as_os_str()).trim_start_matches(r"\\?\").to_owned();
        (dir, long.into())
    }

    #[test]
    fn a_program_that_keeps_a_file_is_in_the_way_and_can_be_ended() {
        let (_dir, folder) = scratch("held-file");
        let (file, free, inner) = (folder.join("a.txt"), folder.join("b.txt"), folder.join("c\\d"));
        fs::create_dir_all(&inner).expect("folders");
        let deep = inner.join("e.txt");
        for path in [&file, &free, &deep] {
            fs::write(path, b"x").expect("a file");
        }
        let all = [file.clone(), free.clone(), folder.join("c")];
        assert_eq!(in_the_way(&all, Going::Deleted), None);

        let (one, two) = (Holding::start(&file, 1), Holding::start(&deep, 1));
        let held = in_the_way(&all, Going::Moved).expect("both are held");
        assert_eq!(held.items, [file.clone(), folder.join("c")]);
        let mut ids: Vec<u32> = held.by.iter().map(|holder| holder.id).collect();
        ids.sort_unstable();
        let mut wanted = [one.0.id(), two.0.id()];
        wanted.sort_unstable();
        assert_eq!(ids, wanted);
        assert_eq!(in_the_way(&[free], Going::Deleted), None);

        for holder in &held.by {
            assert!(holder.closes, "it is no part of Windows");
            let program = holder.program().expect("it runs");
            program.end().expect("it ends");
            assert!(program.has_ended(Duration::from_secs(10)));
            assert!(holder.program().is_none());
        }
        assert_eq!(in_the_way(&all, Going::Moved), None);
    }

    #[test]
    fn a_file_that_a_program_lets_go_is_not_kept_but_its_program_is_known() {
        let (_dir, folder) = scratch("held-shared");
        let file = folder.join("a.txt");
        fs::write(&file, b"x").expect("a file");
        let holding = Holding::start(&file, 7);
        assert_eq!(in_the_way(std::slice::from_ref(&file), Going::Deleted), None);
        let known = holders(&[file]).expect("Windows says");
        assert_eq!(
            known.iter().map(|holder| holder.id).collect::<Vec<_>>(),
            [holding.0.id()]
        );
    }

    #[test]
    fn a_running_program_is_in_the_way_of_deleting_only() {
        let (_dir, folder) = scratch("held-program");
        let program = folder.join("test.exe");
        let cmd = Path::new(&std::env::var_os("SystemRoot").expect("Windows says")).join("System32\\cmd.exe");
        fs::copy(cmd, &program).expect("a copy");
        let child = Command::new(&program)
            .args(["/D", "/K"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .expect("it starts");
        let id = child.id();
        let _ends = Holding(child);
        let paths = [program];
        assert_eq!(in_the_way(&paths, Going::Moved), None, "Windows renames it");
        let held = in_the_way(&paths, Going::Deleted).expect("it runs");
        // A virus scanner may have a look at it too.
        assert!(held.by.iter().any(|holder| holder.id == id), "{:?}", held.by);
    }

    #[test]
    fn what_windows_needs_is_named_and_not_closed() {
        let (_dir, folder) = scratch("held-kinds");
        let file = folder.join("a.txt");
        fs::write(&file, b"x").expect("a file");
        let holding = Holding::start(&file, 1);
        let ours = holders(&[file]).expect("Windows says").remove(0);
        let of = |id: u32, started: u64, kind: &str| {
            Holder::of(LockingProcess {
                pid: id,
                started,
                name: "It".into(),
                kind: kind.into(),
            })
            .closes
        };
        assert!(of(ours.id, ours.started, "app") && of(ours.id, ours.started, "console"));
        for kind in ["service", "explorer", "critical"] {
            assert!(!of(ours.id, ours.started, kind), "{kind}");
        }
        assert!(!of(ours.id, ours.started + 1, "app"), "another one had its number");
        drop(holding);
        // A part of Windows without a window works for others.
        let log = folder.join("log.txt");
        let host = Command::new("cmd.exe")
            .args(["/D", "/K"])
            .stdin(Stdio::piped())
            .stdout(fs::File::create(&log).expect("a file"))
            .spawn()
            .expect("it starts");
        let _ends = Holding(host);
        let host = holders(&[log]).expect("Windows says").remove(0);
        assert!(!of(host.id, host.started, "app"));
        assert!(of(host.id, host.started, "console"), "a terminal is somebody's");
    }

    #[test]
    fn a_program_of_windows_is_told_by_its_folder() {
        let windows = PathBuf::from(std::env::var_os("SystemRoot").expect("Windows says"));
        assert!(is_of_windows(&windows.join("SYSTEM32\\dllhost.exe")));
        assert!(!is_of_windows(&windows.with_file_name("Windows Tools").join("a.exe")));
        assert!(!is_of_windows(Path::new("D:\\Apps\\a.exe")));
    }

    #[test]
    fn a_folder_with_an_open_file_in_it_is_kept_from_moving() {
        let (_dir, folder) = scratch("held-in-folder");
        let inner = folder.join("c");
        fs::create_dir_all(&inner).expect("a folder");
        let file = inner.join("a.txt");
        fs::write(&file, b"x").expect("a file");
        let _reads = Holding::start(&file, 7);
        assert!(fs::rename(&inner, folder.join("d")).is_err(), "Windows refuses");
        let held = in_the_way(std::slice::from_ref(&inner), Going::Moved).expect("so it is asked");
        assert_eq!(held.items, std::slice::from_ref(&inner));
        assert_eq!(
            in_the_way(&[inner], Going::Deleted),
            None,
            "the file lets itself be deleted"
        );
    }
}
