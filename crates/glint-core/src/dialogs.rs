//! Jumping a file dialog to a folder: any app's Open or Save As dialog, put in the folder Glint shows
//! (Ctrl+Alt+G or Ctrl+G with the dialog in front), or in a folder chosen in quick search (summoned over the
//! dialog: Enter on a folder). It's done as you'd do it by hand: the folder typed in the dialog's file
//! name box and Enter pressed, then the name that was there put back.
//!
//! The keys are Glint's only while a file dialog is in front, and the Glint window used last answers them, with its
//! own folder: every Glint (a second window is a second Glint.exe) hears which window comes to the front
//! ([`listen`]) and holds the keys while a file dialog is, when it's its turn (`Keys`). Ctrl+G is also Listary's
//! Quick Switch key, which takes the dialog to File Explorer's folder: a Glint holds it only when its window was used
//! after every File Explorer window, and leaves it to Listary otherwise.

use glint_win::CallError;
use glint_win::dialogs::{file_name_box, is_dialog_box, is_file_dialog};
use glint_win::hotkey::Hotkey;
use glint_win::message::{self, ThreadMessage, ThreadTimer};
use glint_win::process::image_path;
use glint_win::window::{self, FrontHook, Hwnd, each_top_level};
use std::cell::{Cell, RefCell};
use std::ffi::{OsStr, OsString};
use std::ops::ControlFlow;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;
use windows::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL};

/// The folder this Glint's window shows, as its page last said. Process-wide, as each Glint.exe has one window.
static FOLDER: Mutex<String> = Mutex::new(String::new());
/// The file dialog that was in front when quick search was summoned. Process-wide, as quick search notes it on one
/// thread and jumps it from another.
static DIALOG: Mutex<Option<Hwnd>> = Mutex::new(None);

/// The keys an app that builds on this chose in place of Glint's. Process-wide, as the thread that holds them is.
static CHOICE: Mutex<Choice> = Mutex::new(Choice::Glints);

/// A key with the modifiers held for it, by Windows' numbers.
type Stroke = (u32, u32);

/// Listary's Quick Switch key, Ctrl+G.
const CTRL_G: Stroke = (MOD_CONTROL.0, 0x47);
const CTRL_ALT_G: Stroke = (MOD_CONTROL.0 | MOD_ALT.0, 0x47);

/// Which keys take a dialog to the folder shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    /// Ctrl+Alt+G, and Ctrl+G where that leaves Listary its own.
    Glints,
    /// These, and Ctrl+Alt+G beside them where it says so.
    These(Stroke, bool),
    None,
}

/// Has `keys` (the modifiers and the key, by Windows' numbers) take the dialog in front to the folder shown, whatever else
/// was in front before, and Ctrl+Alt+G too with `ctrl_alt_g`. Without any, no keys do.
pub fn choose_keys(keys: Option<(u32, u32)>, ctrl_alt_g: bool) {
    let choice = keys.map_or(Choice::None, |keys| Choice::These(keys, ctrl_alt_g));
    *CHOICE.lock().unwrap_or_else(PoisonError::into_inner) = choice;
}

/// How often a dialog box in front is looked at again until it shows a file dialog's parts (about 200 ms after it came
/// to the front, here)…
const LOOK_AGAIN: Duration = Duration::from_millis(100);
/// …and for how many looks: 5 s.
const LOOKS: u32 = 50;

/// GPUI's window class. Every GPUI app's windows have it (Zed's too): the program tells Glint's.
const GPUI_WINDOW: &str = "Zed::Window";

thread_local! {
    /// The keys held: `dialog-hotkey`'s, the thread that holds them and hears which window is in front.
    static HELD: RefCell<Held> = const { RefCell::new(Held { ctrl_alt_g: None, quick: None }) };
    /// The dialog box in front that doesn't show a file dialog's parts yet, looked at again for a while.
    static LOOKING: Cell<Option<Looking>> = const { Cell::new(None) };
}

/// A dialog box in front that may be a file dialog not laid out yet: it comes to the front before its file name box
/// shows.
struct Looking {
    /// Its window.
    dialog: Hwnd,
    /// How many more looks it gets.
    left: u32,
    /// Makes the looks come; they end with it.
    _timer: ThreadTimer,
}

/// A window above the file dialog that has a say in which Glint holds the keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Above {
    /// This Glint's window.
    Mine,
    /// Another Glint's window.
    Glint,
    /// A File Explorer window.
    Explorer,
}

