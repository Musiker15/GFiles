//! The keys of one command: those it has, each to take away, and a place to press another one.

use super::{Chosen, Refused, fits, give, holder, keys_of, of_event, reset, take};
use crate::choices::{self, choices};
use crate::sidebar::id_of;
use fg_theme::{FilesPalette, palette};
use glint_kit::i18n;
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_views::components::menus::key_text;
use glint_views::dialogs;

const WIDTH: Pixels = px(480.);

/// The dialog.
pub(crate) struct KeysOf {
    id: String,
    what: &'static str,
    /// The next key is the one to add.
    waits: bool,
    /// A key that does something else until now, and what: it waits for a yes.
    asked: Option<(String, &'static str)>,
    /// Why the last key can't be one.
    refused: Option<SharedString>,
    /// Has the keyboard when the button that had it is gone.
    focus: FocusHandle,
    /// Hears the keys before anything else does.
    _keys: Subscription,
}

/// Opens it for the command `id`, called `what`.
pub(crate) fn open(id: String, what: &'static str, window: &mut Window, cx: &mut App) -> Entity<KeysOf> {
    let view = cx.new(|cx| {
        let this = cx.weak_entity();
        let own = window.window_handle();
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            // What is typed in a window of its own, such as that of properties, isn't for this one.
            if window.window_handle() != own {
                return;
            }
            this.update(cx, |this: &mut KeysOf, cx| this.pressed(&event.keystroke, cx))
                .ok();
        });
        KeysOf {
            id,
            what,
            waits: false,
            asked: None,
            refused: None,
            focus: cx.focus_handle(),
            _keys: keys,
        }
    });
    let title = t!("Keys for “{name}”", name = i18n::translate(what));
    dialogs::show(window, cx, title, WIDTH, view.clone());
    view
}

/// The key in words.
fn shown(keys: &str) -> SharedString {
    key_text(keys).into()
}

impl KeysOf {
    fn pressed(&mut self, stroke: &Keystroke, cx: &mut Context<Self>) {
        if !self.waits {
            return;
        }
        // It goes to nothing else, whatever it does otherwise.
        cx.stop_propagation();
        let Some(keys) = of_event(stroke) else { return };
        cx.notify();
        if keys == "escape" {
            self.waits = false;
            return;
        }
        self.waits = false;
        self.refused = None;
        let chosen = &choices(cx).keys;
        match (fits(&keys, &self.id), holder(&keys, chosen)) {
            (Err(why), _) => self.refused = Some(Self::why(&keys, why)),
            (Ok(()), Some(holder)) if holder.stays => {
                self.refused = Some(Self::why(&keys, Refused::Stays(holder.what)));
            }
            (Ok(()), Some(holder)) if holder.id != self.id => self.asked = Some((keys, holder.what)),
            (Ok(()), _) => self.add(&keys, cx),
        }
    }

    fn why(keys: &str, why: Refused) -> SharedString {
        let keys = shown(keys);
        match why {
            Refused::Windows => t!("{keys} belongs to Windows.", keys = keys),
            Refused::Stays(what) => t!(
                "{keys} does “{what}”, and that can't be changed.",
                keys = keys,
                what = i18n::translate(what)
            ),
            Refused::Types | Refused::NoKey => t!(
                "{keys} types or moves something. Hold Ctrl or Alt as well, or take a function key.",
                keys = keys
            ),
        }
    }

    fn change(cx: &mut App, change: impl FnOnce(&mut Chosen)) {
        choices::change(cx, |choices| change(&mut choices.keys));
    }

    fn add(&mut self, keys: &str, cx: &mut Context<Self>) {
        self.asked = None;
        let mut why = None;
        Self::change(cx, |chosen| why = give(keys, &self.id, chosen).err());
        self.refused = why.map(|why| Self::why(keys, why));
        cx.notify();
    }

