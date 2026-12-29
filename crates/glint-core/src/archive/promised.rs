//! Files that another program put on the clipboard or drags here without a path, written where Windows' file engine can
//! copy them from.

use super::extract::{self, Extraction};
use super::staging::{counted, in_lane};
use super::tree::clean_path;
use super::{Damage, Error, Failure, Skipped, StageProgress, Staged};
use crate::fsx::{NewItem, create_numbered_in};
use crate::host::ipc::Channel;
use crate::xray::DownloadMark;
use glint_model::paths::into_text;
use glint_win::clipboard::{Later, Promised, has_promised_files};
use glint_win::{CallError, com, time};
use std::ffi::OsStr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, SendError};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};
use std::{fs, io, thread};

/// How often the clipboard is tried while another program has it open, and the wait before the next try.
const TRIES: usize = 10;
const WAIT: Duration = Duration::from_millis(50);
/// How long a stop waits for the other program, which may hang.
const PATIENCE: Duration = Duration::from_secs(1);

/// What was dropped on a window last, until [`dropped_stage`] takes it.
static DROPPED: Mutex<Option<Dropped>> = Mutex::new(None);

/// Files that were dropped without a path.
enum Dropped {
    /// The program that they were dragged out of hands them over now that the drop is over.
    ToCome(Later),
    /// It waited in the drop until they were written.
    Written(Result<Staged, Failure>),
}

/// Puts `dropped` in the place of what was dropped before, which this returns.
fn put_dropped(dropped: Option<Dropped>) -> Option<Dropped> {
    let mut there = DROPPED.lock().unwrap_or_else(PoisonError::into_inner);
    std::mem::replace(&mut there, dropped)
}

/// Takes files that are being dropped on a window and have no path, for [`dropped_stage`]. The program that they are dragged
/// out of waits for this call: its files are written in it, unless the program says that it can go on meanwhile.
pub fn receive(promised: &Promised) {
    let dropped = promised.later().map_or_else(
        || Dropped::Written(staged(promised, &AtomicBool::new(false), &Channel::new(|_| Ok(())))),
        Dropped::ToCome,
    );
    // Nobody came for those before.
    discard(put_dropped(Some(dropped)));
}

/// Writes the files that were dropped last ([`receive`]) into a new staging folder, as [`clipboard_stage`] does with those on
/// the clipboard.
///
/// # Errors
///
/// The same as [`clipboard_stage`]'s.
pub fn dropped_stage(
    lane: String,
    on_progress: Channel<StageProgress>,
) -> impl Future<Output = Result<Staged, Error>> + Send {
    // Taken at once, and not when the future runs: another drop can come before that.
    let dropped = put_dropped(None);
    in_lane(lane, move |cancel| Ok(written(dropped, cancel, &on_progress)?))
}

/// Lets go of the files that were dropped last ([`receive`]), as they can't go where they were dropped.
pub fn forget_dropped() {
    discard(put_dropped(None));
}

/// Removes what was written of `dropped`. Its program is told that nobody reads it any more.
fn discard(dropped: Option<Dropped>) {
    if let Some(Dropped::Written(Ok(staged))) = dropped {
        extract::remove_tree(Path::new(&staged.folder));
    }
}

/// The files of `dropped`, written now if they aren't yet.
///
/// # Errors
///
/// The same as [`clipboard_stage`]'s.
fn written(
    dropped: Option<Dropped>,
    cancel: &AtomicBool,
    progress: &Channel<StageProgress>,
) -> Result<Staged, Failure> {
    match dropped {
        None => Err(Failure::NotFound),
        Some(Dropped::Written(staged)) => staged,
        Some(Dropped::ToCome(files)) => {
            let progress = progress.clone();
            with_ole(cancel, move |stop| {
                let promised = files.here().map_err(|error| refused(&error))?;
                staged(&promised, stop, &progress)
            })
        }
    }
}

/// Whether there are any on the clipboard. Quick: it isn't opened.
#[must_use]
pub fn clipboard_promises() -> bool {
    has_promised_files()
}

