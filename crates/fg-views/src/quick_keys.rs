//! The key that opens quick search from every program: one of a few, or one that is pressed.

use crate::keys::of_event;
use crate::settings::rows::{self, Row};
use fg_import::types_with_alt_gr;
use fg_theme::palette;
use glint_explorer::platform::tray;
use glint_explorer::state;
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_views::dialogs;

/// Those that are offered, as Glint offers them.
const OFFERED: [&str; 3] = ["Ctrl+Alt+F", "Ctrl+Alt+Space", "Ctrl+Shift+Space"];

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
    let parts = words.join("+");
    words.push(first.to_uppercase().chain(signs).collect());
    let kept = words.join("+");
    let (_, code) = tray::parse(&kept).ok_or(Unfit::NoKeys)?;
    let needed = match parts.as_str() {
        // F4 closes windows and tabs. The other function keys are free with a second key more often than not.
        "Ctrl" | "Alt" | "Shift" => key == "f4" || key.len() == 1 || key == "space",
        "Ctrl+Shift" => ["c", "n", "p", "s", "t", "v", "z"].contains(&key),
        "Ctrl+Alt" => alt_gr(code),
        _ => false,
    };
    if needed { Err(Unfit::Needed) } else { Ok(kept) }
}

/// The setting.
pub(crate) fn row(cx: &App) -> Row {
    let now = state::settings(cx).quick_shortcut.clone();
    let taken = cx.try_global::<Taken>().and_then(|taken| taken.0.clone());
    let mut picks = vec![rows::pick(t!("Off"), |_, cx| choose(None, cx)).chosen(now.is_none())];
    let own = now.iter().map(String::as_str).filter(|keys| !OFFERED.contains(keys));
    for keys in OFFERED.into_iter().chain(own) {
        let wanted = keys.to_owned();
        let pick = rows::pick(isolate(wanted.clone()), move |_, cx| choose(Some(wanted.clone()), cx));
        picks.push(pick.chosen(now.as_deref() == Some(keys)));
    }
    picks.push(rows::pick(t!("Other keys…"), |window, cx| {
        open(window, cx);
    }));
    let name = now.clone().map_or_else(|| t!("Off"), isolate);
    let hint = match now.filter(|now| taken.as_ref() == Some(now)) {
        Some(keys) => t!("Another program has {shortcut}. Choose other keys.", shortcut = keys),
        None => t!("These keys open a small window over any program that finds files on every drive"),
    };
    rows::menu("quick-search", t!("Quick search"), (name, IconName::Keyboard), picks)
        .hint(hint)
        .sign(IconName::Search)
}

fn choose(keys: Option<String>, cx: &mut App) {
    state::update(cx, |settings| settings.quick_shortcut = keys);
}

/// Waits for the keys to be pressed.
pub(crate) struct QuickKeys {
    refused: Option<SharedString>,
    _keys: Subscription,
}

/// Opens the dialog that waits for them.
pub(crate) fn open(window: &mut Window, cx: &mut App) -> Entity<QuickKeys> {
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
            refused: None,
            _keys: keys,
        }
    });
    dialogs::show(window, cx, t!("Keys for quick search"), WIDTH, view.clone());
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
        match kept(&keys, types_with_alt_gr) {
            Ok(kept) => {
                choose(Some(kept), cx);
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
            .aria_label(t!("Keys for quick search"))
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
        for offered in OFFERED {
            let pressed = offered.to_lowercase().replace('+', "-");
            assert_eq!(kept(&pressed, |_| false).as_deref(), Ok(offered));
        }
    }
}
