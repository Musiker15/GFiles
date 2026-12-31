//! The keys that other programs hand over: those for quick search, and those that take an Open or Save dialog to the folder
//! shown. Each is one of a few, or one that is pressed.

use crate::choices::{self, choices};
use crate::keys::of_event;
use crate::settings::rows::{self, Pick, Row};
use fg_import::types_with_alt_gr;
use fg_theme::palette;
use glint_explorer::platform::tray;
use glint_explorer::state;
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_views::dialogs;

/// Those that are offered, as Glint offers them.
const OFFERED: [&str; 3] = ["Ctrl+Alt+F", "Ctrl+Alt+Space", "Ctrl+Shift+Space"];
/// Those for a dialog: the ones of Listary's too, and the ones that Glint has beside them.
const FOR_DIALOGS: [&str; 2] = ["Ctrl+G", "Ctrl+Alt+G"];

/// What keys are chosen for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum For {
    /// Quick search, from everywhere.
    QuickSearch,
    /// The Open and Save dialogs of other programs. Only those lose the keys.
    Dialogs,
}

impl For {
    fn title(self) -> SharedString {
        match self {
            Self::QuickSearch => t!("Keys for quick search"),
            Self::Dialogs => t!("Keys for Open and Save dialogs"),
        }
    }

    /// `keys` as the settings keep them.
    ///
    /// # Errors
    ///
    /// Why they can't be chosen.
    fn fits(self, keys: &str) -> Result<String, Unfit> {
        match self {
            Self::QuickSearch => kept(keys, types_with_alt_gr),
            Self::Dialogs => kept_for_dialogs(keys, types_with_alt_gr),
        }
    }

    fn choose(self, keys: Option<String>, cx: &mut App) {
        match self {
            Self::QuickSearch => state::update(cx, |settings| settings.quick_shortcut = keys),
            Self::Dialogs => choices::change(cx, |choices| choices.dialog_keys = keys),
        }
    }
}

const WIDTH: Pixels = px(420.);

/// The chosen key, while another program has it. The shell says so.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Taken(pub Option<String>);

impl Global for Taken {}

/// Why keys can't be the ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unfit {
    /// Windows can't hand them over, or they are no combination.
    NoKeys,
    /// Programs use them, or they type something: they would do nothing anywhere else any more.
    Needed,
}

/// `keys` ("ctrl-alt-f") as the settings keep the key ("Ctrl+Alt+F"). Every program would lose them, so they can't be some
/// that programs have: Ctrl or Shift alone with a letter, or what types a sign with Alt Gr, by `alt_gr`.
///
/// # Errors
///
/// Why they can't be chosen.
pub fn kept(keys: &str, alt_gr: impl Fn(u32) -> bool) -> Result<String, Unfit> {
    let (kept, held, key, code) = written(keys)?;
    let needed = match held.as_str() {
        // F4 closes windows and tabs. The other function keys are free with a second key more often than not.
        "Ctrl" | "Alt" | "Shift" => key == "f4" || key.len() == 1 || key == "space",
        "Ctrl+Shift" => ["c", "n", "p", "s", "t", "v", "z"].contains(&key.as_str()),
        "Ctrl+Alt" => alt_gr(code),
        _ => false,
    };
    if needed { Err(Unfit::Needed) } else { Ok(kept) }
}

/// [`kept`] for keys that only the Open and Save dialogs lose: Ctrl with a letter may be one, but none that works on the
/// name typed there, on the dialog's list, or is a letter of a button.
///
/// # Errors
///
/// Why they can't be chosen.
pub fn kept_for_dialogs(keys: &str, alt_gr: impl Fn(u32) -> bool) -> Result<String, Unfit> {
    let (kept, held, key, code) = written(keys)?;
    let needed = match held.as_str() {
        "Ctrl" => ["a", "c", "v", "x", "y", "z", "space", "f4"].contains(&key.as_str()),
        // Shift+F10 is the menu key.
        "Shift" => key.len() == 1 || ["space", "f10"].contains(&key.as_str()),
        "Alt" => key.len() == 1 || ["space", "f4"].contains(&key.as_str()),
        "Ctrl+Shift" => ["n", "z"].contains(&key.as_str()),
        "Ctrl+Alt" => alt_gr(code),
        _ => false,
    };
    if needed { Err(Unfit::Needed) } else { Ok(kept) }
}

