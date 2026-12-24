//! A key with what is held down beside it, written as GPUI does: "ctrl-shift-a".

use glint_kit::kit::prelude::*;
use gpui_kit::KeybindingKeystroke;
use std::cell::RefCell;
use std::rc::Rc;

/// Why a key can't be chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// It is no key, or only one that is held down beside others.
    NoKey,
    /// It types something, or moves in the list and in boxes.
    Types,
    /// Windows keeps it for itself.
    Windows,
    /// It does this, and that can't be changed.
    Stays(&'static str),
}

/// What keys are called that don't stand for a sign.
const NAMED: &[&str] = &[
    "enter",
    "space",
    "escape",
    "tab",
    "backspace",
    "delete",
    "insert",
    "home",
    "end",
    "pageup",
    "pagedown",
    "left",
    "right",
    "up",
    "down",
    "menu",
];

/// These do something in the list without anything held beside them, or with Shift, and nothing else.
const IN_THE_LIST: &[&str] = &["enter", "space", "backspace", "delete", "insert", "menu"];

/// Windows', in every program.
const OF_WINDOWS: &[&str] = &[
    "alt-f4",
    "alt-tab",
    "alt-shift-tab",
    "alt-escape",
    "alt-shift-escape",
    "alt-space",
    "ctrl-escape",
    "ctrl-shift-escape",
    "ctrl-alt-delete",
    "ctrl-alt-tab",
];

/// The parts of a combination.
#[derive(Clone, Copy, Default)]
#[expect(clippy::struct_excessive_bools, reason = "each is a key of its own")]
struct Held {
    ctrl: bool,
    alt: bool,
    shift: bool,
    win: bool,
}

fn written(held: Held, key: &str) -> String {
    let part = |on: bool, word: &'static str| if on { word } else { "" };
    let key = key.to_lowercase();
    [
        part(held.ctrl, "ctrl-"),
        part(held.alt, "alt-"),
        part(held.shift, "shift-"),
        part(held.win, "cmd-"),
        &key,
    ]
    .concat()
}

/// `keys` with what is held in one order, and None where that is no key at all.
#[must_use]
pub fn combination(keys: &str) -> Option<String> {
    let (held, key) = parts(keys);
    let one_sign = key.chars().count() == 1 && !key.chars().any(|sign| sign.is_whitespace() || sign.is_control());
    let known = one_sign || is_function_key(key) || NAMED.contains(&key.to_lowercase().as_str());
    known.then(|| pressed(written(held, key)))
}

/// A key that was pressed.
#[must_use]
pub fn of_event(stroke: &Keystroke) -> Option<String> {
    let held = Held {
        ctrl: stroke.modifiers.control,
        alt: stroke.modifiers.alt,
        shift: stroke.modifiers.shift,
        win: stroke.modifiers.platform,
    };
    combination(&written(held, &stroke.key))
}

/// Finds the key of the keyboard that a sign is on, as GPUI does when it binds keys.
pub(crate) type Keyboard = Rc<dyn Fn(Keystroke) -> KeybindingKeystroke>;

thread_local! {
    static KEYBOARD: RefCell<Option<Keyboard>> = const { RefCell::new(None) };
}

/// Goes by `keyboard` from now on.
pub(crate) fn set_keyboard(keyboard: Option<Keyboard>) {
    KEYBOARD.set(keyboard);
}

/// `keys` by the key that is pressed for it and Shift. "ctrl-!" is "ctrl-shift-1" where the exclamation mark is over the
/// one: Windows tells of the sign, and one key would otherwise have two names.
fn pressed(keys: String) -> String {
    KEYBOARD.with_borrow(|keyboard| {
        let Some(keyboard) = keyboard else { return keys };
        let (held, key) = parts(&keys);
        let stroke = Keystroke {
            modifiers: Modifiers {
                control: held.ctrl,
                alt: held.alt,
                shift: held.shift,
                platform: held.win,
                ..Modifiers::default()
            },
            key: key.to_owned(),
            key_char: None,
        };
        let bound = keyboard(stroke);
        let held = Held {
            shift: bound.modifiers().shift,
            ..held
        };
        written(held, bound.key())
    })
}

/// What is held, and the key. The minus is a key too: "ctrl--".
fn parts(keys: &str) -> (Held, &str) {
    let (mut held, mut rest) = (Held::default(), keys);
    while let Some((word, after)) = rest.split_once('-').filter(|(_, after)| !after.is_empty()) {
        match word.to_ascii_lowercase().as_str() {
            "ctrl" => held.ctrl = true,
            "alt" => held.alt = true,
            "shift" => held.shift = true,
            "cmd" | "win" | "super" => held.win = true,
            _ => break,
        }
        rest = after;
    }
    (held, rest)
}

fn is_function_key(key: &str) -> bool {
    let number = key
        .strip_prefix(['f', 'F'])
        .and_then(|number| number.parse::<u8>().ok());
    number.is_some_and(|number| (1..=24).contains(&number))
}

/// Whether a command can have `keys`, a [`combination`].
///
/// # Errors
///
/// Why it can't.
pub fn check(keys: &str) -> Result<(), Refused> {
    let (held, key) = parts(keys);
    if held.win || OF_WINDOWS.contains(&keys) {
        return Err(Refused::Windows);
    }
    let usable = match key {
        // Out of something, and on to the next part of the window.
        "escape" => false,
        "tab" => held.ctrl,
        _ => held.ctrl || held.alt || is_function_key(key) || IN_THE_LIST.contains(&key),
    };
    if usable { Ok(()) } else { Err(Refused::Types) }
}

/// Whether a box hands `keys` on when it can do nothing more with them: Backspace at the start of a name, and Enter. What
/// the list has on them then happens while someone types a name.
pub(super) fn is_handed_on(keys: &str) -> bool {
    matches!(keys, "enter" | "shift-enter" | "backspace" | "shift-backspace")
}

/// Whether `keys` mean something else in a box, so that they can only be a command's in the list.
pub(super) fn only_in_the_list(keys: &str) -> bool {
    let (held, key) = parts(keys);
    let edits = held.ctrl
        && !held.alt
        && matches!(
            key,
            "a" | "c" | "x" | "v" | "z" | "y" | "left" | "right" | "backspace" | "delete" | "home" | "end" | "insert"
        );
    edits || !(held.ctrl || held.alt || is_function_key(key))
}