/// The keys a Glint holds while a file dialog is in front.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Keys {
    ctrl_alt_g: bool,
    /// Listary's Quick Switch key too, or the ones chosen.
    quick: Option<Stroke>,
}

impl Keys {
    const NONE: Self = Self {
        ctrl_alt_g: false,
        quick: None,
    };

    /// The keys this Glint holds, from the windows above the dialog that have a say, the highest (the one used last)
    /// first: Ctrl+Alt+G when its window is the Glint window used last, or when no Glint window is shown (its own is
    /// in the tray); Ctrl+G when its window was used after every File Explorer window too. Keys that were chosen are
    /// held where Ctrl+Alt+G would be.
    fn above(choice: Choice, windows: impl IntoIterator<Item = Above>) -> Self {
        let mut windows = windows.into_iter().peekable();
        let used_last = windows.peek() == Some(&Above::Mine);
        let last_glint = windows.find(|window| *window != Above::Explorer);
        let turn = last_glint != Some(Above::Glint);
        match choice {
            Choice::Glints => Self {
                ctrl_alt_g: turn,
                quick: used_last.then_some(CTRL_G),
            },
            Choice::These(keys, ctrl_alt_g) if turn => Self {
                ctrl_alt_g: ctrl_alt_g || keys == CTRL_ALT_G,
                quick: Some(keys).filter(|keys| *keys != CTRL_ALT_G),
            },
            Choice::These(..) | Choice::None => Self::NONE,
        }
    }
}

/// The keys held, each until it is dropped.
struct Held {
    ctrl_alt_g: Option<(Stroke, Hotkey)>,
    quick: Option<(Stroke, Hotkey)>,
}

impl Held {
    /// Holds the keys `wanted` has and these haven't, and lets go of those these have and `wanted` hasn't. A key
    /// another app holds can't be had.
    fn hold(&mut self, wanted: Keys) {
        hold_key(&mut self.ctrl_alt_g, wanted.ctrl_alt_g.then_some(CTRL_ALT_G));
        hold_key(&mut self.quick, wanted.quick);
    }
}

/// Holds the key `wanted` in `key`, or lets go of the one there.
fn hold_key(key: &mut Option<(Stroke, Hotkey)>, wanted: Option<Stroke>) {
    if key.as_ref().map(|(stroke, _)| *stroke) != wanted {
        // The one before first, or Windows would still know it.
        *key = None;
        *key = wanted.and_then(|(modifiers, code)| {
            let held = Hotkey::register(modifiers, code).ok()?;
            Some(((modifiers, code), held))
        });
    }
}

/// Why a file dialog couldn't be put in a folder.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// No control for the file name was found in the dialog.
    #[error("That dialog has no file name box")]
    NoNameBox,
    /// The dialog couldn't be sent Enter.
    #[error(transparent)]
    Windows(#[from] CallError),
}

/// The page tells which folder its tab shows (on every navigation).
pub fn report_folder(path: String) {
    *FOLDER.lock().unwrap_or_else(PoisonError::into_inner) = path;
}

/// The folder a dialog goes to, once the page has said one.
fn folder() -> Option<String> {
    let folder = FOLDER.lock().unwrap_or_else(PoisonError::into_inner);
    (!folder.is_empty()).then(|| folder.clone())
}

/// This program's file name (`Glint.exe`), which tells another Glint's windows from other GPUI apps'.
pub(crate) fn program() -> &'static OsStr {
    // Read once, as the program's name doesn't change while it runs.
    static NAME: OnceLock<OsString> = OnceLock::new();
    NAME.get_or_init(|| {
        std::env::current_exe()
            .ok()
            .and_then(|path| Some(path.file_name()?.to_owned()))
            .unwrap_or_default()
    })
}

/// The windows above `dialog` that have a say in which Glint holds the keys, the highest first: the shown ones of a
/// Glint, this one or another, and of File Explorer. It stops at the first Glint window: the ones below change
/// nothing.
fn above(dialog: Hwnd) -> Vec<Above> {
    let me = std::process::id();
    let mut found = Vec::new();
    each_top_level(|window| {
        if window == dialog {
            return ControlFlow::Continue(());
        }
        match kind(window, me, program()) {
            Some(Above::Explorer) => found.push(Above::Explorer),
            Some(glint) => {
                found.push(glint);
                return ControlFlow::Break(());
            }
            None => {}
        }
        ControlFlow::Continue(())
    });
    found
}

