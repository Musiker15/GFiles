//! Folders with a password: which are open, and what is done with one. The encryption is `fg-locked`'s. Only the first
//! window's process opens them, as they are locked again when it ends.

pub(crate) mod new;
pub(crate) mod password;
mod protect;
pub(crate) mod unlock;

use crate::actions::explorer;
use crate::file_actions::is_on_disk;
use fg_actions::free_name;
use fg_locked::{Cost, Error, Tree};
use fg_views::locked::{self as sidebar, Ask};
use fg_views::preview_window;
use glint_core::host::async_runtime::spawn_blocking;
use glint_explorer::explorer::{NavOptions, TabId};
use glint_explorer::platform::{file_dialog, secondary};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::format::plural;
use glint_model::location::Location;
use glint_model::paths::into_text;
use glint_views::dialogs::{self, Question};
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// The most that lies in a locked folder: more says that a folder is none.
const MOST_IN_ONE: usize = 16;
/// How long GFiles waits for its own previews to let go of a file.
const LETS_GO: Duration = Duration::from_millis(100);
/// How often it does that.
const TRIES: u32 = 15;

/// A folder that is shown. It is locked when the last one that has this lets go of it.
pub(crate) trait Held: Send + Sync {
    /// Where it is.
    fn place(&self) -> &Path;
    /// How many files programs have open in it.
    fn open_files(&self) -> usize;
    /// What is in it.
    fn tree(&self) -> Arc<Tree>;
}

impl Held for fg_locked::Shown {
    fn place(&self) -> &Path {
        self.place()
    }

    fn open_files(&self) -> usize {
        self.open_files()
    }

    fn tree(&self) -> Arc<Tree> {
        self.tree().clone()
    }
}

/// An open folder.
struct Open {
    /// Where it is, encrypted.
    folder: PathBuf,
    held: Arc<dyn Held>,
}

/// All of them.
struct Locked {
    /// The folder they are shown in.
    home: PathBuf,
    open: Vec<Open>,
    /// The folder whose password is asked for.
    asking: Option<PathBuf>,
}

impl Global for Locked {}

/// The folder that this window can't open, which it says once.
struct Told(PathBuf);

impl Global for Told {}

/// Makes sure that nothing of an open one is kept on the disk, in every window, and gets ready to open some in the first.
pub(crate) fn init(cx: &mut App) {
    let Ok(home) = fg_locked::home() else { return };
    glint_core::fsx::set_locked_folders(&[into_text(&home)]);
    if secondary::is_secondary() || file_dialog::is_one(cx) || !crate::keeps(cx) {
        return;
    }
    begin(home, cx);
    fg_views::closing::count_open(cx, |cx| open_files(cx) > 0);
    cx.on_app_quit(|cx| {
        if cx.has_global::<Locked>() {
            cx.global_mut::<Locked>().open.clear();
        }
        std::future::ready(())
    })
    .detach();
}

/// Has none open yet. They will be shown in `home`.
pub(crate) fn begin(home: PathBuf, cx: &mut App) {
    cx.set_global(Locked {
        home,
        open: Vec::new(),
        asking: None,
    });
}

/// Whether folders can be opened here. Says where, if not.
fn can_here(window: &mut Window, cx: &mut App) -> bool {
    let can = cx.has_global::<Locked>();
    if !can {
        let says = t!("Folders with a password are opened in the first window of GFiles.");
        window.push_notification(Notification::info(says), cx);
    }
    can
}

/// Whether one is open.
pub(crate) fn is_any_open(cx: &App) -> bool {
    cx.try_global::<Locked>().is_some_and(|own| !own.open.is_empty())
}

/// How many files programs have open in all of them.
fn open_files(cx: &App) -> usize {
    cx.try_global::<Locked>()
        .map_or(0, |own| own.open.iter().map(|one| one.held.open_files()).sum())
}

fn is_same(one: &Path, other: &Path) -> bool {
    Location::from_path(one).same(&Location::from_path(other))
}