/// `keys` as the settings write them, with what is held of them alone, the key alone, and Windows' number for it.
///
/// # Errors
///
/// When Windows can't hand them over, or they are no combination.
fn written(keys: &str) -> Result<(String, String, String, u32), Unfit> {
    let (held, key) = keys.rsplit_once('-').ok_or(Unfit::NoKeys)?;
    let mut words: Vec<String> = Vec::new();
    for one in held.split('-') {
        let word = match one {
            "ctrl" => "Ctrl",
            "alt" => "Alt",
            "shift" => "Shift",
            "cmd" => "Win",
            _ => return Err(Unfit::NoKeys),
        };
        words.push(word.into());
    }
    let mut signs = key.chars();
    let first = signs.next().ok_or(Unfit::NoKeys)?;
    let held = words.join("+");
    words.push(first.to_uppercase().chain(signs).collect());
    let kept = words.join("+");
    let (_, code) = tray::parse(&kept).ok_or(Unfit::NoKeys)?;
    Ok((kept, held, key.to_owned(), code))
}

/// The keys to choose from for `what`, of which `now` are, with the name of those.
fn picks(what: For, offered: &[&str], now: Option<&str>) -> (SharedString, Vec<Pick>) {
    let mut picks = vec![rows::pick(t!("Off"), move |_, cx| what.choose(None, cx)).chosen(now.is_none())];
    let own = now.into_iter().filter(|keys| !offered.contains(keys));
    for keys in offered.iter().copied().chain(own) {
        let wanted = keys.to_owned();
        let pick = rows::pick(isolate(wanted.clone()), move |_, cx| {
            what.choose(Some(wanted.clone()), cx);
        });
        picks.push(pick.chosen(now == Some(keys)));
    }
    picks.push(rows::pick(t!("Other keys…"), move |window, cx| {
        open(what, window, cx);
    }));
    (now.map_or_else(|| t!("Off"), |now| isolate(now.to_owned())), picks)
}

/// The setting for the dialogs of other programs.
pub(crate) fn dialog_row(cx: &App) -> Row {
    let offered = FOR_DIALOGS.map(|keys| (keys, keys != "Ctrl+Alt+G" || !types_with_alt_gr(u32::from(b'G'))));
    let offered: Vec<&str> = offered
        .iter()
        .filter(|(_, fits)| *fits)
        .map(|(keys, _)| *keys)
        .collect();
    let (name, picks) = picks(For::Dialogs, &offered, choices(cx).dialog_keys.as_deref());
    rows::menu(
        "dialog-keys",
        t!("Bring Open and Save dialogs to my folder"),
        (name, IconName::Keyboard),
        picks,
    )
    .hint(t!(
        "Pressed in such a dialog of another program, these keys take it to the folder last in front in GFiles. The file name you typed stays. Not in programs that run as administrator"
    ))
    .sign(IconName::FolderInput)
}

/// The setting for quick search.
pub(crate) fn row(cx: &App) -> Row {
    let now = state::settings(cx).quick_shortcut.clone();
    let taken = cx.try_global::<Taken>().and_then(|taken| taken.0.clone());
    let (name, picks) = picks(For::QuickSearch, &OFFERED, now.as_deref());
    let hint = match now.filter(|now| taken.as_ref() == Some(now)) {
        Some(keys) => t!("Another program has {shortcut}. Choose other keys.", shortcut = keys),
        None => t!("These keys open a small window over any program that finds files on every drive"),
    };
    rows::menu("quick-search", t!("Quick search"), (name, IconName::Keyboard), picks)
        .hint(hint)
        .sign(IconName::Search)
}

/// Waits for the keys to be pressed.
pub(crate) struct QuickKeys {
    what: For,
    refused: Option<SharedString>,
    _keys: Subscription,
}

/// Opens the dialog that waits for them.
pub(crate) fn open(what: For, window: &mut Window, cx: &mut App) -> Entity<QuickKeys> {
    let view = cx.new(|cx| {
        let this = cx.weak_entity();
        let own = window.window_handle();
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() == own {
                this.update(cx, |this: &mut QuickKeys, cx| {
                    this.pressed(&event.keystroke, window, cx);
                })
                .ok();
            }
        });
        QuickKeys {
            what,
            refused: None,
            _keys: keys,
        }
    });
    dialogs::show(window, cx, what.title(), WIDTH, view.clone());
    view
}

