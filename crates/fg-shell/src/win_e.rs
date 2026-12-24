//! Win+E while GFiles doesn't run. Newer builds of Windows 11 may start File Explorer without reading whose the key is
//! ([`glint_core::win_e`]), and GFiles itself can only take it while it runs. So that it needn't, a small helper can wait
//! for the key: `GFiles --win-e-helper`, started with Windows. It has no window and does nothing else. It ends by itself
//! once nobody wants it any more.
//!
//! The Microsoft Store's copy has no other way to the key: Windows keeps what a packaged app writes to the registry to
//! itself, so File Explorer never reads there that Win+E is GFiles'. Its helper takes the key on every Windows, and a
//! startup task of the package starts it at sign-in. The value below stays the sign that it is wanted, which only the
//! package's own processes see.

use crate::NAME;
use fg_views::settings::{WinE, WinEChoice};
use glint_core::{packaged, verbs, win_e};
use glint_explorer::platform::{secondary, tray};
use glint_kit::kit::prelude::*;
use glint_views::components::settings::integration::win_e_is_elsewhere;
use glint_win::hotkey::taken::TakenKey;
use glint_win::registry;
use glint_win::sync::NamedMutex;
use glint_win::thread::highest_priority;
use glint_win::window::allow_to_front;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// What starts the helper.
const HELPER: &str = "--win-e-helper";
/// What Windows starts at sign-in, and the helper's name there.
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "GFiles Win+E";
/// The startup task of the Store's package that starts the helper (`crates/fg-app/msix/AppxManifest.xml`).
const TASK: &str = "GFilesWinE";
/// The key, as Windows numbers it.
const E: u16 = b'E' as u16;
/// There is one helper for each sign-in, by this name.
const ONE: &str = r"Local\GFiles.WinE.Helper";
/// The helper of a process id is known by this name with the id after it: installing an update ends it and starts it again.
const EACH: &str = r"Local\GFiles.WinE.Helper.";
/// How often the helper looks whether it is still wanted.
const LOOKS: Duration = Duration::from_secs(4);

/// Whether the command line `args` starts the helper.
pub fn is_helper(args: impl IntoIterator<Item = OsString>) -> bool {
    args.into_iter().eq([HELPER])
}

/// Holds the name while it is the only helper. One that is just ending, switched off and on again at once, is waited for.
fn alone() -> Option<NamedMutex> {
    for _ in 0..12 {
        let one = NamedMutex::create(ONE).ok()?;
        if !one.existed() {
            return Some(one);
        }
        drop(one);
        std::thread::sleep(LOOKS / 8);
    }
    None
}

/// The name of the helper `process`, made here unless it is there already.
fn named(process: u32) -> Option<NamedMutex> {
    NamedMutex::create(&format!("{EACH}{process}")).ok()
}

/// Whether `process` is the helper: it has no window and nothing to lose.
pub(crate) fn is_running_helper(process: u32) -> bool {
    named(process).is_some_and(|name| name.existed())
}

/// Waits for Win+E until the helper isn't wanted any more. A press starts GFiles on the home page. One that runs has taken
/// the key before this one, or gets the start like any other.
pub fn run_helper() {
    let Some(_one) = alone() else { return };
    // It waits for days, and would hold on to the folder all the while.
    crate::leave_the_start_folder();
    let _mine = named(std::process::id());
    let Ok(exe) = std::env::current_exe() else { return };
    if !starts(RUN, &exe) {
        return;
    }
    if packaged() {
        return wait_in_package(exe);
    }
    win_e::listen(opens(exe.clone()));
    while starts(RUN, &exe) && verbs::win_e_opens_here() {
        std::thread::sleep(LOOKS);
    }
}

/// What a press does: it starts `exe` on the home page.
fn opens(exe: PathBuf) -> impl Fn() + Send + Sync + 'static {
    move || {
        let exe = exe.clone();
        // Every key that is typed waits for this to return.
        std::thread::spawn(move || {
            match Command::new(exe).arg("this-pc:").spawn() {
                // The key was pressed here, so only this process may bring a window to the front.
                Ok(started) => allow_to_front(started.id()),
                Err(error) => glint_core::crash::note(format_args!("Win+E couldn't start {NAME}: {error}")),
            }
        });
    }
}

