//! The dialog as the window that stands in for it uses it, and the answer it is given: typed into its own box, with its
//! button pressed after that.

use super::asked::{folder_shown, shows};
use super::{LOOK_EVERY, Said, leave};
use crate::fsx::{self, NewItem, numbered};
use glint_model::file_dialog::{Answer, Asks, SaveAs, There, Typed, written};
use glint_model::paths::into_text;
use glint_win::CallError;
use glint_win::file_dialog::{FileDialog, Group, Question, choose, hides_extensions, press, write};
use glint_win::window::Hwnd;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long a dialog has to close or to ask something, once its button is pressed, before it is taken to stay.
pub(super) const SETTLED_WITHIN: Duration = Duration::from_millis(1500);
/// How long it has once it was given a file: it closes then, or looks for the file and says what is wrong with it. Here
/// that took it from one second to more than three.
pub(super) const ANSWERS_WITHIN: Duration = Duration::from_secs(4);
/// How long it has when a file of the name is there, so it asks or closes for certain: on a busy PC it can take longer
/// than [`SETTLED_WITHIN`] to ask.
pub(super) const ASKS_WITHIN: Duration = Duration::from_secs(8);
/// How long it has to go to a folder, which can be on a share.
const GOES_WITHIN: Duration = Duration::from_secs(8);
/// How long a dialog that has just gone to a folder is left before its button is pressed. One pressed at once missed
/// the press in half of the tries here, one left for 40 ms in none.
const MOVED_SETTLES: Duration = Duration::from_millis(60);
/// How long its program has to change the name, once another kind of file or one of its own controls was used.
const RENAMED_WITHIN: Duration = Duration::from_millis(100);
/// The most files that are given by their whole paths: the dialog looks each of them up from the desktop down, which
/// takes it eight seconds for three thousand. In a folder it shows already, their names take it a third of a second.
const MOST_BY_PATH: usize = 20;

/// What came of an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The dialog has gone: the program has the answer, or ended.
    Closed,
    /// Windows asks whether to replace the file that is there. Nobody sees its box: Glint's window asks, and
    /// [`Dialog::replace`] gives the answer.
    Replaces,
    /// The dialog or its program says something in a box in front of everything, and waits for the person
    /// ([`Dialog::heard_out`]).
    Says,
    /// The dialog is still there and says nothing.
    Stays,
}

/// What a person does with a control that the program put in its dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Use {
    /// Presses the button, the box to tick or the option at this window.
    Press(Hwnd),
    /// Chooses this line of the list at this window.
    Choose(Hwnd, usize),
    /// Writes this into the field at this window.
    Write(Hwnd, String),
}

/// Where a dialog stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stands {
    /// The name in its box.
    pub name: String,
    /// The folder it shows. `None` for a place that isn't a folder.
    pub folder: Option<PathBuf>,
}

/// A dialog that a window of Glint's stands in for, as that window uses it: a [`FileDialog`] of Windows', or one that a
/// test makes up. Each call waits for the program that asks, so none runs on the window's thread.
pub trait Dialog: Send + Sync {
    /// Gives it the answer.
    ///
    /// # Errors
    ///
    /// When it has gone, or its program doesn't answer.
    fn give(&self, answer: &Answer) -> Result<Outcome, CallError>;

    /// Answers whether to replace the file that is there ([`Outcome::Replaces`]). With No it stays as it was.
    ///
    /// # Errors
    ///
    /// When it has gone, or its program doesn't answer.
    fn replace(&self, yes: bool) -> Result<Outcome, CallError>;

    /// Waits until what it says is heard ([`Outcome::Says`]), for as long as the person takes.
    fn heard_out(&self) -> Outcome;

    /// Chooses the kind of file `index` with `name` in its box, and gives the name it makes of that. It puts the kind's
    /// extension on the name of a file to save, as far as the program lets it.
    ///
    /// # Errors
    ///
    /// When it has gone, or its program doesn't answer.
    fn choose_kind(&self, index: usize, name: &str) -> Result<String, CallError>;

    /// Where it stands now. `None` once it has gone.
    fn stands(&self) -> Option<Stands>;

    /// The controls the program put in it, as they are now.
    fn controls(&self) -> Vec<Group>;

    /// Uses one of them and, for a file to save, gives the name that the program makes of `name`, which is put in its box
    /// first: a program can have the format in a list of its own, and change the extension with it.
    ///
    /// # Errors
    ///
    /// When it has gone, or its program doesn't answer.
    fn uses(&self, control: &Use, name: Option<&str>) -> Result<String, CallError>;