/// Writes the files that another program put on the clipboard without a path (attachments copied in Outlook, what was
/// copied in a Remote Desktop window) into a new staging folder. Reports progress, and stops when the tab `lane` cancels.
/// Files that can't be had are left out and reported.
///
/// # Errors
///
/// When there are none, nothing could be had, they don't fit on the drive, or the tab cancels.
pub async fn clipboard_stage(lane: String, on_progress: Channel<StageProgress>) -> Result<Staged, Error> {
    in_lane(lane, move |cancel| {
        Ok(with_ole(cancel, move |stop| stage(stop, &on_progress))?)
    })
    .await
}

/// Does `work` on a thread that has OLE. It changes a thread for good, so the thread isn't one of the pool's.
///
/// `work` hears of a stop by the flag it is given. The other program may hang meanwhile, and OLE goes on waiting for it even
/// when its call is cancelled. The thread is then left behind, and cleans up when the program has ended.
///
/// # Errors
///
/// `work`'s, or why the thread has no OLE.
fn with_ole(
    cancel: &AtomicBool,
    work: impl FnOnce(&AtomicBool) -> Result<Staged, Failure> + Send + 'static,
) -> Result<Staged, Failure> {
    let (tell, done) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(cancel.load(Ordering::Relaxed)));
    let stopped = Arc::clone(&stop);
    thread::spawn(move || {
        let ready = com::ole().map_err(|error| refused(&error));
        if let Err(SendError(Ok(staged))) = tell.send(ready.and_then(|()| work(&stopped))) {
            // Nobody waits for them any more.
            extract::remove_tree(Path::new(&staged.folder));
        }
    });
    let mut since: Option<Instant> = None;
    loop {
        match done.recv_timeout(WAIT) {
            Ok(done) => return done,
            Err(RecvTimeoutError::Disconnected) => return Err(Failure::Damaged(Damage::Senseless)),
            Err(RecvTimeoutError::Timeout) => {}
        }
        if cancel.load(Ordering::Relaxed) {
            stop.store(true, Ordering::Relaxed);
            if since.get_or_insert_with(Instant::now).elapsed() > PATIENCE {
                return Err(Failure::Cancelled);
            }
        }
    }
}

/// What [`clipboard_stage`] does, on a thread with OLE.
///
/// # Errors
///
/// The same as [`clipboard_stage`]'s.
fn stage(cancel: &AtomicBool, progress: &Channel<StageProgress>) -> Result<Staged, Failure> {
    let mut tries = 1;
    let promised = loop {
        match Promised::on_clipboard() {
            _ if cancel.load(Ordering::Relaxed) => return Err(Failure::Cancelled),
            // It says that it has some, and its list couldn't be had.
            Ok(promised) if tries < TRIES && promised.files().is_empty() && has_promised_files() => {}
            Err(_) if tries < TRIES => {}
            read => break read.map_err(|error| refused(&error))?,
        }
        tries += 1;
        thread::sleep(WAIT);
    };
    staged(&promised, cancel, progress)
}

/// Writes all that is `promised` into a new staging folder, which goes again when that fails.
///
/// # Errors
///
/// The same as [`clipboard_stage`]'s.
fn staged(promised: &Promised, cancel: &AtomicBool, progress: &Channel<StageProgress>) -> Result<Staged, Failure> {
    let folder = extract::new_folder(Extraction::Copy)?;
    let staged = write_all(promised, &folder, cancel, progress);
    if staged.is_err() {
        extract::remove_tree(&folder);
    }
    staged
}

/// A call that failed, in Windows' words.
fn refused(error: &CallError) -> Failure {
    io::Error::other(error.message()).into()
}

