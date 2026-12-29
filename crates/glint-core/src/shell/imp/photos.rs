//! A picture opened in Windows' Photos app together with those beside it, so that its arrow keys go through the folder.
//!
//! File Explorer tells Photos of the folder in a way of its own, and Photos opened by the shell's default action shows the
//! one picture only. Windows' launcher takes a query for the files beside it. That query can wait for Windows' search
//! index, which hangs at times, so all of it is done on a thread of its own, and only for a moment.

use glint_win::shell::associations;
use glint_win::text::is_misread;
use std::ffi::OsStr;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::time::Duration;
use windows::Storage::Search::CommonFileQuery;
use windows::Storage::StorageFile;
use windows::System::{Launcher, LauncherOptions};
use windows::core::HSTRING;

/// How long the folder may take before the picture is opened without it.
const FOLDER_TAKES: Duration = Duration::from_millis(1500);
/// How long the app may take to say that it opens.
const APP_TAKES: Duration = Duration::from_secs(5);

/// A thread asks for a folder now. While one hangs, no other is sent after it.
static BUSY: AtomicBool = AtomicBool::new(false);

/// Opens the picture `path` in Photos with those beside it, where Photos is the app for its type. False when it isn't, or
/// when that doesn't work: nothing was opened then.
pub(super) fn open(path: &Path) -> bool {
    if !goes_to_photos(path, associations::app_id) {
        return false;
    }
    let path = HSTRING::from(path.as_os_str());
    within(
        &BUSY,
        FOLDER_TAKES,
        move || beside(&path).ok(),
        |(file, options)| launch(&file, &options).unwrap_or(false),
    )
}

/// Whether Photos is to open `path`, where `app_of` says which app opens a type.
fn goes_to_photos(path: &Path, app_of: impl Fn(&OsStr) -> Option<String>) -> bool {
    if is_misread(path) {
        return false;
    }
    let Some(extension) = path.extension() else {
        return false;
    };
    let mut assoc = std::ffi::OsString::from(".");
    assoc.push(extension);
    app_of(&assoc).is_some_and(|id| id.starts_with("Microsoft.Windows.Photos_"))
}

/// The file at `path`, and how it is launched: with its folder.
///
/// # Errors
///
/// When Windows can't open the file, or has no folder for it.
fn beside(path: &HSTRING) -> windows::core::Result<(StorageFile, LauncherOptions)> {
    glint_win::com::mta();
    let file = StorageFile::GetFileFromPathAsync(path)?.join()?;
    let folder = file.GetParentAsync()?.join()?;
    let options = LauncherOptions::new()?;
    options.SetNeighboringFilesQuery(&folder.CreateFileQuery(CommonFileQuery::DefaultQuery)?)?;
    Ok((file, options))
}

/// # Errors
///
/// When Windows can't launch the app.
fn launch(file: &StorageFile, options: &LauncherOptions) -> windows::core::Result<bool> {
    Launcher::LaunchFileWithOptionsAsync(file, options)?.join()
}

/// Nobody has decided yet.
const PREPARING: u8 = 0;
/// The thread launches: whoever waits doesn't open it as well.
const LAUNCHES: u8 = 1;
/// It took too long: the thread doesn't launch any more.
const GIVEN_UP: u8 = 2;