/// What `window` is to the keys: a shown window of this Glint, of another (a GPUI window whose program has this
/// one's name) or of File Explorer; `None` for any other.
fn kind(window: Hwnd, me: u32, program: &OsStr) -> Option<Above> {
    if !window.is_visible() {
        return None;
    }
    match window.class_name().to_str()? {
        "CabinetWClass" | "ExploreWClass" => Some(Above::Explorer),
        GPUI_WINDOW => {
            let owner = window.process_id();
            if owner == me {
                Some(Above::Mine)
            } else {
                program_name(owner)
                    .filter(|name| name.eq_ignore_ascii_case(program))
                    .map(|_| Above::Glint)
            }
        }
        _ => None,
    }
}

/// The file name of process `pid`'s program, when Windows lets it be read.
pub(crate) fn program_name(pid: u32) -> Option<OsString> {
    Some(image_path(pid)?.file_name()?.to_owned())
}

/// Puts `dialog` in `folder`, then gives its file name box back what it held.
///
/// # Errors
///
/// When the dialog has no file name box, or Windows doesn't take the keystrokes posted to it.
fn jump(dialog: Hwnd, folder: &str) -> Result<(), Error> {
    let name_box = file_name_box(dialog).ok_or(Error::NoNameBox)?;
    let kept = name_box.text();
    dialog.bring_to_front();
    name_box.set_text(OsStr::new(folder));
    message::post_enter(name_box)?;
    // Once the dialog has moved there, the name typed before (a Save As's) is back.
    crate::named_thread("dialog-name", move || {
        std::thread::sleep(Duration::from_millis(250));
        name_box.set_text(&kept);
    });
    Ok(())
}

/// Quick search is being summoned: the file dialog in front, if one is, is remembered for it.
pub fn note_dialog() {
    *DIALOG.lock().unwrap_or_else(PoisonError::into_inner) =
        window::foreground().filter(|&front| is_file_dialog(front));
}

/// Whether quick search was summoned over a file dialog (which a folder chosen in it then goes to).
pub fn quick_dialog() -> bool {
    DIALOG.lock().unwrap_or_else(PoisonError::into_inner).is_some()
}

/// Puts the file dialog quick search was summoned over in `folder`; false when there was none.
///
/// # Errors
///
/// Any error from putting the dialog in `folder`.
pub fn quick_jump(folder: &str) -> Result<bool, Error> {
    let Some(dialog) = DIALOG.lock().unwrap_or_else(PoisonError::into_inner).take() else {
        return Ok(false);
    };
    if !is_file_dialog(dialog) {
        return Ok(false);
    }
    jump(dialog, folder)?;
    Ok(true)
}

/// Ctrl+Alt+G and Ctrl+G, on a thread of its own. It hears which window comes to the front and holds the keys while a
/// file dialog is, when it's this Glint's turn (`Keys`); a press puts the dialog in the folder this Glint shows.
/// When Windows won't say which window comes to the front, it holds Ctrl+Alt+G all along, and a press without a
/// dialog in front does nothing. Another app may hold a key: then this Glint doesn't have it, and quick search still
/// jumps dialogs. What it hears goes to [`crate::file_dialog`] too, for Glint's own dialog in place of Windows'.
pub fn listen() {
    crate::named_thread("dialog-hotkey", || {
        let hook = FrontHook::new(|front| {
            crate::file_dialog::noticed(front);
            follow(Some(front));
        });
        match hook {
            Some(_) => follow(window::foreground()),
            None => HELD.with(|held| {
                let on = *CHOICE.lock().unwrap_or_else(PoisonError::into_inner) != Choice::None;
                held.borrow_mut().hold(Keys {
                    ctrl_alt_g: on,
                    quick: None,
                });
            }),
        }
        message::run_with(|message| match message {
            ThreadMessage::Hotkey => pressed(hook.is_some()),
            ThreadMessage::Timer => follow(window::foreground()),
            ThreadMessage::Other => {}
        });
    });
}

/// Another window came to the front, or the one in front is looked at again: the keys are held while a file dialog
/// is, when it's this Glint's turn and its page has said a folder, and let go of otherwise. A dialog box comes to the
/// front before it's laid out: one that doesn't show a file dialog's parts yet is looked at again for a while.
fn follow(front: Option<Hwnd>) {
    let dialog = front.filter(|&front| is_file_dialog(front));
    let wanted = match dialog {
        Some(dialog) if folder().is_some() => {
            let choice = *CHOICE.lock().unwrap_or_else(PoisonError::into_inner);
            Keys::above(choice, above(dialog))
        }
        _ => Keys::NONE,
    };
    HELD.with(|held| held.borrow_mut().hold(wanted));
    LOOKING.with(|looking| {
        let was = looking.take();
        let Some(front) = front.filter(|&front| dialog.is_none() && is_dialog_box(front)) else {
            return;
        };
        looking.set(match was {
            Some(same) if same.dialog == front => same.left.checked_sub(1).map(|left| Looking { left, ..same }),
            _ => ThreadTimer::start(LOOK_AGAIN).ok().map(|timer| Looking {
                dialog: front,
                left: LOOKS,
                _timer: timer,
            }),
        });
    });
}