/// Writes all that is `promised` into `folder`.
///
/// # Errors
///
/// The same as [`clipboard_stage`]'s.
fn write_all(
    promised: &Promised,
    folder: &Path,
    cancel: &AtomicBool,
    progress: &Channel<StageProgress>,
) -> Result<Staged, Failure> {
    let files = promised.files();
    let mut sizes = files.iter().filter(|file| !file.dir).map(|file| file.size);
    // Nobody knows how much it is when one of them doesn't say its size.
    let bytes = sizes
        .try_fold(0_u64, |sum, size| Some(sum.saturating_add(size?)))
        .unwrap_or_default();
    extract::check_space(folder, bytes)?;
    let on = counted(bytes, cancel, progress);
    let mark = promised.zone().map(DownloadMark::of_zone);
    let (mut skipped, mut why) = (Vec::new(), None);
    for (at, file) in files.iter().enumerate() {
        let written = write(promised, at, folder, mark.as_ref(), &on);
        // Folders and what can't be had count no bytes, which is when `on` would say so.
        if cancel.load(Ordering::Relaxed) {
            return Err(Failure::Cancelled);
        }
        match written {
            Ok(()) => {}
            Err(Failure::Cancelled) => return Err(Failure::Cancelled),
            Err(failure) => {
                skipped.push(Skipped {
                    path: into_text(&file.path),
                    reason: failure.to_string(),
                });
                why.get_or_insert(failure);
            }
        }
    }
    let made = fs::read_dir(folder)?.map(|made| Ok(into_text(made?.path())));
    let paths = made.collect::<io::Result<Vec<String>>>()?;
    if paths.is_empty() {
        return Err(why.unwrap_or(Failure::NotFound));
    }
    Ok(Staged {
        folder: into_text(folder),
        paths,
        skipped,
        bytes,
    })
}

