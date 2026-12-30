//! Windows' Open and Save As dialogs with the look from before Vista, as the window that stands in for one uses it. Such
//! a dialog is given whole paths, which it takes in any folder.

use super::answer::{
    ANSWERS_WITHIN, Boxed, Dialog, Outcome, SETTLED_WITHIN, Stands, Use, enter, heard_out, now, outcome, put, renamed,
    replaces, save_as, used,
};
use super::{LOOK_EVERY, Said, leave};
use glint_model::file_dialog::{Answer, written};
use glint_model::paths::{into_text, same_path};
use glint_win::CallError;
use glint_win::file_dialog::{Group, OldDialog, Question, hides_extensions};
use glint_win::shell::ShellItem;
use glint_win::window::Hwnd;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long a dialog has to say what it asks for, once it is laid out. It says so by the time it is seen.
const TOLD_WITHIN: Duration = Duration::from_millis(600);
/// How long it has to go to a folder that was typed into it, which took it 130 ms at most here.
const GOES_WITHIN: Duration = Duration::from_secs(2);
/// How long it may answer nothing meanwhile: it does so while it reads a folder that is large or on a share.
const ANSWERS_AGAIN_WITHIN: Duration = Duration::from_secs(8);
/// The most files that are given by their whole paths: the dialog looks each of them up from the desktop down, which
/// takes it a second for four hundred. In the folder it shows, the names of two thousand take it a quarter of a second.
const MOST_BY_PATH: usize = 20;