    /// Closes it without an answer, and waits a moment for it to go. One that is still there after that asks something
    /// first, or its program is busy.
    fn cancel(&self);

    /// Leaves it to Windows: it is seen again, and nothing stands in for it any more.
    fn leave(&self);

    /// Tells the Glint that has it in hand.
    fn say(&self, said: &Said);
}

/// A dialog of Windows' with a box that a name is typed into, as far as giving it an answer goes: what the ones since
/// Vista and the ones of the look before it have in common.
pub(super) trait Boxed {
    /// Its window.
    fn window(&self) -> Hwnd;

    /// What its name box holds.
    ///
    /// # Errors
    ///
    /// When it has gone, or its program doesn't answer.
    fn name(&self) -> Result<OsString, CallError>;

    /// Types `name` over that, as by hand.
    ///
    /// # Errors
    ///
    /// When it has gone, or its program doesn't answer.
    fn set_name(&self, name: &OsStr) -> Result<(), CallError>;

    /// Presses its first button.
    ///
    /// # Errors
    ///
    /// When it has gone, or Windows won't send the press.
    fn accept(&self) -> Result<(), CallError>;

    /// The box in which it, or its program, asks or says something now.
    fn question(&self) -> Option<Question>;

    /// Whether it shows `folder`.
    fn shows(&self, folder: &Path) -> bool;
}

impl Boxed for FileDialog {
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
        shows(self, folder)
    }
}

/// Types `name` into the dialog's box, unless it is there: a name that is typed over loses the extension that Windows
/// hides of it ([`save_as`]).
///
/// # Errors
///
/// When the dialog has gone, or its program doesn't answer.
pub(super) fn put(dialog: &impl Boxed, name: &OsStr) -> Result<(), CallError> {
    if dialog.name()? == name {
        return Ok(());
    }
    dialog.set_name(name)
}

/// Gives the dialog where to save. Where Windows `hides` extensions, the dialog shows the name its program gave it
/// without its extension, and saves it with that one only as long as nothing is typed into its box, the same name
/// too. So a name that is still in its box is left as it is, and its button pressed ([`left_as_given`]).
///
/// # Errors
///
/// When the dialog has gone, or its program doesn't answer.
pub(super) fn save_as(dialog: &impl Boxed, save: &SaveAs, hides: bool) -> Result<Outcome, CallError> {
    let taken = save.taken.is_some();
    if hides
        && !save.exactly
        && let Some(came) = left_as_given(dialog, save, taken)?
    {
        return Ok(came);
    }
    enter(dialog, &typed(save), taken, saves_within(taken))
}

/// How long a dialog has to do something with the name to save under. `taken` says that a file of that name is there, which it
/// may take longer to ask about.
const fn saves_within(taken: bool) -> Duration {
    if taken { ASKS_WITHIN } else { ANSWERS_WITHIN }
}

/// Saves under the name that is in the dialog's box as its program gave it: its button is pressed with nothing typed
/// over the name. A dialog that shows another folder than the one to save in is taken there first, and puts the name
/// back once it shows it. `None` where its box holds another name, and where the folder or the name takes too long
/// to come: the whole path says where to save all the same, short of the extension that Windows hides.
///
/// # Errors
///
/// When the dialog has gone, or its program doesn't answer.
fn left_as_given(dialog: &impl Boxed, save: &SaveAs, taken: bool) -> Result<Option<Outcome>, CallError> {
    /// How long the dialog has to show the folder. One on a share can take longer.
    const SHOWN_WITHIN: Duration = Duration::from_secs(2);
    /// How long it has to put the name back after that. It was back at once in every try here.
    const BACK_WITHIN: Duration = Duration::from_millis(250);
    let (Some(name), Some(folder)) = (save.path.file_name(), save.path.parent()) else {
        return Ok(None);
    };
    if dialog.name()? != name {
        return Ok(None);
    }
    if dialog.shows(folder) {
        dialog.accept()?;
        return Ok(Some(outcome(dialog, taken, saves_within(taken))));
    }
    match go_to(dialog, folder, SHOWN_WITHIN)? {
        None => {}
        Some(Outcome::Stays) => return Ok(None),
        Some(instead) => return Ok(Some(instead)),
    }
    let is_there = || dialog.window().is_window();
    if !comes_back(name, || dialog.name().ok(), is_there, BACK_WITHIN, ANSWERS_WITHIN) {
        return Ok(None);
    }
    dialog.accept()?;
    let came = outcome(dialog, taken, saves_within(taken));
    if came != Outcome::Stays || dialog.name()? != name || !dialog.shows(folder) {
        return Ok(Some(came));
    }
    // It missed the press, as one that has just gone to a folder can ([`enter_moved`]).
    dialog.accept()?;
    Ok(Some(outcome(dialog, taken, saves_within(taken))))
}

