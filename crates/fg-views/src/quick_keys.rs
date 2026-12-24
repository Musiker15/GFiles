//! The key that opens quick search from every program: one of a few, or one that is pressed.

use crate::keys::of_event;
use crate::settings::rows::{self, Row};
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

/// `keys` ("ctrl-alt-f") as the settings keep the key ("Ctrl+Alt+F"), if Windows can hand it over. Shift alone won't do
/// with a letter: nobody could type that letter any more.
#[must_use]
pub fn kept(keys: &str) -> Option<String> {
    let (held, key) = keys.rsplit_once('-')?;
    let mut words: Vec<String> = Vec::new();
    for one in held.split('-') {
        words.push(
            match one {
                "ctrl" => "Ctrl",
                "alt" => "Alt",
                "shift" => "Shift",
                "cmd" => "Win",
                _ => return None,
            }
            .into(),
        );
    }
    let mut signs = key.chars();
    let function = key.len() > 1 && key.starts_with('f');
    if words == ["Shift"] && !function {
        return None;
    }
    words.push(signs.next()?.to_uppercase().chain(signs).collect());
    let kept = words.join("+");
    tray::parse(&kept).map(|_| kept)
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
        if let Some(kept) = kept(&keys) {
            choose(Some(kept), cx);
            window.close_dialog(cx);
        } else {
            self.refused = Some(t!(
                "These won't do. Hold Ctrl, Alt or the Windows key with a letter, a digit, Space or a function key."
            ));
            cx.notify();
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
    fn only_what_windows_can_hand_over_is_kept() {
        for (pressed, wanted) in [
            ("ctrl-alt-f", Some("Ctrl+Alt+F")),
            ("ctrl-shift-space", Some("Ctrl+Shift+Space")),
            ("cmd-j", Some("Win+J")),
            ("shift-f9", Some("Shift+F9")),
            ("alt-f12", Some("Alt+F12")),
            ("ctrl-7", Some("Ctrl+7")),
            // Nobody could type it any more.
            ("shift-f", None),
            ("shift-space", None),
            ("f9", None),
            ("ctrl-ä", None),
            ("ctrl-delete", None),
            ("ctrl--", None),
        ] {
            assert_eq!(kept(pressed).as_deref(), wanted, "{pressed}");
        }
        for offered in OFFERED {
            assert!(tray::parse(offered).is_some(), "{offered}");
        }
    }
}