/// Launches what `prepare` makes on a thread, if that takes no longer than `limit` and no other is at it (`busy`). Either
/// this launches it or it says false, never both.
fn within<T>(
    busy: &'static AtomicBool,
    limit: Duration,
    prepare: impl FnOnce() -> Option<T> + Send + 'static,
    launch: impl FnOnce(T) -> bool + Send + 'static,
) -> bool {
    /// The thread is done, also when it panics.
    struct Done(&'static AtomicBool);
    impl Drop for Done {
        fn drop(&mut self) {
            self.0.store(false, Ordering::SeqCst);
        }
    }
    if busy.swap(true, Ordering::SeqCst) {
        return false;
    }
    let done = Done(busy);
    let stage = Arc::new(AtomicU8::new(PREPARING));
    let its = stage.clone();
    let decide = |stage: &AtomicU8, to: u8| {
        stage
            .compare_exchange(PREPARING, to, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    };
    let (says, opened) = sync_channel(1);
    let thread = std::thread::Builder::new().name("photos".into()).spawn(move || {
        let _done = done;
        let opens = prepare().is_some_and(|prepared| decide(&its, LAUNCHES) && launch(prepared));
        // Nobody waits any more once it took too long.
        let _ = says.send(opens);
    });
    if thread.is_err() {
        return false;
    }
    match opened.recv_timeout(limit) {
        Ok(opens) => opens,
        Err(RecvTimeoutError::Timeout) if !decide(&stage, GIVEN_UP) => {
            // It was launched and hasn't answered: opened once more, it would be there twice.
            !matches!(opened.recv_timeout(APP_TAKES), Ok(false))
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    const SOON: Duration = Duration::from_secs(20);

    #[test]
    fn what_is_ready_in_time_is_launched_and_its_answer_counts() {
        static HERE: AtomicBool = AtomicBool::new(false);
        for answer in [true, false] {
            // The thread before may still be at its end.
            while HERE.load(Ordering::SeqCst) {
                std::thread::yield_now();
            }
            assert_eq!(within(&HERE, SOON, move || Some(answer), |answer| answer), answer);
        }
        while HERE.load(Ordering::SeqCst) {
            std::thread::yield_now();
        }
        assert!(!within(&HERE, SOON, || None::<()>, |()| true));
    }

    /// Windows' search can hang. The picture opens without its folder then, and not a second time once the search goes on.
    #[test]
    fn what_hangs_is_given_up_and_never_launched_later() {
        static HERE: AtomicBool = AtomicBool::new(false);
        let (go_on, hangs) = channel::<()>();
        let (launched, was_launched) = channel::<()>();
        let given_up = within(
            &HERE,
            Duration::from_millis(20),
            move || hangs.recv().ok(),
            move |()| launched.send(()).is_ok(),
        );
        assert!(!given_up);
        assert!(!within(&HERE, SOON, || Some(()), |()| true), "one hangs already");
        go_on.send(()).unwrap();
        // The thread ends without launching: its sender goes.
        assert_eq!(was_launched.recv_timeout(SOON), Err(RecvTimeoutError::Disconnected));
        while HERE.load(Ordering::SeqCst) {
            std::thread::yield_now();
        }
        assert!(within(&HERE, SOON, || Some(()), |()| true), "the next one has its try");
    }

    #[test]
    fn a_file_of_no_app_is_not_for_photos() {
        assert!(!goes_to_photos(
            Path::new(r"C:\a.glint-no-such-type"),
            associations::app_id
        ));
        assert!(!goes_to_photos(Path::new(r"C:\a"), associations::app_id));
    }

    /// Bug: Windows' launcher drops the dot that ends a folder's name, and opened the picture of the folder beside it.
    #[test]
    fn a_picture_that_the_launcher_would_take_for_another_is_not_for_photos() {
        let photos = |_: &OsStr| Some("Microsoft.Windows.Photos_8wekyb3d8bbwe!App".to_owned());
        assert!(goes_to_photos(Path::new(r"C:\dir\a.jpg"), photos));
        assert!(!goes_to_photos(Path::new(r"C:\dir.\a.jpg"), photos));
        assert!(!goes_to_photos(Path::new(r"C:\dir\a.jpg"), |_| None));
    }

    /// Set `GFILES_PICTURE` to a picture in a folder with others.
    #[test]
    #[ignore = "opens the Photos app: by hand"]
    fn a_picture_opens_with_those_beside_it() {
        let picture = std::env::var_os("GFILES_PICTURE").expect("a picture is named");
        let started = std::time::Instant::now();
        assert!(open(Path::new(&picture)));
        assert!(started.elapsed() < FOLDER_TAKES + APP_TAKES);
    }
}