/// Whether Glint stands in for the dialog box at `window`, which is laid out as an Open or Save As dialog of the older
/// look: it does once that one says, in Windows' own words, whether it opens or saves. One whose program wrote something
/// else there is left to Windows. Windows has its words in a dialog before it shows it, so one that is seen, answers
/// and says something else is not waited for: nobody sees it meanwhile.
pub(super) fn is_told(window: Hwnd) -> bool {
    /// How often a dialog that is seen is read before it is taken to say something else. Its program can be too busy to
    /// answer the first time.
    const READ: u32 = 3;
    /// How long it has to say that it answers at all.
    const READS_WITHIN: Duration = Duration::from_millis(50);
    let since = Instant::now();
    let mut read = 0;
    loop {
        if OldDialog::at(window).is_some() {
            return true;
        }
        if window.is_visible() && window.answers_within(READS_WITHIN) {
            read += 1;
        }
        if read == READ || !window.is_window() || since.elapsed() > TOLD_WITHIN {
            return false;
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

impl Boxed for OldDialog {
    fn window(&self) -> Hwnd {
        Self::window(self)
    }

    fn name(&self) -> Result<OsString, CallError> {
        Self::name(self)
    }

    fn set_name(&self, name: &OsStr) -> Result<(), CallError> {
        Self::set_name(self, name)
    }

    fn accept(&self) -> Result<(), CallError> {
        Self::accept(self)
    }

    fn question(&self) -> Option<Question> {
        Self::question(self)
    }

    fn shows(&self, folder: &Path) -> bool {
        self.folder()
            .is_some_and(|shown| same_path(&into_text(shown), &into_text(folder)))
    }
}

impl Dialog for OldDialog {
    fn give(&self, answer: &Answer) -> Result<Outcome, CallError> {
        // Windows tells what is in the box that asks whether to replace a file through COM.
        glint_win::com::mta();
        match answer {
            Answer::Files(files) => open(self, files),
            // It asks for no folder.
            Answer::Folder(_) => Ok(Outcome::Stays),
            Answer::Save(save) => save_as(self, save, hides_extensions()),
            Answer::Address(address) => enter(self, OsStr::new(address), false, SETTLED_WITHIN),
        }
    }

    fn replace(&self, yes: bool) -> Result<Outcome, CallError> {
        replaces(self, yes)
    }

    fn heard_out(&self) -> Outcome {
        heard_out(self)
    }

    fn choose_kind(&self, index: usize, name: &str) -> Result<String, CallError> {
        put(self, OsStr::new(name))?;
        OldDialog::choose_kind(self, index)?;
        renamed(self, name)
    }

    fn stands(&self) -> Option<Stands> {
        // Windows says what the folders it shows are called through COM.
        glint_win::com::mta();
        self.window().is_window().then(|| Stands {
            name: into_text(self.name().unwrap_or_default()),
            folder: self.folder(),
        })
    }

    fn controls(&self) -> Vec<Group> {
        OldDialog::controls(self)
    }

    fn uses(&self, control: &Use, name: Option<&str>) -> Result<String, CallError> {
        used(self, control, name)
    }

    fn cancel(&self) {
        // It fails only for a dialog that has gone.
        if OldDialog::cancel(self).is_ok() {
            outcome(self, false, SETTLED_WITHIN);
        }
    }

    fn leave(&self) {
        leave(self.window());
    }

    fn say(&self, said: &Said) {
        said.say();
    }
}

/// Gives the dialog the files to open: by their whole paths, or, where they are many and in one folder, by their names
/// once it shows that folder.
///
/// # Errors
///
/// When the dialog has gone, or its program doesn't answer.
fn open(dialog: &OldDialog, files: &[PathBuf]) -> Result<Outcome, CallError> {
    if files.len() > MOST_BY_PATH
        && let Some(folder) = files.first().and_then(|file| file.parent())
        && files.iter().all(|file| file.parent() == Some(folder))
    {
        if goes_to(dialog, folder)? {
            let names: Vec<PathBuf> = files
                .iter()
                .filter_map(|file| file.file_name())
                .map(PathBuf::from)
                .collect();
            return enter(dialog, &written(&names), false, ANSWERS_WITHIN);
        }
        // It closed, or says something of the folder.
        if let Some(instead) = now(dialog, false) {
            return Ok(instead);
        }
    }
    enter(dialog, &written(files), false, ANSWERS_WITHIN)
}

/// Whether a dialog that was sent to a folder shows it, by what `is_there` says: `None` while it answers nothing, as while
/// it reads the folder. It has `within` that time from when it last didn't answer, all in all `reads` long, and has other
/// things to do when it `stops`.
fn gets_there(
    is_there: impl Fn() -> Option<bool>,
    stops: impl Fn() -> bool,
    within: Duration,
    reads: Duration,
) -> bool {
    let began = Instant::now();
    let mut since = began;
    loop {
        match is_there() {
            Some(true) => return true,
            Some(false) => {}
            None => since = Instant::now(),
        }
        if stops() || since.elapsed() > within || began.elapsed() > reads {
            return false;
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

/// Takes the dialog to `folder`, typed into its box, unless it is there. Whether it shows it then: its box is empty
/// again, and its list of places says what the folder is called.
///
/// # Errors
///
/// When the dialog has gone, or its program doesn't answer.
pub(super) fn goes_to(dialog: &OldDialog, folder: &Path) -> Result<bool, CallError> {
    // Windows says what a folder is called through COM.
    glint_win::com::mta();
    if dialog.shows(folder) {
        return Ok(true);
    }
    let Some(called) = ShellItem::from_path(folder).ok().and_then(|folder| folder.name()) else {
        return Ok(false);
    };
    dialog.set_name(folder.as_os_str())?;
    dialog.accept()?;
    let is_there = || {
        dialog
            .name()
            .ok()
            .map(|name| name.is_empty() && dialog.place() == called)
    };
    Ok(gets_there(
        is_there,
        || now(dialog, false).is_some(),
        GOES_WITHIN,
        ANSWERS_AGAIN_WITHIN,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_dialog_that_answers_nothing_while_it_reads_a_folder_is_waited_for() {
        const WITHIN: Duration = Duration::from_millis(40);
        let looked = Cell::new(0);
        let gets_there = |reads: Duration, stops: bool, is_there: &dyn Fn(u32) -> Option<bool>| {
            looked.set(0);
            let look = || {
                looked.set(looked.get() + 1);
                is_there(looked.get())
            };
            gets_there(look, || stops, WITHIN, reads)
        };
        let long = Duration::from_secs(20);
        // It answers nothing for longer than it may take to go there.
        assert!(gets_there(long, false, &|look| (look > 30).then_some(look > 32)));
        assert_eq!(looked.get(), 33);
        // One that says it is elsewhere, never answers, or says something first is given up on.
        assert!(!gets_there(long, false, &|_| Some(false)));
        assert!(!gets_there(WITHIN, false, &|_| None));
        assert!(!gets_there(long, true, &|_| None));
        assert_eq!(looked.get(), 1);
    }
}