/// Writes the file that is `promised` at `at` in the list below `folder`, whatever its name leads to, with `mark` on it. It
/// gets a number when another one has its name, as two attachments can. `on` hears of the bytes and says whether to go on.
///
/// # Errors
///
/// When the program doesn't hand it over, it can't be written, or `on` says to stop.
fn write(
    promised: &Promised,
    at: usize,
    folder: &Path,
    mark: Option<&DownloadMark>,
    on: &impl Fn(u64) -> bool,
) -> Result<(), Failure> {
    let Some(file) = promised.files().get(at) else {
        return Ok(());
    };
    let said = into_text(&file.path);
    let path = clean_path(&said);
    let path: Vec<&str> = path.iter().map(String::as_str).collect();
    let Some((name, above)) = path.split_last() else {
        return Err(Failure::Damaged(Damage::UnsafeName(said)));
    };
    if file.dir {
        return Ok(fs::create_dir_all(extract::inside(folder, &path)?)?);
    }
    let above = extract::inside(folder, above)?;
    fs::create_dir_all(&above)?;
    let mut bytes = promised.open(at).map_err(|error| refused(&error))?;
    let dest = create_numbered_in(&above, OsStr::new(name), NewItem::File).map_err(io::Error::other)?;
    let entry = extract::Entry {
        size: None,
        modified: time::unix_ms_saturating(file.modified),
        mark,
        read_only: false,
    };
    extract::write_entry(&mut bytes, &dest, entry, &mut |written| on(written))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::extract::testing::Scratch;
    use glint_win::clipboard::testing::{HANGS, NOTHING, promise, promised, promised_from, with_own_clipboard};
    use std::cell::RefCell;

    /// Held by the tests that drop files, as there is one place for them.
    static DROPPING: Mutex<()> = Mutex::new(());

    /// What is below `folder`, each path with what is in it, `None` for a folder.
    fn below(folder: &Path) -> Vec<(String, Option<String>)> {
        let found = RefCell::new(Vec::new());
        let mut folders = vec![folder.to_path_buf()];
        while let Some(next) = folders.pop() {
            for entry in fs::read_dir(next).expect("a folder").flatten() {
                let path = entry.path();
                let name = into_text(path.strip_prefix(folder).expect("below it"));
                found.borrow_mut().push((name, fs::read_to_string(&path).ok()));
                if path.is_dir() {
                    folders.push(path);
                }
            }
        }
        let mut found = found.into_inner();
        found.sort();
        found
    }

    #[test]
    fn files_without_a_path_are_written_into_a_folder_of_their_own() {
        let test = "archive::promised::tests::files_without_a_path_are_written_into_a_folder_of_their_own";
        with_own_clipboard(test, || {
            com::ole().expect("OLE on this thread");
            let _scratch = Scratch::new("promised");
            promise(&[
                ("Trip", None),
                ("Trip\\a.txt", Some(b"one")),
                ("a.txt", Some(b"two")),
                ("A.txt", Some(b"three")),
                ("..\\..\\out.txt", Some(b"four")),
                ("C:\\Trip\\con", Some(b"five")),
                ("..", Some(b"six")),
            ]);
            let heard = Arc::new(Mutex::new(Vec::new()));
            let steps = Arc::clone(&heard);
            let progress = Channel::new(move |step: StageProgress| {
                steps.lock().expect("no panic").push(step);
                Ok(())
            });
            let staged = stage(&AtomicBool::new(false), &progress).expect("the files");
            let file = |path: &str, text: &str| (path.to_owned(), Some(text.to_owned()));
            let folder = |path: &str| (path.to_owned(), None);
            assert_eq!(
                below(Path::new(&staged.folder)),
                [
                    file("A (2).txt", "three"),
                    folder("C_"),
                    folder("C_\\Trip"),
                    file("C_\\Trip\\_con", "five"),
                    folder("Trip"),
                    file("Trip\\a.txt", "one"),
                    file("a.txt", "two"),
                    file("out.txt", "four"),
                ]
            );
            let left_out: Vec<&str> = staged.skipped.iter().map(|file| file.path.as_str()).collect();
            assert_eq!(
                (staged.paths.len(), left_out),
                (5, vec![".."]),
                "it names nothing, which is said"
            );
            assert_eq!(staged.bytes, 22, "of all that are listed");
            assert_eq!(
                heard.lock().expect("no panic").first(),
                Some(&StageProgress { done: 0, total: 22 })
            );

            // One that is stopped leaves nothing behind.
            let beside = Path::new(&staged.folder).parent().expect("the folder of the copies");
            let stopped = stage(&AtomicBool::new(true), &progress);
            assert!(matches!(stopped, Err(Failure::Cancelled)), "{stopped:?}");
            assert_eq!(fs::read_dir(beside).expect("a folder").count(), 1);

            // Nothing is there to paste.
            let mut clipboard = glint_win::clipboard::Clipboard::open().expect("the clipboard");
            clipboard.empty().expect("an empty clipboard");
            drop(clipboard);
            let none = stage(&AtomicBool::new(false), &progress);
            assert!(matches!(none, Err(Failure::NotFound)), "{none:?}");
        });
    }

    #[test]
    fn dropped_files_are_written_in_the_drop_or_after_it_as_their_program_says() {
        com::ole().expect("OLE on this thread");
        let _alone = DROPPING.lock().unwrap_or_else(PoisonError::into_inner);
        let _scratch = Scratch::new("dropped");
        let here = |goes_on: bool| {
            let (promised, told) = promised(&[("Trip", None), ("Trip\\a.txt", Some(b"one"))], goes_on);
            receive(&promised);
            (put_dropped(None), told)
        };
        let write = |dropped| written(dropped, &AtomicBool::new(false), &Channel::new(|_| Ok(()))).expect("the files");
        let expected = [
            ("Trip".to_owned(), None),
            ("Trip\\a.txt".to_owned(), Some("one".to_owned())),
        ];

        let (dropped, told) = here(false);
        assert!(matches!(&dropped, Some(Dropped::Written(Ok(staged))) if below(Path::new(&staged.folder)) == expected));
        assert_eq!(told.take(), [""; 0]);
        let first = write(dropped);

        let (dropped, told) = here(true);
        assert_eq!(told.take(), ["start"]);
        let second = write(dropped);
        assert_eq!(below(Path::new(&second.folder)), expected);
        assert_eq!(told.take(), ["end"], "the program may let go of them");
        assert_ne!(first.folder, second.folder);

        // What nobody came for goes when more is dropped.
        let (waits, _) = promised(&[("b.txt", Some(b"two"))], false);
        put_dropped(Some(Dropped::Written(Ok(first.clone()))));
        receive(&waits);
        assert!(!Path::new(&first.folder).exists());
        put_dropped(None);
        assert!(matches!(
            written(None, &AtomicBool::new(false), &Channel::new(|_| Ok(()))),
            Err(Failure::NotFound)
        ));
    }

    #[test]
    fn what_cannot_be_had_is_named_and_the_rest_is_written() {
        com::ole().expect("OLE on this thread");
        let _scratch = Scratch::new("partly");
        let (promised, _) = promised(&[("a.txt", Some(NOTHING)), ("b.txt", Some(b"two"))], false);
        let staged = staged(&promised, &AtomicBool::new(false), &Channel::new(|_| Ok(()))).expect("the rest");
        assert_eq!(
            below(Path::new(&staged.folder)),
            [("b.txt".to_owned(), Some("two".to_owned()))]
        );
        assert_eq!(staged.skipped.len(), 1);
        assert_eq!(staged.skipped[0].path, "a.txt");
        assert_ne!(staged.skipped[0].reason, "");
    }

    #[test]
    fn a_stop_is_heard_where_no_bytes_come() {
        com::ole().expect("OLE on this thread");
        let _scratch = Scratch::new("stopped");
        let (folders, _) = promised(&[("a", None), ("b", None)], false);
        let stopped = staged(&folders, &AtomicBool::new(true), &Channel::new(|_| Ok(())));
        assert!(matches!(stopped, Err(Failure::Cancelled)), "{stopped:?}");
    }

    #[test]
    fn a_stop_does_not_wait_for_a_program_that_hangs() {
        let test = "archive::promised::tests::a_stop_does_not_wait_for_a_program_that_hangs";
        with_own_clipboard(test, || {
            let _scratch = Scratch::new("hangs");
            promise(&[("a.txt", Some(HANGS)), ("b.txt", Some(b"two"))]);
            let (started, cancel) = (Instant::now(), AtomicBool::new(false));
            let stopped = thread::scope(|scope| {
                scope.spawn(|| {
                    thread::sleep(Duration::from_millis(300));
                    cancel.store(true, Ordering::Relaxed);
                });
                with_ole(&cancel, |stop| stage(stop, &Channel::new(|_| Ok(()))))
            });
            assert!(matches!(stopped, Err(Failure::Cancelled)), "{stopped:?}");
            assert!(started.elapsed() < Duration::from_secs(15), "{:?}", started.elapsed());
        });
    }

    #[test]
    fn files_that_go_nowhere_are_let_go_of() {
        com::ole().expect("OLE on this thread");
        let _alone = DROPPING.lock().unwrap_or_else(PoisonError::into_inner);
        let _scratch = Scratch::new("nowhere");
        let files: [(&str, Option<&[u8]>); 1] = [("b.txt", Some(b"two"))];
        let (waits, _) = promised(&files, false);
        receive(&waits);
        let dropped = put_dropped(None);
        let Some(Dropped::Written(Ok(staged))) = &dropped else {
            panic!("they are written in the drop");
        };
        let folder = staged.folder.clone();
        put_dropped(dropped);
        forget_dropped();
        assert!(!Path::new(&folder).exists());

        let (goes_on, told) = promised(&files, true);
        receive(&goes_on);
        assert_eq!(told.take(), ["start"]);
        forget_dropped();
        assert_eq!(told.take(), ["end"]);
    }

    #[test]
    fn what_a_program_hands_over_is_marked_as_downloaded_unless_it_is_not() {
        com::ole().expect("OLE on this thread");
        let _scratch = Scratch::new("marked");
        let files: [(&str, Option<&[u8]>); 2] = [("Trip", None), ("Trip\\a.exe", Some(b"one"))];
        let marked = |zone, shell_items| {
            let promised = promised_from(&files, zone, shell_items);
            let staged = staged(&promised, &AtomicBool::new(false), &Channel::new(|_| Ok(()))).expect("the files");
            let file = Path::new(&staged.folder).join("Trip\\a.exe");
            assert_eq!(fs::read(&file).expect("its bytes"), b"one");
            DownloadMark::on(&file)
        };
        assert_eq!(marked(None, false), Some(DownloadMark::of_zone(3)));
        assert_eq!(marked(Some(4), false), Some(DownloadMark::of_zone(4)));
        assert_eq!(marked(Some(1), false), None);
        assert_eq!(marked(None, true), None);
    }
}