/// What `folder` is shown by, if it is open.
fn held(folder: &Path, cx: &App) -> Option<Arc<dyn Held>> {
    let own = cx.try_global::<Locked>()?;
    let one = own.open.iter().find(|one| is_same(&one.folder, folder))?;
    Some(one.held.clone())
}

/// What `folder` is called.
fn name_of(folder: &Path) -> String {
    into_text(folder.file_name().unwrap_or(folder.as_os_str()))
}

/// Tells the sidebar which are open.
fn show(cx: &mut App) {
    let own = cx.global::<Locked>();
    let open = own.open.iter().map(|one| sidebar::Open {
        folder: one.folder.clone(),
        name: name_of(&one.folder),
        place: Location::from_path(one.held.place()),
    });
    let open = open.collect();
    sidebar::show(open, cx);
}

/// The active tab and its folder, when that is a locked one as it is on the disk.
fn shown_locked(cx: &App) -> Option<(TabId, PathBuf)> {
    let explorer = glint_explorer::explorer::explorer(cx).read(cx);
    let tab = explorer.active_tab()?;
    if !is_on_disk(tab) || tab.rows.count() > MOST_IN_ONE {
        return None;
    }
    // Its group can be closed.
    let all = tab.rows.all();
    let is_header = all.iter().any(|entry| !entry.dir && fg_locked::is_header(&entry.name));
    is_header.then(|| (tab.id, tab.location.to_path_buf()))
}

/// Shows what is in the locked folder of the active tab, and asks for its password first unless it is open.
pub(crate) fn look(window: &mut Window, cx: &mut App) {
    let Some((tab, folder)) = shown_locked(cx) else { return };
    let Some(own) = cx.try_global::<Locked>() else {
        if cx.try_global::<Told>().is_none_or(|told| told.0 != folder) {
            cx.set_global(Told(folder));
            can_here(window, cx);
        }
        return;
    };
    if own.asking.is_some() {
        return;
    }
    if let Some(held) = held(&folder, cx) {
        return enter(held.place(), Some(tab), cx);
    }
    cx.global_mut::<Locked>().asking = Some(folder.clone());
    unlock::show(folder, tab, window, cx);
}

/// Shows `place` in `tab`, in the place of the locked folder there: Back leads to where someone came from.
fn enter(place: &Path, tab: Option<TabId>, cx: &mut App) {
    let options = NavOptions {
        no_history: tab.is_some(),
        tab,
        ..NavOptions::default()
    };
    explorer(cx, |e, cx| e.navigate(Location::from_path(place), options, cx));
}

/// Opens `folder` with what `tree` makes, off this thread. Where it is shown then.
fn open(
    folder: PathBuf,
    tree: impl FnOnce() -> Result<Tree, Error> + Send + 'static,
    cx: &mut App,
) -> Task<Result<PathBuf, Error>> {
    let Some(home) = cx.try_global::<Locked>().map(|own| own.home.clone()) else {
        return Task::ready(Err(Error::Stopped));
    };
    let name = name_of(&folder);
    let working = spawn_blocking(move || {
        let tree = tree()?;
        std::fs::create_dir_all(&home)?;
        let place = free_name(&home, OsStr::new(&name), "");
        start(tree, &name, &place)
    });
    cx.spawn(async move |cx| {
        let held = working
            .await
            .unwrap_or_else(|error| Err(Error::Io(io::Error::other(error))))?;
        let place = held.place().to_path_buf();
        cx.update(|cx| {
            cx.global_mut::<Locked>().open.push(Open { folder, held });
            show(cx);
        });
        Ok(place)
    })
}

/// Shows `tree` at `place`.
///
/// # Errors
///
/// As [`fg_locked::Shown::start`].
#[cfg(not(test))]
fn start(tree: Tree, name: &str, place: &Path) -> Result<Arc<dyn Held>, Error> {
    Ok(Arc::new(fg_locked::Shown::start(tree, name, place)?))
}