/// Whether a dialog that has just gone to a folder puts `name` back into its box: `within` that time after it first says
/// what is in its box, for which it has `answers` long. It can answer nothing while it still reads the folder.
fn comes_back(
    name: &OsStr,
    mut in_its_box: impl FnMut() -> Option<OsString>,
    is_there: impl Fn() -> bool,
    within: Duration,
    answers: Duration,
) -> bool {
    let since = Instant::now();
    let mut answered = None;
    loop {
        match in_its_box() {
            Some(now) if now == name => return true,
            Some(_) if answered.get_or_insert_with(Instant::now).elapsed() > within => return false,
            None if since.elapsed() > answers || !is_there() => return false,
            _ => std::thread::sleep(LOOK_EVERY),
        }
    }
}

/// What goes into a dialog's name box to save as `save` says: the whole path, in quotes where the dialog is to add
/// nothing to it.
pub(super) fn typed(save: &SaveAs) -> OsString {
    let name = save.path.clone().into_os_string();
    if !save.exactly {
        return name;
    }
    let mut quoted = OsString::from("\"");
    quoted.push(name);
    quoted.push("\"");
    quoted
}

/// Answers the dialog's question whether to replace the file that is there ([`Dialog::replace`]).
///
/// # Errors
///
/// When the dialog has gone, or its program doesn't answer.
pub(super) fn replaces(dialog: &impl Boxed, yes: bool) -> Result<Outcome, CallError> {
    glint_win::com::mta();
    let Some(question) = dialog.question() else {
        return Ok(outcome(dialog, false, SETTLED_WITHIN));
    };
    question.answer(yes)?;
    let since = Instant::now();
    while question.window().is_window() && since.elapsed() < SETTLED_WITHIN {
        std::thread::sleep(LOOK_EVERY);
    }
    Ok(if yes {
        outcome(dialog, false, SETTLED_WITHIN)
    } else {
        Outcome::Stays
    })
}

/// Waits until what the dialog says is heard ([`Dialog::heard_out`]).
pub(super) fn heard_out(dialog: &impl Boxed) -> Outcome {
    while dialog.question().is_some() {
        // A person reads it, so this waits long and needn't be quick.
        std::thread::sleep(Duration::from_millis(50));
    }
    outcome(dialog, false, SETTLED_WITHIN)
}

/// Uses one of the controls that the program put in the dialog ([`Dialog::uses`]).
///
/// # Errors
///
/// When the dialog has gone, or its program doesn't answer.
pub(super) fn used(dialog: &impl Boxed, control: &Use, name: Option<&str>) -> Result<String, CallError> {
    if let Some(name) = name {
        put(dialog, OsStr::new(name))?;
    }
    match control {
        Use::Press(button) => press(*button)?,
        Use::Choose(list, index) => choose(*list, *index)?,
        Use::Write(field, text) => write(*field, OsStr::new(text))?,
    }
    name.map_or_else(|| Ok(String::new()), |name| renamed(dialog, name))
}

