use super::*;
use glint_kit::actions as glint;
use glint_kit::testing;
use glint_model::english;
use gpui_kit::KeybindingKeystroke;
use std::collections::HashSet;

macro_rules! bind {
    ($keys:literal, $context:literal, $action:expr, $what:literal) => {
        Binding {
            keys: $keys,
            context: $context,
            action: || Box::new($action),
            what: english!($what),
        }
    };
}

static FILES: &[Binding] = &[
    bind!("ctrl-shift-4", "Workspace", glint::GridView, "Grid"),
    bind!("delete", "FileList", glint::Delete, "Delete"),
    bind!("ctrl-d", "FileList", glint::Delete, "Delete"),
];

static COMMANDS: &[commands::Command] = &[
    commands::Command {
        code: "LayoutGrid",
        what: english!("Grid"),
        sign: IconName::LayoutGrid,
        action: || Box::new(glint::GridView),
    },
    commands::Command {
        code: "DeleteItem",
        what: english!("Delete"),
        sign: IconName::Trash,
        action: || Box::new(glint::Delete),
    },
    // Without a key.
    commands::Command {
        code: "FitColumns",
        what: english!("Fit all columns"),
        sign: IconName::Trash,
        action: || Box::new(glint::FitColumns),
    },
];

/// Until it goes, the keys are the process's.
struct Set(#[expect(dead_code, reason = "held")] std::sync::MutexGuard<'static, ()>);

fn set() -> Set {
    let guard = testing::lock();
    commands::offer(COMMANDS);
    init(FILES);
    Set(guard)
}

impl Drop for Set {
    fn drop(&mut self) {
        commands::offer(&[]);
        init(&[]);
    }
}

fn chosen(all: &[(&str, &[&str])]) -> Chosen {
    all.iter()
        .map(|(id, keys)| ((*id).to_owned(), keys.iter().map(|keys| (*keys).to_owned()).collect()))
        .collect()
}

fn keys(id: &str, chosen: &Chosen) -> Vec<String> {
    keys_of(id, chosen)
}

/// What each key does, where that can be changed.
fn all_keys(chosen: &Chosen) -> Vec<(String, &'static str)> {
    let all = table(chosen);
    let here = all
        .iter()
        .filter(|binding| matches!(binding.context, ANYWHERE | IN_THE_LIST));
    here.map(|binding| (same(binding.keys), id_of(&*(binding.action)())))
        .collect()
}

#[test]
fn a_combination_is_written_in_one_way() {
    for (given, wanted) in [
        ("shift-ctrl-A", Some("ctrl-shift-a")),
        ("ctrl--", Some("ctrl--")),
        ("ctrl-shift--", Some("ctrl-shift--")),
        ("-", Some("-")),
        ("F12", Some("f12")),
        ("ctrl-ö", Some("ctrl-ö")),
        ("win-e", Some("cmd-e")),
        ("f25", None),
        ("ctrl-", None),
        ("ctrl", None),
        ("", None),
        ("ctrl-shift", None),
        ("ctrl-k ctrl-s", None),
        ("nonsense", None),
        ("ctrl-nonsense", None),
    ] {
        assert_eq!(combination(given).as_deref(), wanted, "{given:?}");
    }
}

#[test]
fn what_types_moves_or_is_windows_is_no_key_for_a_command() {
    for keys in [
        "ctrl-a",
        "alt-shift-x",
        "f1",
        "shift-f3",
        "enter",
        "shift-delete",
        "space",
        "ctrl-tab",
        "alt-left",
    ] {
        assert_eq!(check(keys), Ok(()), "{keys}");
    }
    for keys in [
        "a",
        "shift-a",
        "1",
        "escape",
        "ctrl-escape",
        "shift-tab",
        "tab",
        "left",
        "shift-down",
        "home",
    ] {
        assert!(check(keys).is_err(), "{keys}");
    }
    for keys in ["alt-f4", "cmd-e", "ctrl-alt-delete", "alt-space"] {
        assert_eq!(check(keys), Err(Refused::Windows), "{keys}");
    }
}

#[test]
fn without_a_choice_the_keys_are_the_first_ones() {
    let _set = set();
    let was: Vec<_> = actions::bindings().map(|b| (b.keys, b.context)).collect();
    let now: Vec<_> = table(&Chosen::new()).iter().map(|b| (b.keys, b.context)).collect();
    assert_eq!(now, was);
    assert_eq!(keys("DeleteItem", &Chosen::new()), ["delete", "ctrl-d"]);
    assert_eq!(keys("FitColumns", &Chosen::new()), [""; 0]);
    assert!(lines(&Chosen::new()).iter().all(|line| !line.changed));
}

#[test]
fn a_key_given_to_another_command_leaves_the_first() {
    let _set = set();
    let mut now = Chosen::new();
    give("shift-ctrl-4", "FitColumns", &mut now).unwrap();
    assert_eq!(
        now,
        chosen(&[("FitColumns", &["ctrl-shift-4"]), ("LayoutGrid", &["ctrl-shift-2"])])
    );
    assert_eq!(keys("FitColumns", &now), ["ctrl-shift-4"]);
    assert_eq!(
        keys("LayoutGrid", &now),
        ["ctrl-shift-2"],
        "Glint's own second one stays"
    );
    let holder = holder("ctrl-shift-4", &now).unwrap();
    assert_eq!((holder.id.as_str(), holder.stays), ("FitColumns", false));
    // And back.
    give("ctrl-shift-4", "LayoutGrid", &mut now).unwrap();
    assert_eq!(now, Chosen::new(), "nothing is left to keep");
}

#[test]
fn a_command_can_be_without_a_key() {
    let _set = set();
    let mut now = Chosen::new();
    take("ctrl-d", "DeleteItem", &mut now);
    take("delete", "DeleteItem", &mut now);
    assert_eq!(now, chosen(&[("DeleteItem", &[])]));
    assert_eq!(keys("DeleteItem", &now), [""; 0]);
    assert_eq!(holder("delete", &now), None);
    reset("DeleteItem", &mut now);
    assert_eq!(keys("DeleteItem", &now), ["delete", "ctrl-d"]);
}

#[test]
fn keys_that_belong_together_stay() {
    let _set = set();
    let mut now = Chosen::new();
    let refused = give("ctrl-3", "FitColumns", &mut now);
    assert_eq!(refused, Err(Refused::Stays("Go to a tab")));
    assert!(now.is_empty());
    assert!(!lines(&now).iter().any(|line| line.id == "glint::GoToTab"));
}

#[test]
fn what_makes_no_sense_in_the_file_changes_nothing_else() {
    let _set = set();
    let odd = chosen(&[
        (
            "FitColumns",
            &["ctrl-3", "a", "nonsense", "alt-f4", "ctrl-alt-y", "alt-ctrl-Y"],
        ),
        ("LayoutGrid", &["ctrl-alt-y", "ctrl-alt-g"]),
        ("NoSuchCommand", &["ctrl-k"]),
        ("glint::GoToTab", &[]),
    ]);
    assert_eq!(keys("FitColumns", &odd), ["ctrl-alt-y"]);
    assert_eq!(keys("LayoutGrid", &odd), ["ctrl-alt-g"], "the first has it");
    let id = |keys: &str| holder(keys, &odd).map(|holder| holder.id);
    assert_eq!(id("ctrl-k").as_deref(), Some("glint::CommandPalette"));
    assert_eq!(id("ctrl-3").as_deref(), Some("glint::GoToTab"));
    assert_eq!(id("ctrl-9").as_deref(), Some("glint::GoToTab"));
}

#[test]
fn a_key_that_came_from_a_file_leaves_its_first_command_too() {
    let _set = set();
    // As the import brings it: nothing says there what the key did here.
    let now = chosen(&[("FitColumns", &["ctrl-d"])]);
    assert_eq!(keys("DeleteItem", &now), ["delete"]);
    assert_eq!(
        holder("ctrl-d", &now).map(|holder| holder.id).as_deref(),
        Some("FitColumns")
    );
}

#[test]
fn no_key_ever_does_two_things() {
    let _set = set();
    let all = Chosen::new();
    let ids: Vec<String> = lines(&all).into_iter().map(|line| line.id).collect();
    let used: Vec<String> = all_keys(&all).into_iter().map(|(keys, _)| keys).collect();
    // Each key there is to each of a few commands.
    for id in ids.iter().step_by(7) {
        for key in &used {
            let mut now = Chosen::new();
            if give(key, id, &mut now).is_err() {
                assert!(now.is_empty());
                continue;
            }
            let doing: HashSet<_> = all_keys(&now).into_iter().filter(|(keys, _)| keys == key).collect();
            assert_eq!(doing.len(), 1, "{key} for {id}: {doing:?}");
            assert_eq!(doing.into_iter().next().unwrap().1, id);
        }
    }
}

#[test]
fn a_key_that_edits_text_is_the_commands_only_in_the_list() {
    let _set = set();
    let context = |id: &str, key: &str| {
        let mut now = Chosen::new();
        give(key, id, &mut now).unwrap();
        let all = table(&now);
        let mut here = all.iter().filter(|b| changes(b) && same(b.keys) == key);
        here.next().map(|b| b.context)
    };
    for (key, wanted) in [
        ("ctrl-v", IN_THE_LIST),
        ("shift-delete", IN_THE_LIST),
        ("insert", IN_THE_LIST),
        ("ctrl-alt-q", ANYWHERE),
        ("f8", ANYWHERE),
    ] {
        assert_eq!(context("FitColumns", key), Some(wanted), "{key}");
    }
    assert_eq!(
        context("DeleteItem", "f8"),
        Some(IN_THE_LIST),
        "it is one of the list's"
    );
}

#[gpui_kit::test]
fn what_was_chosen_is_bound_at_once(cx: &mut TestAppContext) {
    let _set = set();
    let bound = |cx: &App, keys: &str| {
        let map = cx.key_bindings();
        let map = map.borrow();
        let stroke = Keystroke::parse(Box::leak(keys.to_owned().into_boxed_str())).unwrap();
        map.bindings()
            .filter(|one| one.match_keystrokes(std::slice::from_ref(&stroke)) == Some(false))
            .map(|one| one.action().name())
            .collect::<Vec<_>>()
    };
    cx.update(|cx| {
        actions::init(cx);
        let mut now = Chosen::new();
        give("ctrl-shift-4", "FitColumns", &mut now).unwrap();
        apply(&now, cx);
        assert_eq!(bound(cx, "ctrl-shift-4"), ["glint::FitColumns"]);
        let shown = glint_views::components::command_bar::keys_of(&glint::FitColumns);
        assert_eq!(shown.as_deref(), Some("Ctrl+Shift+4"), "menus show it");
        apply(&Chosen::new(), cx);
        assert_eq!(bound(cx, "ctrl-shift-4"), ["glint::GridView"]);
    });
}

/// The dollar over the four, and the equals sign over the nought, as on a German keyboard.
fn german(stroke: Keystroke) -> KeybindingKeystroke {
    let own = match stroke.key.as_str() {
        "$" => "4",
        "=" => "0",
        _ => return KeybindingKeystroke::from_keystroke(stroke),
    };
    let held = Modifiers {
        shift: true,
        ..stroke.modifiers
    };
    KeybindingKeystroke::new(stroke, held, own.to_owned())
}

#[test]
fn a_key_with_shift_is_the_same_whichever_way_windows_tells_of_it() {
    let _set = set();
    combination::set_keyboard(Some(std::rc::Rc::new(german)));
    let typed = Keystroke {
        modifiers: Modifiers::control(),
        key: "$".into(),
        key_char: None,
    };
    let keys = of_event(&typed);
    let who = holder("ctrl-$", &Chosen::new()).map(|holder| holder.id);
    // Bound as "ctrl-=", which is over the nought.
    let larger = holder("ctrl-shift-0", &Chosen::new()).map(|holder| holder.id);
    let mut now = Chosen::new();
    let refused = give("ctrl-$", "FitColumns", &mut now);
    combination::set_keyboard(None);
    assert_eq!(keys.as_deref(), Some("ctrl-shift-4"));
    assert_eq!(who.as_deref(), Some("LayoutGrid"));
    assert_eq!(larger.as_deref(), Some("glint::GridLarger"));
    assert_eq!(refused, Ok(()));
    assert_eq!(now["FitColumns"], ["ctrl-shift-4"]);
}

#[test]
fn what_a_box_hands_on_stays_with_its_command() {
    let _set = set();
    let mut now = Chosen::new();
    for keys in ["backspace", "enter", "shift-enter", "shift-backspace"] {
        assert_eq!(give(keys, "DeleteItem", &mut now), Err(Refused::Types), "{keys}");
    }
    assert!(now.is_empty());
    // Not from the file either.
    let odd = chosen(&[("DeleteItem", &["backspace", "f8"])]);
    assert_eq!(keys("DeleteItem", &odd), ["f8"]);
    // Its own command can lose it and get it back.
    take("enter", "glint::OpenItem", &mut now);
    assert_eq!(holder("enter", &now), None);
    give("enter", "glint::OpenItem", &mut now).unwrap();
    assert!(now.is_empty());
}