/// What the sidebar and the commands ask for.
pub(crate) fn asked(ask: &Ask, window: &mut Window, cx: &mut App) {
    match ask {
        Ask::Lock(folder) => lock(folder, window, cx),
        Ask::Password(folder) => {
            password::show(folder.clone(), window, cx);
        }
        Ask::Unprotect(folder) => protect::ask_to_undo(folder.clone(), window, cx),
    }
}

/// Asks for the password of a new one in `folder`.
pub(crate) fn ask_for_new(folder: PathBuf, window: &mut Window, cx: &mut App) {
    if can_here(window, cx) {
        new::show(new::What::New(folder), window, cx);
    }
}

/// Asks for a password for what is in `folder`.
pub(crate) fn ask_to_protect(folder: PathBuf, window: &mut Window, cx: &mut App) {
    if !can_here(window, cx) {
        return;
    }
    let is_locked = fg_locked::is_locked(&folder);
    if is_locked || glint_core::fsx::in_locked_folder(&folder) {
        let says = t!("“{name}” has a password already.", name = name_of(&folder));
        window.push_notification(Notification::info(says), cx);
        return;
    }
    new::show(new::What::Copy(folder), window, cx);
}

/// Locks every open folder.
pub(crate) fn lock_all(window: &mut Window, cx: &mut App) {
    let Some(own) = cx.try_global::<Locked>() else { return };
    let folders: Vec<PathBuf> = own.open.iter().map(|one| one.folder.clone()).collect();
    for folder in folders {
        lock(&folder, window, cx);
    }
}

/// Locks `folder`. Someone is asked first where a program has a file of it open.
fn lock(folder: &Path, window: &mut Window, cx: &mut App) {
    let locking = close(folder.to_path_buf(), false, cx);
    let folder = folder.to_path_buf();
    window
        .spawn(cx, async move |cx| {
            let left = locking.await;
            cx.update(|window, cx| match left {
                Ok(()) => {}
                Err(Stays::InUse(files)) => {
                    let message = t!(
                        "Programs still have {files} of “{name}” open. What isn't saved there is lost when you lock it now.",
                        files = plural(files, "file"),
                        name = name_of(&folder)
                    );
                    dialogs::confirm(
                        window,
                        cx,
                        t!("Lock the folder?"),
                        message,
                        t!("Lock anyway"),
                        Question::Danger,
                        move |_, cx| close(folder.clone(), true, cx).detach(),
                    );
                }
                Err(Stays::Copied) => {
                    let says = t!("“{name}” is still being copied.", name = name_of(&folder));
                    window.push_notification(Notification::info(says), cx);
                }
            })
            .ok();
        })
        .detach();
}

/// Why a folder is still open.
enum Stays {
    /// Programs have this many files of it open.
    InUse(usize),
    /// GFiles copies it.
    Copied,
}

/// Locks `folder`, and waits for that. Unless it is `sure`, not while a program has a file of it open.
fn close(folder: PathBuf, sure: bool, cx: &mut App) -> Task<Result<(), Stays>> {
    cx.spawn(async move |cx| {
        let Some(open) = cx.update(|cx| held(&folder, cx)) else {
            return Ok(());
        };
        // The tabs there go first: a preview has a file open too.
        let place = into_text(open.place());
        cx.update(|cx| {
            explorer(cx, |e, cx| e.leave_place(&place, cx));
            preview_window::leave(&place, cx);
        });
        // A comment that was being typed in one is written now.
        cx.background_executor().timer(LETS_GO).await;
        let mut files = open.open_files();
        for _ in 0..TRIES {
            if sure || files == 0 {
                break;
            }
            cx.background_executor().timer(LETS_GO).await;
            files = open.open_files();
        }
        if files > 0 && !sure {
            return Err(Stays::InUse(files));
        }
        // One is this, the other is the list's.
        if Arc::strong_count(&open) > 2 {
            return Err(Stays::Copied);
        }
        cx.update(|cx| {
            cx.global_mut::<Locked>()
                .open
                .retain(|one| !is_same(&one.folder, &folder));
            show(cx);
        });
        // It waits for what programs are doing there.
        let _ = spawn_blocking(move || drop(open)).await;
        cx.update(|cx| explorer(cx, |e, cx| e.refresh_drives(cx).detach()));
        Ok(())
    })
}