    fn key_line(keys: &str, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let gone = keys.to_owned();
        row_start()
            .id(id_of("fg-keys-has", keys))
            .role(Role::ListItem)
            .aria_label(shown(keys))
            .test_support()
            .h(px(40.))
            .pl(px(12.))
            .pr(px(4.))
            .border_b_1()
            .border_color(p.divider)
            .child(div().flex_1().child(shown(keys)))
            .child(
                Button::new(id_of("fg-keys-remove", keys))
                    .ghost()
                    .small()
                    .icon(IconName::X)
                    .accessibility_label(t!("Remove {name}", name = shown(keys)))
                    .tooltip(t!("Remove"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        Self::change(cx, |chosen| take(&gone, &this.id, chosen));
                        window.focus(&this.focus, cx);
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    /// The question whether the key is to change sides.
    fn question(&self, p: &FilesPalette, cx: &Context<Self>) -> Option<AnyElement> {
        let (keys, what) = self.asked.clone()?;
        let says = t!(
            "{keys} does “{what}” until now. Should it do this instead?",
            keys = shown(&keys),
            what = i18n::translate(what)
        );
        let buttons = row_start()
            .gap(px(8.))
            .child(
                Button::new("fg-keys-give")
                    .primary()
                    .label(t!("Yes, change it"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.add(&keys, cx);
                        window.focus(&this.focus, cx);
                    })),
            )
            .child(
                Button::new("fg-keys-keep")
                    .label(t!("Leave it"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.asked = None;
                        cx.notify();
                    })),
            );
        let question = col()
            .id("fg-keys-asked")
            .role(Role::Alert)
            .aria_label(says.clone())
            .test_support()
            .gap(px(8.))
            .p(px(12.))
            .rounded(px(4.))
            .border_1()
            .border_color(p.card_stroke)
            .child(says)
            .child(buttons);
        Some(question.into_any_element())
    }
}

impl Render for KeysOf {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let chosen = &choices(cx).keys;
        let keys = keys_of(&self.id, chosen);
        let changed = chosen.contains_key(&self.id);
        let lines: Vec<AnyElement> = keys.iter().map(|keys| Self::key_line(keys, &p, cx)).collect();
        let none = lines.is_empty().then(|| {
            div()
                .p(px(12.))
                .text_color(p.text_secondary)
                .child(t!("It has no key."))
        });
        let refused = self.refused.clone().map(|why| {
            div()
                .id("fg-keys-refused")
                .role(Role::Alert)
                .aria_label(why.clone())
                .test_support()
                .text_color(theme::tokens(cx).destructive)
                .child(why)
        });
        let waits = self.waits;
        let add = if waits {
            t!("Press the keys… (Esc: not now)")
        } else {
            t!("Add a key")
        };
        col()
            .id("fg-keys")
            .track_focus(&self.focus)
            .role(Role::Group)
            .aria_label(t!("Keys for “{name}”", name = i18n::translate(self.what)))
            .test_support()
            .gap(px(12.))
            .text_size(theme::size::SM)
            .text_color(p.text)
            .text_start()
            .child(
                col()
                    .id("fg-keys-list")
                    .role(Role::List)
                    .aria_label(t!("Its keys"))
                    .children(lines)
                    .children(none),
            )
            .child(
                Button::new("fg-keys-add")
                    .outline()
                    .icon(IconName::Keyboard)
                    .label(add)
                    .toggled(waits)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.waits = !this.waits;
                        this.asked = None;
                        this.refused = None;
                        cx.notify();
                    })),
            )
            .children(refused)
            .children(self.question(&p, cx))
            .child(
                row_start()
                    .gap(px(8.))
                    .child(
                        Button::new("fg-keys-reset")
                            .label(t!("Restore defaults"))
                            .disabled(!changed)
                            .on_click(cx.listener(|this, _, _, cx| {
                                Self::change(cx, |chosen| reset(&this.id, chosen));
                                this.refused = None;
                                cx.notify();
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("fg-keys-done")
                            .primary()
                            .label(t!("Done"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
            )
    }
}