/// The helper of the Store's copy: takes the key itself, as no entry of File Explorer's says whose it is.
fn wait_in_package(exe: PathBuf) {
    // Windows drops a hook that keeps the keys waiting.
    let _ = highest_priority();
    let key = match TakenKey::take(E) {
        Ok(key) => key,
        Err(error) => return glint_core::crash::note(format_args!("Win+E couldn't be taken: {error}")),
    };
    let stopper = key.stopper();
    let ours = exe.clone();
    std::thread::spawn(move || {
        while starts(RUN, &ours) {
            std::thread::sleep(LOOKS);
        }
        // It fails only when nothing listens any more.
        let _ = stopper.stop();
    });
    key.listen(opens(exe));
}

/// The Run value for the copy `exe`.
fn command(exe: &Path) -> String {
    command_in(exe, packaged())
}

/// [`command`] for a copy that is in a package or not. A package's folder has the version in its name, so there the
/// program's name stands alone: the choice stays with an update.
fn command_in(exe: &Path, package: bool) -> String {
    let name = exe.file_name().map(Path::new).filter(|_| package).unwrap_or(exe);
    format!("\"{}\" {HELPER}", name.display())
}

/// Whether Windows starts the helper of the copy `exe`, by the values under `run`.
pub(crate) fn starts(run: &str, exe: &Path) -> bool {
    registry::get_string(run, VALUE).is_some_and(|value| value.eq_ignore_ascii_case(&command(exe)))
}

/// Has Windows start the helper of `exe`, or no longer. The entry of another copy is only written over, never deleted.
///
/// # Errors
///
/// When the registry refuses.
pub(crate) fn keep(run: &str, exe: &Path, on: bool) -> std::io::Result<()> {
    if on {
        registry::set_string(run, VALUE, &command(exe))
    } else if starts(run, exe) {
        registry::delete_value(run, VALUE)
    } else {
        Ok(())
    }
}

/// Takes the helper out, and waits until it has ended: its file is about to be deleted.
///
/// # Errors
///
/// When the registry refuses.
pub(crate) fn remove(exe: &Path) -> std::io::Result<()> {
    let ours = starts(RUN, exe);
    keep(RUN, exe, false)?;
    for _ in 0..20 {
        let runs = NamedMutex::create(ONE).is_ok_and(|one| one.existed());
        if !ours || !runs {
            break;
        }
        std::thread::sleep(LOOKS / 8);
    }
    Ok(())
}

/// Switches the helper of `exe` on or off: its value under `run`, and with `start` the helper itself. One that can't be
/// started isn't on.
///
/// # Errors
///
/// When the registry refuses, or the helper can't be started.
fn switch(run: &str, exe: &Path, on: bool, start: impl FnOnce() -> std::io::Result<()>) -> std::io::Result<()> {
    keep(run, exe, on)?;
    if on && let Err(error) = start() {
        keep(run, exe, false)?;
        return Err(error);
    }
    Ok(())
}

/// Starts the helper of `exe`.
///
/// # Errors
///
/// When Windows refuses.
fn start(exe: &Path) -> std::io::Result<()> {
    Command::new(exe).arg(HELPER).spawn().map(drop)
}

/// Switches the helper of `exe` on or off, and what starts it at sign-in with it.
///
/// # Errors
///
/// When Windows refuses, or its Startup apps have it turned off.
fn choose(exe: &Path, on: bool) -> std::io::Result<()> {
    if !packaged() {
        return switch(RUN, exe, on, || start(exe));
    }
    let task = |on| tray::startup_task(TASK, on).map_err(std::io::Error::other);
    if !on {
        task(false)?;
    }
    switch(RUN, exe, on, || task(true).and_then(|()| start(exe)))
}

/// Whether the helper of `exe` is wanted. In a package that ends once Windows' Startup apps turned its task off.
fn wanted(exe: &Path) -> bool {
    if !starts(RUN, exe) {
        return false;
    }
    if !packaged() || tray::startup_task_is_on(TASK).unwrap_or(false) {
        return true;
    }
    if let Err(error) = keep(RUN, exe, false) {
        glint_core::crash::note(format_args!("the helper for Win+E couldn't be let go: {error}"));
    }
    false
}

/// Says in the settings whether there can be a helper, and does what is chosen there.
pub(crate) fn init(cx: &mut App) {
    if packaged() {
        win_e_is_elsewhere(cx);
    }
    let choose = |on, window: &mut Window, cx: &mut App| {
        let changed = cx.background_spawn(async move { choose(&std::env::current_exe()?, on) });
        window
            .spawn(cx, async move |cx| {
                let done = changed.await;
                cx.update(|window, cx| {
                    if let Err(error) = done {
                        let title = glint_kit::t!("Couldn't change what Win+E opens");
                        window.push_notification(Notification::error(error.to_string()).title(title), cx);
                        return;
                    }
                    cx.update_default_global::<WinE, _>(|now, _| now.on = on);
                    cx.refresh_windows();
                })
                .ok();
            })
            .detach();
    };
    cx.set_global(WinEChoice { choose, look });
    look(cx);
}

