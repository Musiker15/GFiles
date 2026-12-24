//! The keys someone changed in Files (`ActionsV2`), as GFiles writes them, and which command of Files is which one here.

use crate::toolbar::{Stands, ToolItem, Toolbar};
use serde_json::Value;
use std::collections::BTreeMap;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, MAPVK_VK_TO_CHAR, MapVirtualKeyW, ToUnicodeEx, VK_CONTROL, VK_MENU,
};

/// What Files calls a command that is another one here: it tells apart what the same key or button does, or where a menu
/// was.
pub const ALSO: &[(&str, &str)] = &[
    ("CopyPath", "CopyItemPath"),
    ("CopyPathWithQuotes", "CopyItemPathWithQuotes"),
    ("OpenParentFolder", "OpenFileLocation"),
    ("OpenInNewPane", "OpenInOtherPane"),
    ("ToggleDetailsPane", "ToggleInfoPane"),
    ("TogglePreviewPane", "ToggleInfoPane"),
    ("UnpinFolderFromSidebar", "PinFolderToSidebar"),
    ("ArrangePanesVertically", "SplitPaneVertically"),
    ("ArrangePanesHorizontally", "SplitPaneHorizontally"),
];

/// What GFiles can do with a command or a key of Files'.
#[derive(Clone, Copy)]
pub struct Takes<'a> {
    /// Whether there is a command of this name.
    pub command: &'a dyn Fn(&str) -> bool,
    /// Whether a command can have this key.
    pub key: &'a dyn Fn(&str) -> bool,
    /// The keys a command has as long as nobody changes them.
    pub first: &'a dyn Fn(&str) -> Vec<String>,
}

fn here(code: &str) -> &str {
    ALSO.iter()
        .find(|(theirs, _)| *theirs == code)
        .map_or(code, |(_, own)| own)
}

/// The keys in `value`, by command, and whether all of them came along. A command with an empty key alone has none.
pub(crate) fn read_keys(value: &Value, takes: Takes<'_>) -> (BTreeMap<String, Vec<String>>, bool) {
    let mut keys: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut whole = true;
    let word = |item: &Value, key: &str| item.get(key).and_then(Value::as_str).map(String::from);
    let items: Vec<(String, String)> = value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| Some((word(item, "CommandCode")?, word(item, "KeyBinding").unwrap_or_default())))
        .collect();
    for (theirs, binding) in &items {
        let code = here(theirs);
        if !(takes.command)(code) {
            whole = false;
            continue;
        }
        // Two commands of Files are one here. The one that nobody touched there keeps its keys, beside the new one of
        // the other.
        let alone = theirs == code || items.iter().any(|(other, _)| other == code);
        let before = || if alone { Vec::new() } else { (takes.first)(code) };
        if binding.is_empty() {
            if alone {
                keys.entry(code.to_owned()).or_default();
            }
            continue;
        }
        // Without a key that can come along the command keeps those it has here.
        match key_of(binding, character).filter(|key| (takes.key)(key)) {
            Some(key) => {
                let its = keys.entry(code.to_owned()).or_insert_with(before);
                if !its.contains(&key) {
                    its.push(key);
                }
            }
            None => whole = false,
        }
    }
    (keys, whole)
}

/// `toolbar` with the commands as they are called here, and whether all of it came along.
pub(crate) fn toolbar_here(toolbar: Toolbar, takes: Takes<'_>) -> (Toolbar, bool) {
    let mut whole = true;
    let mut one = |item: ToolItem| {
        let stands = match &item.stands {
            Stands::Line => Stands::Line,
            Stands::Command(code) => Stands::Command(here(code).to_owned()),
            // A menu of programs, and one of tags: here each is one command that opens something.
            Stands::Group(name) if name == "OpenWith" => Stands::Command("OpenItemWithApplicationPicker".into()),
            Stands::Group(name) if name == "EditTags" => Stands::Command("EditTags".into()),
            Stands::Group(name) => Stands::Group(name.clone()),
        };
        let known = match &stands {
            Stands::Line => true,
            Stands::Command(code) => (takes.command)(code),
            Stands::Group(name) => matches!(name.as_str(), "NewItem" | "Extract" | "SetAs"),
        };
        whole &= known;
        known.then_some(ToolItem { stands, ..item })
    };
    let toolbar = toolbar
        .into_iter()
        .map(|(occasion, items)| (occasion, items.into_iter().filter_map(&mut one).collect()))
        .collect();
    (toolbar, whole)
}