impl Dialog for FileDialog {
    fn give(&self, answer: &Answer) -> Result<Outcome, CallError> {
        glint_win::com::mta();
        match answer {
            Answer::Files(files) => open(self, files),
            Answer::Folder(folder) => choose_folder(self, folder),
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
        FileDialog::choose_kind(self, index)?;
        renamed(self, name)
    }

    fn stands(&self) -> Option<Stands> {
        glint_win::com::mta();
        self.window().is_window().then(|| Stands {
            name: into_text(self.name().unwrap_or_default()),
            folder: folder_shown(self),
        })
    }

    fn controls(&self) -> Vec<Group> {
        glint_win::com::mta();
        FileDialog::controls(self).unwrap_or_default()
    }

    fn uses(&self, control: &Use, name: Option<&str>) -> Result<String, CallError> {
        used(self, control, name)
    }

    fn cancel(&self) {
        // It fails only for a dialog that has gone.
        if FileDialog::cancel(self).is_ok() {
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

/// What `text` means, typed into the name box of a dialog that `asks`. The disk says what is there, and it can be a
/// share that takes its time: this runs off the window's thread.
#[must_use]
pub fn read(asks: &Asks<'_>, text: &str) -> Typed {
    asks.read(
        text,
        &|path| fsx::normalize(path).ok(),
        &|path| match std::fs::metadata(path) {
            Ok(there) if there.is_dir() => There::Folder,
            Ok(_) => There::File,
            Err(_) => There::Nothing,
        },
    )
}

/// The first name beside the file at `taken` that is free, as Glint numbers a copy: `report (2).txt`. `None` when there
/// is none, or it has no folder.
#[must_use]
pub fn beside(taken: &Path) -> Option<PathBuf> {
    /// Far more than anyone keeps of one name.
    const MOST: u32 = 10_000;
    let (folder, name) = (taken.parent()?, taken.file_name()?);
    (2..MOST)
        .map(|n| folder.join(numbered(name, NewItem::File, n)))
        .find(|path| std::fs::symlink_metadata(path).is_err())
}

/// The name in the dialog's box once its program had a moment to change it from `name`.
///
/// # Errors
///
/// When the dialog has gone, or its program doesn't answer.
pub(super) fn renamed(dialog: &impl Boxed, name: &str) -> Result<String, CallError> {
    let since = Instant::now();
    loop {
        let now = into_text(dialog.name()?);
        if now != name || since.elapsed() > RENAMED_WITHIN {
            return Ok(now);
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

/// Types `name` into the dialog's box and presses its button. `taken` says that a file of that name is there, so the
/// dialog may ask whether to replace it. It is taken to stay when nothing is seen of it `within` that time.
///
/// # Errors
///
/// When the dialog has gone, or its program doesn't answer.
pub(super) fn enter(dialog: &impl Boxed, name: &OsStr, taken: bool, within: Duration) -> Result<Outcome, CallError> {
    dialog.set_name(name)?;
    dialog.accept()?;
    Ok(outcome(dialog, taken, within))
}

/// Gives the dialog the files to open.
///
/// # Errors
///
/// When the dialog has gone, or its program doesn't answer.
fn open(dialog: &FileDialog, files: &[PathBuf]) -> Result<Outcome, CallError> {
    if files.len() > MOST_BY_PATH
        && let Some(folder) = files.first().and_then(|file| file.parent())
        && files.iter().all(|file| file.parent() == Some(folder))
        && go_to(dialog, folder, GOES_WITHIN)?.is_none()
    {
        let names: Vec<PathBuf> = files
            .iter()
            .filter_map(|file| file.file_name())
            .map(PathBuf::from)
            .collect();
        let names = written(&names);
        let came = enter(dialog, &names, false, SETTLED_WITHIN)?;
        if came != Outcome::Stays || dialog.name()? != names {
            return Ok(came);
        }
        if shows(dialog, folder) {
            // It missed the press ([`enter_moved`]).
            dialog.accept()?;
            return Ok(outcome(dialog, false, SETTLED_WITHIN));
        }
        // Taken to a folder from one inside it, a dialog selects that one a moment later. A press that comes after that
        // opens it, and the names stay in the box, where they mean nothing. The whole paths do from any folder.
    }
    enter(dialog, &written(files), false, ANSWERS_WITHIN)
}

/// [`enter`] in a folder that the dialog was taken to. A dialog that misses the press leaves the name in its box, as
/// one that takes it doesn't: it is pressed once more then.
///
/// # Errors
///
/// When the dialog has gone, or its program doesn't answer.
fn enter_moved(dialog: &FileDialog, name: &OsStr) -> Result<Outcome, CallError> {
    let came = enter(dialog, name, false, SETTLED_WITHIN)?;
    if came != Outcome::Stays || dialog.name()? != name {
        return Ok(came);
    }
    dialog.accept()?;
    Ok(outcome(dialog, false, SETTLED_WITHIN))
}

/// Gives a folder dialog its answer. It goes to the folder first: with no name in its box, the one it shows is its
/// answer.
///
/// # Errors
///
/// When the dialog has gone, or its program doesn't answer.
fn choose_folder(dialog: &FileDialog, folder: &Path) -> Result<Outcome, CallError> {
    match go_to(dialog, folder, GOES_WITHIN)? {
        None => enter_moved(dialog, OsStr::new("")),
        Some(instead) => Ok(instead),
    }
}

/// Takes the dialog to `folder`. `None` once it shows it, else what came instead: [`Outcome::Stays`] for one that
/// doesn't show it `within` that long.
///
/// # Errors
///
/// When the dialog has gone, or its program doesn't answer.
fn go_to(dialog: &impl Boxed, folder: &Path, within: Duration) -> Result<Option<Outcome>, CallError> {
    if dialog.shows(folder) {
        return Ok(None);
    }
    dialog.set_name(folder.as_os_str())?;
    dialog.accept()?;
    let since = Instant::now();
    loop {
        if dialog.shows(folder) {
            // Its address says the folder a moment before it takes a press in it, and it can answer nothing while it reads
            // the folder.
            std::thread::sleep(MOVED_SETTLES);
            while dialog.name().is_err() && dialog.window().is_window() && since.elapsed() < within {
                std::thread::sleep(LOOK_EVERY);
            }
            return Ok(None);
        }
        if let Some(instead) = now(dialog, false) {
            return Ok(Some(instead));
        }
        if since.elapsed() > within {
            return Ok(Some(Outcome::Stays));
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

/// Waits for what the dialog does once its button was pressed, which it does `within` that time or not at all.
pub(super) fn outcome(dialog: &impl Boxed, taken: bool, within: Duration) -> Outcome {
    let since = Instant::now();
    loop {
        if let Some(outcome) = now(dialog, taken) {
            return outcome;
        }
        // A box that is there and not seen yet comes for certain, too.
        let comes = || taken || dialog.question().is_some();
        let waited = since.elapsed();
        if waited > ASKS_WITHIN || (waited > within && !comes()) {
            return Outcome::Stays;
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

/// What the dialog does now. `None` while nothing is to be seen of it.
pub(super) fn now(dialog: &impl Boxed, taken: bool) -> Option<Outcome> {
    // One that has its answer goes from the screen first, and its window after that.
    if !dialog.window().is_visible() {
        return Some(Outcome::Closed);
    }
    let question = dialog.question()?;
    came_up(
        || question.is_shown(),
        // Hidden before it is seen, it never shows.
        || taken && question.is_yes_or_no() && question.window().set_faded(true).is_ok(),
    )
}

/// What a box in front of the dialog is, by whether it `is_shown` and `asks` to replace a file. `None` while it is still
/// being made.
///
/// Whether it is shown is looked at first: its buttons are there a moment before that, so one that is shown has them all.
/// Looked at after them, a question that came up in between would be taken for something the dialog says.
fn came_up(is_shown: impl FnOnce() -> bool, asks: impl FnOnce() -> bool) -> Option<Outcome> {
    let is_shown = is_shown();
    if asks() {
        return Some(Outcome::Replaces);
    }
    is_shown.then_some(Outcome::Says)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_question_that_comes_up_between_two_looks_is_no_message() {
        let is_there = Cell::new(false);
        // It comes up right after the look at its buttons.
        let look = || came_up(|| is_there.get(), || is_there.replace(true));
        assert_eq!(look(), None);
        assert_eq!(look(), Some(Outcome::Replaces));
        assert_eq!(came_up(|| true, || false), Some(Outcome::Says));
    }

    #[test]
    fn a_dialog_that_still_reads_a_folder_has_time_to_put_its_name_back() {
        const WITHIN: Duration = Duration::from_millis(40);
        let looked = Cell::new(0);
        let comes = |answers: Duration, is_there: bool, in_its_box: &dyn Fn(u32) -> Option<&'static str>| {
            looked.set(0);
            let look = || {
                looked.set(looked.get() + 1);
                in_its_box(looked.get()).map(OsString::from)
            };
            comes_back(OsStr::new("report"), look, || is_there, WITHIN, answers)
        };
        let long = Duration::from_secs(20);
        // It says nothing for longer than the name may take, then that its box is empty, then the name.
        let late = |look: u32| (look > 30).then_some(if look < 33 { "" } else { "report" });
        assert!(comes(long, true, &late));
        assert_eq!(looked.get(), 33);
        // Another name stays another name, and one that never answers or has gone is given up on.
        assert!(!comes(long, true, &|_| Some("another")));
        assert!(!comes(WITHIN, true, &|_| None));
        assert!(!comes(long, false, &|_| None));
        assert_eq!(looked.get(), 1);
    }
}
