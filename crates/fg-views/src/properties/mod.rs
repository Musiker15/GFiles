//! The properties window, as Files has it (`Views/Properties/`): its pages at the start, the page shown beside them, and
//! Save and Cancel under it. What it shows is read and written by `fg-properties`, never on the UI thread.

mod compatibility;
mod customize;
mod details;
mod drive;
mod general;
mod hashes;
mod library;
pub(crate) mod parts;
mod readers;
mod security;
mod shortcut;
mod signatures;
mod streams;
mod window;

pub(crate) use details::title_of;
#[cfg(test)]
pub(crate) use security::{Basic, Doubts, Edited, access_name, doubts};
pub use window::PropertiesWindow;

use fg_properties::{Compatibility, Layers, Sid, SignedIn};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// What the window asks of the app it is part of.
pub trait Host {
    /// Renames the item at `path`, so that Undo takes it back. Answers with where it is then, or why it couldn't be.
    fn rename(&self, path: &Path, name: &str, cx: &mut App) -> Task<Result<PathBuf, String>>;
    /// Something about these items was changed, but their names.
    fn changed(&self, paths: &[PathBuf], cx: &mut App);
    /// Shows Windows' own properties of the item at `path`.
    fn windows_dialog(&self, path: &Path, window: &mut Window, cx: &mut App);
    /// Shows the item at `path` in its folder, in the main window.
    fn reveal(&self, path: &Path, cx: &mut App);
    /// Gives the drive with this `root` the label `label`.
    fn set_label(&self, root: &Path, label: &str, cx: &mut App) -> Task<io::Result<()>>;
    /// Shows Windows' window that formats the drive `letter`, over `window`. Done once that is closed.
    fn format(&self, letter: char, window: &mut Window, cx: &mut App) -> Task<()>;
    /// Shows the certificate of the signature at `place` of the file at `path` in Windows' window, over `window`.
    fn show_certificate(&self, path: &Path, place: SignedIn, window: &mut Window, cx: &mut App);
    /// Shows the stream `name` of the file at `path`, as text.
    fn open_stream(&self, path: &Path, name: &OsStr, cx: &mut App);
    /// Has the user pick an account in Windows' window, over `window`. None where they pick none.
    fn pick_account(&self, window: &mut Window, cx: &mut App) -> Task<io::Result<Option<Sid>>>;
    /// Gives the item at `path` to `owner`. Where only an administrator may, Windows asks for one over `window`; a no is
    /// `ERROR_CANCELLED`.
    fn set_owner(&self, path: &Path, owner: &Sid, window: &mut Window, cx: &mut App) -> Task<io::Result<()>>;
    /// Has the user pick a folder. `None` where they don't.
    fn pick_folder(&self, window: &mut Window, cx: &mut App) -> Task<Option<PathBuf>>;
    /// How Windows runs the program at `program`.
    fn compatibility(&self, program: &Path, cx: &mut App) -> Task<io::Result<Compatibility>>;
    /// Has the program at `program` run as `layers` say.
    fn set_layers(&self, program: &Path, layers: &Layers, cx: &mut App) -> Task<io::Result<()>>;
    /// Has the program at `program` run as `layers` say, for all users, where it ran as `before` says. Where only an
    /// administrator may, Windows asks for one over `window`; a no is `ERROR_CANCELLED`.
    fn set_layers_for_everyone(
        &self,
        program: &Path,
        before: &Layers,
        layers: &Layers,
        window: &mut Window,
        cx: &mut App,
    ) -> Task<io::Result<()>>;
    /// Starts Windows' search for settings with which the program at `program` runs.
    fn troubleshoot(&self, program: &Path, cx: &mut App);
    /// Shows Windows' page that makes room on the drives.
    fn clean_up(&self, cx: &mut App);
}

/// Something that couldn't be saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// What was to be changed.
    pub what: SharedString,
    /// Why it wasn't.
    pub reason: SharedString,
}

/// How saving went: what couldn't be.
pub(crate) type Saved = Result<(), Vec<Failure>>;

/// Why Windows wouldn't, to be read by people.
pub(crate) fn reason(error: &io::Error) -> SharedString {
    if error.kind() == io::ErrorKind::NotFound {
        return t!("It isn't there any more");
    }
    let said = glint_kit::i18n::os_reason(error);
    said.unwrap_or_else(|| error.to_string()).into()
}

/// What is asked before something is saved.
pub(crate) struct Asks {
    /// What it is about, for the title of the question.
    pub(super) about: SharedString,
    /// What may come of it.
    pub(super) says: SharedString,
}

/// A page of the window.
pub(crate) trait PageView: Render + Sized {
    /// Whether there is something to save.
    fn is_changed(&self, cx: &App) -> bool;

    /// Saves it. What was saved is no change any more, whatever became of the rest.
    fn save(&mut self, cx: &mut Context<Self>) -> Task<Saved>;

    /// Whether something of it is still to be written to the items after [`save`](Self::save), which what protects them
    /// would keep from being tried again.
    fn is_unwritten(&self, cx: &App) -> bool {
        self.is_changed(cx)
    }