/// "Ctrl+Shift+Number1" as "ctrl-shift-1" (`HotKey.cs`, `Keys.cs`). A key named by its number on the keyboard is what
/// `character` says it types there.
fn key_of(binding: &str, character: impl Fn(u32) -> Option<char>) -> Option<String> {
    let mut held = [false; 4];
    let mut key = None;
    for part in binding.split('+').map(str::trim) {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" => held[0] = true,
            "alt" | "menu" => held[1] = true,
            "shift" => held[2] = true,
            "win" => held[3] = true,
            _ if key.is_none() => key = Some(name_of(part, &character)?),
            _ => return None,
        }
    }
    let held: String = held
        .into_iter()
        .zip(["ctrl-", "alt-", "shift-", "cmd-"])
        .filter_map(|(on, word)| on.then_some(word))
        .collect();
    key.map(|key| [held, key].concat())
}

fn name_of(key: &str, character: impl Fn(u32) -> Option<char>) -> Option<String> {
    let small = key.to_ascii_lowercase();
    let named = match small.as_str() {
        "back" => "backspace",
        "application" => "menu",
        "enter" | "space" | "escape" | "tab" | "insert" | "delete" | "left" | "right" | "up" | "down" | "home"
        | "end" | "pageup" | "pagedown" => &small,
        "add" => "+",
        "subtract" => "-",
        "multiply" => "*",
        "divide" => "/",
        _ => "",
    };
    if !named.is_empty() {
        return Some(named.to_owned());
    }
    let digit = small.strip_prefix("number").or_else(|| small.strip_prefix("pad"));
    if let Some(digit) = digit.filter(|digit| digit.len() == 1 && digit.as_bytes()[0].is_ascii_digit()) {
        return Some(digit.to_owned());
    }
    let function = small.strip_prefix('f').and_then(|number| number.parse::<u8>().ok());
    if function.is_some_and(|number| (1..=24).contains(&number)) || (small.len() == 1 && small.is_ascii()) {
        return small.chars().all(|sign| sign.is_ascii_alphanumeric()).then_some(small);
    }
    let code = match small.as_str() {
        "oem1" => 186,
        "oemplus" => 187,
        "oemcomma" => 188,
        "oemminus" => 189,
        "oemperiod" => 190,
        "oem2" => 191,
        "oem3" => 192,
        "oem4" => 219,
        "oem5" => 220,
        "oem6" => 221,
        "oem7" => 222,
        "oem8" => 223,
        "oem102" => 226,
        _ => return None,
    };
    character(code).map(|sign| sign.to_lowercase().to_string())
}

/// What the key with this number types on the keyboard Windows is set to.
fn character(code: u32) -> Option<char> {
    // SAFETY: numbers only.
    let sign = unsafe { MapVirtualKeyW(code, MAPVK_VK_TO_CHAR) };
    // The highest bit says that it waits for another key, as the one for accents does.
    char::from_u32(sign & 0xFFFF).filter(|sign| !sign.is_control())
}