/// Reads again whether Win+E is the app's, which decides if there can be a helper, and starts one that should be there:
/// it ended when the key was given back. Only a copy that stays where it is has one, and a test build never: it runs
/// from a folder that is cleared.
fn look(cx: &mut App) {
    if !crate::stays() || secondary::is_secondary() || cfg!(debug_assertions) {
        return;
    }
    cx.spawn(async move |cx| {
        let read = cx.background_spawn(async {
            let offered = packaged() || (win_e::needs_glint_running() && verbs::win_e_opens_here());
            let exe = std::env::current_exe().ok().filter(|exe| wanted(exe));
            // A second one ends by itself.
            if let Some(exe) = exe.as_deref().filter(|_| offered)
                && let Err(error) = start(exe)
            {
                glint_core::crash::note(format_args!("the helper for Win+E couldn't be started: {error}"));
            }
            (offered, exe.is_some())
        });
        let (offered, on) = read.await;
        cx.update(|cx| {
            cx.set_global(WinE {
                offered,
                on,
                only_way: packaged(),
            });
            cx.refresh_windows();
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key of the test's own, gone when it ends.
    struct Own(String);

    impl Own {
        fn new(name: &str) -> Self {
            Self(format!(r"Software\GFilesTests\win-e-{name}-{}", std::process::id()))
        }
    }

    impl Drop for Own {
        fn drop(&mut self) {
            registry::delete_tree(&self.0).ok();
            registry::delete_if_empty(r"Software\GFilesTests").ok();
        }
    }

    #[test]
    fn the_helper_is_started_only_by_its_word_alone() {
        let args = |all: &[&str]| all.iter().map(OsString::from).collect::<Vec<_>>();
        assert!(is_helper(args(&["--win-e-helper"])));
        assert!(!is_helper(args(&[])));
        assert!(!is_helper(args(&["C:\\", "--win-e-helper"])));
        assert!(!is_helper(args(&["--win-e-helper", "C:\\"])));
    }

    #[test]
    fn a_helper_is_known_by_its_process_while_it_runs() {
        // Ids are multiples of four, so this is nobody's.
        let process = u32::MAX - std::process::id();
        assert!(!is_running_helper(process));
        let runs = named(process);
        assert!(is_running_helper(process));
        assert!(!is_running_helper(process - 1));
        drop(runs);
        assert!(!is_running_helper(process));
    }

    #[test]
    fn a_helper_that_does_not_start_is_not_on() {
        let run = Own::new("refused");
        let exe = Path::new(r"C:\Apps\GFiles\GFiles.exe");
        let refused = || Err(std::io::ErrorKind::PermissionDenied.into());
        assert!(switch(&run.0, exe, true, refused).is_err());
        assert!(!starts(&run.0, exe));
        switch(&run.0, exe, true, || Ok(())).unwrap();
        assert!(starts(&run.0, exe));
        switch(&run.0, exe, false, || panic!("nothing starts when it is switched off")).unwrap();
        assert!(!starts(&run.0, exe));
    }

    #[test]
    fn the_choice_stays_when_the_store_brings_a_new_version() {
        let folder = |version: &str| {
            PathBuf::from(format!(
                r"C:\Program Files\WindowsApps\GFiles_{version}_x64__abc\GFiles.exe"
            ))
        };
        let (old, new) = (folder("0.1.0.0"), folder("0.2.0.0"));
        assert_eq!(command_in(&old, true), command_in(&new, true));
        assert_eq!(command_in(&old, true), "\"GFiles.exe\" --win-e-helper");
        assert_eq!(command_in(&old, false), format!("\"{}\" --win-e-helper", old.display()));
    }

    #[test]
    fn another_copys_entry_is_never_deleted() {
        let run = Own::new("copies");
        let (ours, other) = (
            Path::new(r"C:\Apps\GFiles\GFiles.exe"),
            Path::new(r"D:\GFiles\GFiles.exe"),
        );
        keep(&run.0, ours, true).unwrap();
        assert!(starts(&run.0, ours) && starts(&run.0, Path::new(r"c:\apps\gfiles\gfiles.exe")));
        assert!(!starts(&run.0, other));
        keep(&run.0, other, false).unwrap();
        assert!(starts(&run.0, ours));
        keep(&run.0, ours, false).unwrap();
        assert!(!starts(&run.0, ours));
        keep(&run.0, ours, false).unwrap();
    }
}