    /// The pages are about to be saved, which writes to the items: what others may have changed is looked for now,
    /// before this window's own writing looks the same.
    fn before_saving(&mut self, _cx: &mut Context<Self>) -> Task<()> {
        Task::ready(())
    }

    /// Saves what protects the items from being written to, once all pages are saved.
    fn protect(&mut self, _cx: &mut Context<Self>) -> Task<Saved> {
        Task::ready(Ok(()))
    }

    /// What is to be asked before what was changed here is saved.
    fn question(&self, _cx: &App) -> Option<Asks> {
        None
    }

    /// Whether it is writing on its own, without [`save`](Self::save). The window stays until that is done.
    fn is_writing(&self) -> bool {
        false
    }

    /// Whether a page that lies below this one is shown, which a way back leads out of.
    fn is_below(&self) -> bool {
        false
    }

    /// Shows this page itself again. Nothing that was changed is lost.
    fn back(&mut self, _cx: &mut Context<Self>) {}

    /// The items were written to and the window stays: what was read of them may be another now.
    fn written(&mut self, _cx: &mut Context<Self>) {}

    /// Whether the last save failed by what may have passed since, such as another app that had the file open. Then it is
    /// asked whether to try again.
    fn may_try_again(&self) -> bool {
        false
    }

    /// The items the window is about have these paths now.
    fn moved(&mut self, _to: &[PathBuf], _cx: &mut Context<Self>) {}
}

/// A [`PageView`] of any type.
pub(crate) trait AnyPage {
    fn view(&self) -> AnyView;
    fn is_changed(&self, cx: &App) -> bool;
    fn save(&self, cx: &mut App) -> Task<Saved>;
    fn is_unwritten(&self, cx: &App) -> bool;
    fn before_saving(&self, cx: &mut App) -> Task<()>;
    fn protect(&self, cx: &mut App) -> Task<Saved>;
    fn question(&self, cx: &App) -> Option<Asks>;
    fn is_writing(&self, cx: &App) -> bool;
    fn is_below(&self, cx: &App) -> bool;
    fn back(&self, cx: &mut App);
    fn written(&self, cx: &mut App);
    fn may_try_again(&self, cx: &App) -> bool;
    fn moved(&self, to: &[PathBuf], cx: &mut App);
}

impl<P: PageView> AnyPage for Entity<P> {
    fn view(&self) -> AnyView {
        self.clone().into()
    }

    fn is_changed(&self, cx: &App) -> bool {
        self.read(cx).is_changed(cx)
    }

    fn save(&self, cx: &mut App) -> Task<Saved> {
        self.update(cx, P::save)
    }

    fn is_unwritten(&self, cx: &App) -> bool {
        self.read(cx).is_unwritten(cx)
    }

    fn before_saving(&self, cx: &mut App) -> Task<()> {
        self.update(cx, P::before_saving)
    }

    fn protect(&self, cx: &mut App) -> Task<Saved> {
        self.update(cx, P::protect)
    }

    fn question(&self, cx: &App) -> Option<Asks> {
        self.read(cx).question(cx)
    }

    fn is_writing(&self, cx: &App) -> bool {
        self.read(cx).is_writing()
    }

    fn is_below(&self, cx: &App) -> bool {
        self.read(cx).is_below()
    }

    fn back(&self, cx: &mut App) {
        self.update(cx, P::back);
    }

    fn written(&self, cx: &mut App) {
        self.update(cx, P::written);
    }

    fn may_try_again(&self, cx: &App) -> bool {
        self.read(cx).may_try_again()
    }

    fn moved(&self, to: &[PathBuf], cx: &mut App) {
        self.update(cx, |page, cx| page.moved(to, cx));
    }
}

/// What waits for the windows that are saving.
type After = Box<dyn FnOnce(&mut App)>;

/// The windows that are saving now.
#[derive(Default)]
struct Saves {
    running: usize,
    then: Vec<After>,
}

impl Global for Saves {}

/// Whether a properties window is writing what was changed in it.
#[must_use]
pub fn saving(cx: &App) -> bool {
    cx.try_global::<Saves>().is_some_and(|saves| saves.running > 0)
}

/// Runs `then` once nothing is being saved: at once, where nothing is.
pub fn when_saved(cx: &mut App, then: impl FnOnce(&mut App) + 'static) {
    if cx.default_global::<Saves>().running == 0 {
        then(cx);
    } else {
        cx.global_mut::<Saves>().then.push(Box::new(then));
    }
}

/// A window begins to save.
fn save_begins(cx: &mut App) {
    cx.default_global::<Saves>().running += 1;
}

/// It is done.
fn save_ended(cx: &mut App) {
    let saves = cx.default_global::<Saves>();
    saves.running = saves.running.saturating_sub(1);
    if saves.running == 0 {
        for then in std::mem::take(&mut saves.then) {
            then(cx);
        }
    }
}

/// The host, as the pages hold it.
pub(crate) type SharedHost = Rc<dyn Host>;