/// Whether the key with this number types something with Alt Gr, on the keyboard Windows is set to. Windows can't tell that
/// from Ctrl and Alt.
#[must_use]
pub fn types_with_alt_gr(code: u32) -> bool {
    /// Leaves the keyboard's state as it is.
    const LEAVE_STATE: u32 = 4;
    let mut held = [0u8; 256];
    held[usize::from(VK_CONTROL.0)] = 0x80;
    held[usize::from(VK_MENU.0)] = 0x80;
    let mut typed = [0u16; 8];
    // SAFETY: the arrays are locals of the sizes Windows asks for, and the rest are numbers.
    let signs = unsafe {
        let layout = GetKeyboardLayout(0);
        ToUnicodeEx(code, 0, &held, &mut typed, LEAVE_STATE, Some(layout))
    };
    // Below zero it waits for another key, as the one for accents does.
    signs != 0 && !char::from_u32(typed[0].into()).is_some_and(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::toolbar::read_toolbar;
    use serde_json::json;

    #[test]
    fn a_sign_of_alt_gr_is_known() {
        let typed: String = (b'0'..=b'Z')
            .filter(|code| types_with_alt_gr(u32::from(*code)))
            .map(char::from)
            .collect();
        // SAFETY: numbers only.
        let language = unsafe { GetKeyboardLayout(0) }.0 as usize & 0xFFFF;
        match language {
            0x0407 => assert_eq!(typed, "023789EMQ", "German"),
            0x0409 => assert_eq!(typed, "", "English"),
            _ => {}
        }
    }

    fn german(code: u32) -> Option<char> {
        match code {
            192 => Some('Ö'),
            188 => Some(','),
            _ => None,
        }
    }

    #[test]
    fn a_key_is_written_as_here() {
        for (files, own) in [
            ("Ctrl+Shift+Number1", Some("ctrl-shift-1")),
            ("Alt+Ctrl+T", Some("ctrl-alt-t")),
            ("F2", Some("f2")),
            ("Delete", Some("delete")),
            ("Shift+Back", Some("shift-backspace")),
            ("Ctrl+OemComma", Some("ctrl-,")),
            ("Ctrl+Oem3", Some("ctrl-ö")),
            ("Ctrl+Add", Some("ctrl-+")),
            ("Ctrl+Subtract", Some("ctrl--")),
            ("Win+Pad7", Some("cmd-7")),
            ("Ctrl+Oem8", None),
            ("Mouse4", None),
            ("Ctrl", None),
            ("Ctrl+A+B", None),
            ("Ctrl+F25", None),
            ("Ctrl+ö", None),
            ("Ctrl+Number12", None),
            ("", None),
        ] {
            assert_eq!(key_of(files, german).as_deref(), own, "{files:?}");
        }
    }

    const TAKES: Takes<'_> = Takes {
        command: &|code| matches!(code, "CutItem" | "CopyItemPath" | "EditTags"),
        key: &|key| key != "ctrl-1",
        first: &|code| {
            if code == "CopyItemPath" {
                vec!["ctrl-shift-c".into()]
            } else {
                Vec::new()
            }
        },
    };

    #[test]
    fn keys_come_by_command_and_what_doesnt_is_told() {
        let of = |all: &[(&str, &str)]| {
            let all = all
                .iter()
                .map(|(code, key)| json!({ "CommandCode": code, "KeyBinding": key }));
            read_keys(&all.collect(), TAKES)
        };
        let (keys, whole) = of(&[
            ("CutItem", "Ctrl+X"),
            ("CopyPath", "F8"),
            ("CutItem", "F9"),
            ("CutItem", "F9"),
        ]);
        let wanted = [
            ("CutItem", vec!["ctrl-x", "f9"]),
            ("CopyItemPath", vec!["ctrl-shift-c", "f8"]),
        ];
        let wanted = wanted.map(|(code, keys)| (code.to_owned(), keys.into_iter().map(String::from).collect()));
        assert_eq!((keys, whole), (BTreeMap::from(wanted), true));
        let (keys, whole) = of(&[("CutItem", "")]);
        assert_eq!((keys.get("CutItem"), whole), (Some(&Vec::new()), true), "it has none");
        for left in [("Later", "F8"), ("CutItem", "Ctrl+Number1"), ("CutItem", "Mouse5")] {
            let (keys, whole) = of(&[left]);
            assert!(!whole && keys.is_empty(), "{left:?}: it keeps what it has");
        }
        assert_eq!(read_keys(&json!(7), TAKES), (BTreeMap::new(), true));
    }

    #[test]
    fn the_toolbar_comes_with_the_commands_there_are() {
        let theirs = read_toolbar(&json!({ "AlwaysVisible": [
            { "CommandGroup": "EditTags" }, { "CommandGroup": "NewItem" }, { "CommandCode": "Separator" },
            { "CommandCode": "CopyPath", "ShowLabel": true },
        ]}));
        let (own, whole) = toolbar_here(theirs.unwrap(), TAKES);
        let stands: Vec<_> = own["AlwaysVisible"]
            .iter()
            .map(|item| (item.stands.clone(), item.label))
            .collect();
        assert!(whole);
        assert_eq!(
            stands,
            [
                (Stands::Command("EditTags".into()), false),
                (Stands::Group("NewItem".into()), false),
                (Stands::Line, false),
                (Stands::Command("CopyItemPath".into()), true),
            ]
        );
        let theirs = read_toolbar(&json!({ "AlwaysVisible": [{ "CommandCode": "Later" }] }));
        let (own, whole) = toolbar_here(theirs.unwrap(), TAKES);
        assert!(own["AlwaysVisible"].is_empty() && !whole);
    }
}