/// Whether `WinFsp` isn't there.
#[cfg(not(test))]
fn lacks_winfsp() -> bool {
    !fg_remote::winfsp::is_installed()
}

/// How slow each guess of a password is made.
#[cfg(not(test))]
fn cost() -> Cost {
    Cost::default()
}

#[cfg(test)]
use on_a_test_pc::start;
#[cfg(test)]
pub(crate) use on_a_test_pc::{LACKS_WINFSP, cost, lacks_winfsp};

/// `error` as someone is told it.
fn words(error: &Error) -> SharedString {
    match error {
        Error::NoWinFsp => t!("WinFsp isn't installed."),
        Error::Driver(code) => t!(
            "WinFsp can't show the folder ({code}). Restarting Windows helps after WinFsp was installed.",
            code = format!("0x{code:08X}")
        ),
        Error::WrongPassword => t!("That is neither the password nor the recovery key."),
        Error::WrongKey => t!("That is the recovery key of another folder."),
        Error::Damaged => t!("The file with the folder's key is damaged, and its copy too."),
        Error::Newer => t!("A newer GFiles made this folder. Update this one to open it."),
        Error::Differs(file) => t!("“{name}” isn't the same after writing it.", name = file),
        Error::Name(name) => t!("This name is too long for a protected folder: {name}", name = name),
        Error::PlaceTaken(place) => t!("There is something in {folder} already.", folder = place),
        Error::InUse => t!("GFiles is working with this folder already, perhaps in another window."),
        Error::NoMemory => {
            t!("There isn't enough free memory to try the password. Close other programs and try again.")
        }
        Error::Stopped => t!("Stopped"),
        Error::Io(error) => error.to_string().into(),
    }
}

/// Says that what is called `title` didn't work.
fn failed(title: SharedString, error: &Error, window: &mut Window, cx: &mut App) {
    window.push_notification(Notification::error(words(error)).title(title), cx);
}

/// A box for a password.
fn secret_box(window: &mut Window, cx: &mut App) -> Entity<InputState> {
    password_box("", window, cx)
}

/// What Windows says is needed to open one, for the card that installs it.
fn why_winfsp() -> SharedString {
    t!("WinFsp lets Windows show the open folder. It is a driver, so Windows asks for an administrator.")
}

/// A PC for the tests, which has no `WinFsp`: an open folder is an ordinary one.
#[cfg(test)]
mod on_a_test_pc {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    pub(crate) static LACKS_WINFSP: AtomicBool = AtomicBool::new(false);

    pub(crate) fn lacks_winfsp() -> bool {
        LACKS_WINFSP.load(Ordering::SeqCst)
    }

    pub(crate) fn cost() -> Cost {
        Cost {
            memory: 64,
            passes: 1,
            lanes: 1,
        }
    }

    struct Plain {
        tree: Arc<Tree>,
        place: PathBuf,
        _only: fg_locked::Only,
    }

    impl Held for Plain {
        fn place(&self) -> &Path {
            &self.place
        }

        /// Each file whose name says so is open.
        fn open_files(&self) -> usize {
            std::fs::read_dir(&self.place).map_or(0, |all| {
                all.flatten()
                    .filter(|entry| entry.file_name().as_encoded_bytes().starts_with(b"open"))
                    .count()
            })
        }

        fn tree(&self) -> Arc<Tree> {
            self.tree.clone()
        }
    }

    impl Drop for Plain {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.place);
        }
    }

    /// # Errors
    ///
    /// When the folder can't be made, or something else has the locked one.
    pub(crate) fn start(tree: Tree, _: &str, place: &Path) -> Result<Arc<dyn Held>, Error> {
        let only = tree.only_here()?;
        std::fs::create_dir(place)?;
        Ok(Arc::new(Plain {
            tree: Arc::new(tree),
            place: place.into(),
            _only: only,
        }))
    }
}