/// A key was pressed: the file dialog in front goes to the folder this Glint shows. When there's none in front (it
/// went before this thread heard), the keys are let go of now, as hearing it would.
fn pressed(following: bool) {
    let front = window::foreground();
    match (folder(), front.filter(|&front| is_file_dialog(front))) {
        (Some(folder), Some(dialog)) => {
            // Off this thread: a dialog whose app hangs mustn't keep the keys held after it has gone.
            crate::named_thread("dialog-jump", move || {
                let _ = jump(dialog, &folder);
            });
        }
        _ if following => follow(front),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::Above::{Explorer, Glint, Mine};
    use super::{Above, CTRL_ALT_G, CTRL_G, Choice, Keys};

    /// Ctrl+Alt+G's and Ctrl+G's answers for the windows above the dialog, the highest first.
    fn keys(windows: &[Above]) -> (bool, bool) {
        let keys = Keys::above(Choice::Glints, windows.iter().copied());
        (keys.ctrl_alt_g, keys.quick == Some(CTRL_G))
    }

    #[test]
    fn the_glint_used_after_file_explorer_holds_both_keys() {
        assert_eq!(keys(&[Mine]), (true, true));
        assert_eq!(keys(&[Mine, Explorer, Glint]), (true, true));
    }

    #[test]
    fn ctrl_g_is_left_to_listary_when_file_explorer_was_used_after_glint() {
        assert_eq!(keys(&[Explorer, Mine]), (true, false));
        assert_eq!(keys(&[Explorer, Explorer, Mine]), (true, false));
    }

    #[test]
    fn another_glint_used_later_answers_instead() {
        assert_eq!(keys(&[Glint, Mine]), (false, false));
        assert_eq!(keys(&[Explorer, Glint, Mine]), (false, false));
    }

    #[test]
    fn a_glint_in_the_tray_holds_ctrl_alt_g_alone_while_no_glint_window_is_shown() {
        assert_eq!(keys(&[]), (true, false));
        assert_eq!(keys(&[Explorer]), (true, false));
    }

    #[test]
    fn keys_that_were_chosen_go_with_the_glint_whose_turn_it_is() {
        const CTRL_SHIFT_J: super::Stroke = (6, 0x4A);
        let held = |choice, windows: &[Above]| {
            let keys = Keys::above(choice, windows.iter().copied());
            (keys.ctrl_alt_g, keys.quick)
        };
        let chosen = Choice::These(CTRL_SHIFT_J, false);
        for turn in [&[][..], &[Mine], &[Explorer, Mine], &[Explorer]] {
            assert_eq!(held(chosen, turn), (false, Some(CTRL_SHIFT_J)), "{turn:?}");
        }
        assert_eq!(held(Choice::These(CTRL_G, true), &[Mine]), (true, Some(CTRL_G)));
        assert_eq!(held(chosen, &[Glint, Mine]), (false, None), "another one answers");
        assert_eq!(
            held(Choice::These(CTRL_ALT_G, false), &[Mine]),
            (true, None),
            "a key can be had once"
        );
        assert_eq!(held(Choice::None, &[Mine]), (false, None), "switched off");
    }

    #[test]
    fn a_process_program_is_read_by_its_id() {
        let name = super::program_name(std::process::id()).expect("this test's own program");
        assert!(
            name.eq_ignore_ascii_case(super::program()),
            "{} vs {}",
            name.display(),
            super::program().display()
        );
    }

    #[test]
    fn a_program_named_with_an_unpaired_surrogate_is_read_whole() {
        use std::process::{Command, Stdio};
        let dir = std::env::temp_dir().join(format!("glint-dialogs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let name = crate::testing::name_with("c", 0xD800, "md.exe");
        let system = std::path::PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot is set"));
        std::fs::copy(system.join(r"System32\cmd.exe"), dir.join(&name)).unwrap();
        // It waits for commands on its input, which stays open until it is killed.
        let mut command = Command::new(dir.join(&name));
        command
            .args(["/d", "/k"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        crate::proc::no_window(&mut command);
        let mut child = command.spawn().unwrap();
        let found = super::program_name(child.id());
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(found, Some(name));
    }
}