impl QuickKeys {
    fn pressed(&mut self, stroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        // Tab, Enter and Escape do in the dialog what they always do.
        let Some(keys) =
            of_event(stroke).filter(|keys| !matches!(keys.as_str(), "escape" | "enter" | "tab" | "shift-tab"))
        else {
            return;
        };
        cx.stop_propagation();
        match self.what.fits(&keys) {
            Ok(kept) => {
                self.what.choose(Some(kept), cx);
                window.close_dialog(cx);
            }
            Err(why) => {
                self.refused = Some(match why {
                    Unfit::NoKeys => t!(
                        "These won't do. Hold Ctrl and Alt, or the Windows key, with a letter, a digit, Space or a function key."
                    ),
                    Unfit::Needed => t!("Other programs need these keys, and would lose them."),
                });
                cx.notify();
            }
        }
    }
}

impl Render for QuickKeys {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let refused = self.refused.clone().map(|why| {
            div()
                .id("fg-quick-refused")
                .role(Role::Alert)
                .aria_label(why.clone())
                .test_support()
                .text_color(theme::tokens(cx).destructive)
                .child(why)
        });
        col()
            .id("fg-quick-keys")
            .role(Role::Group)
            .aria_label(self.what.title())
            .test_support()
            .gap(px(12.))
            .text_size(theme::size::SM)
            .text_color(p.text)
            .text_start()
            .child(t!("Press the keys now, all at once."))
            .children(refused)
            .child(
                row_start().pack_end().child(
                    Button::new("fg-quick-cancel")
                        .label(t!("Cancel"))
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_program_loses_keys_it_needs() {
        // On a German keyboard Q types an @ with Alt Gr, and 7 a brace.
        let german = |code: u32| [u32::from(b'Q'), u32::from(b'7')].contains(&code);
        for (pressed, wanted) in [
            ("ctrl-alt-f", Ok("Ctrl+Alt+F")),
            ("ctrl-shift-space", Ok("Ctrl+Shift+Space")),
            ("cmd-j", Ok("Win+J")),
            ("shift-f9", Ok("Shift+F9")),
            ("alt-f12", Ok("Alt+F12")),
            ("ctrl-c", Err(Unfit::Needed)),
            ("ctrl-7", Err(Unfit::Needed)),
            ("ctrl-shift-v", Err(Unfit::Needed)),
            ("alt-f4", Err(Unfit::Needed)),
            ("alt-space", Err(Unfit::Needed)),
            ("shift-f", Err(Unfit::Needed)),
            ("ctrl-alt-q", Err(Unfit::Needed)),
            ("ctrl-alt-7", Err(Unfit::Needed)),
            ("f9", Err(Unfit::NoKeys)),
            ("ctrl-ä", Err(Unfit::NoKeys)),
            ("ctrl-delete", Err(Unfit::NoKeys)),
            ("ctrl--", Err(Unfit::NoKeys)),
        ] {
            assert_eq!(
                kept(pressed, german).as_deref().map_err(|why| *why),
                wanted,
                "{pressed}"
            );
        }
        for (pressed, wanted) in [
            ("ctrl-g", Ok("Ctrl+G")),
            ("ctrl-alt-g", Ok("Ctrl+Alt+G")),
            ("shift-f9", Ok("Shift+F9")),
            ("ctrl-v", Err(Unfit::Needed)),
            ("ctrl-a", Err(Unfit::Needed)),
            ("alt-s", Err(Unfit::Needed)),
            ("alt-f4", Err(Unfit::Needed)),
            ("shift-f10", Err(Unfit::Needed)),
            ("ctrl-alt-q", Err(Unfit::Needed)),
            ("g", Err(Unfit::NoKeys)),
        ] {
            let found = kept_for_dialogs(pressed, german);
            assert_eq!(found.as_deref().map_err(|why| *why), wanted, "{pressed}");
        }
        for offered in FOR_DIALOGS {
            let pressed = offered.to_lowercase().replace('+', "-");
            assert_eq!(kept_for_dialogs(&pressed, |_| false).as_deref(), Ok(offered));
        }
        for offered in OFFERED {
            let pressed = offered.to_lowercase().replace('+', "-");
            assert_eq!(kept(&pressed, |_| false).as_deref(), Ok(offered));
        }
    }
}
