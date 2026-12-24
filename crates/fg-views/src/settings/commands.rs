//! Every command with its keys, to look one up and to change them.

use super::SettingsTab;
use crate::choices::{self, choices};
use crate::commands;
use crate::keys;
use crate::properties::parts::card;
use crate::sidebar::id_of;
use fg_theme::{FilesPalette, palette};
use glint_explorer::state;
use glint_kit::kit::label_and_value;
use glint_kit::kit::prelude::*;
use glint_kit::theme::{size, tokens};
use glint_kit::{actions, i18n, t};
use glint_views::components::settings::widgets;
use glint_views::dialogs;
use glint_views::dialogs::shortcuts::{Row, combination, sheet};
use std::collections::{HashMap, HashSet};

/// The names of all commands whose keys can be changed, by what the sheet calls them.
fn changeable(chosen: &keys::Chosen) -> HashMap<&'static str, keys::Line> {
    keys::lines(chosen).into_iter().map(|line| (line.what, line)).collect()
}

/// The commands that all of `typed` is about, in groups: those with keys as the sheet of keys has them, then the others.
fn groups(typed: &str, cx: &App) -> Vec<(SharedString, Vec<Row>)> {
    let words: Vec<String> = typed.split_whitespace().map(str::to_lowercase).collect();
    // What the app doesn't answer, unless something else is called the same.
    let answers = |binding: &&actions::Binding| !actions::is_left_out((binding.action)().name());
    let (kept, gone): (Vec<_>, Vec<_>) = actions::bindings().partition(answers);
    let kept: HashSet<&str> = kept.into_iter().map(|binding| binding.what).collect();
    let gone: HashSet<&str> = gone.into_iter().map(|binding| binding.what).collect();
    let quick = state::settings(cx).quick_shortcut.clone();
    let with_keys = sheet(quick.as_deref())
        .into_iter()
        .map(|(group, rows)| (group.title(), rows));
    // Those that are only in the menus, and those someone took the last key from.
    let more = commands::all().iter().map(|command| command.what);
    let mut others: Vec<&'static str> = actions::offered().iter().map(|(_, what)| *what).chain(more).collect();
    let mut told = HashSet::new();
    others.retain(|what| told.insert(*what));
    let others = others
        .into_iter()
        // Some have a key under another name.
        .filter(|what| !kept.contains(what))
        .map(|what| Row { keys: Vec::new(), what });
    with_keys
        .chain([(t!("Without a key"), others.collect())])
        .map(|(title, mut rows)| {
            rows.retain(|row| (kept.contains(row.what) || !gone.contains(row.what)) && row.is_about(&words));
            (title, rows)
        })
        .filter(|(_, rows)| !rows.is_empty())
        .collect()
}

fn line(row: &Row, own: Option<&keys::Line>, p: &FilesPalette, cx: &App) -> AnyElement {
    let what = i18n::translate(row.what);
    let keys = i18n::join(&row.keys, i18n::Separator::Slash);
    let said = if keys.is_empty() {
        what.clone()
    } else {
        label_and_value(&what, &keys)
    };
    let caps = row.keys.iter().map(|keys| combination(keys, tokens(cx)));
    row_start()
        .id(id_of("fg-command", row.what))
        .role(Role::Group)
        .aria_label(said)
        .test_support()
        .min_h(px(36.))
        .gap(px(16.))
        .px(px(16.))
        .py(px(4.))
        .border_b_1()
        .border_color(p.divider)
        .child(div().flex_1().min_w_0().text_start().child(what))
        .child(
            row_start()
                .flex_none()
                .max_w(relative(0.6))
                .flex_wrap()
                .pack_end()
                .gap(px(8.))
                .children(caps),
        )
        .children(own.map(|own| {
            let (id, what) = (own.id.clone(), own.what);
            let says = t!("Change the keys for “{name}”", name = i18n::translate(row.what));
            Button::new(id_of("fg-command-keys", &own.id))
                .ghost()
                .small()
                .icon(IconName::PenLine)
                .selected(own.changed)
                .accessibility_label(says.clone())
                .tooltip(says)
                .on_click(move |_, window, cx| {
                    keys::open(id.clone(), what, window, cx);
                })
        }))
        // Where there is no button the keys end at the same place.
        .when(own.is_none(), |line| line.pr(px(16. + 24. + 16.)))
        .into_any_element()
}

fn ask_to_reset(window: &mut Window, cx: &mut App) {
    dialogs::confirm(
        window,
        cx,
        t!("Restore all keys"),
        t!("Give every command its first keys back? The ones you chose are gone then."),
        t!("Restore"),
        dialogs::Question::Plain,
        |_, cx| choices::change(cx, |choices| choices.keys.clear()),
    );
}

impl SettingsTab {
    /// The commands under their title, with a box that picks among them.
    pub(super) fn all_commands(&self, cx: &App) -> AnyElement {
        let p = palette(cx);
        let typed = self.commands.read(cx).value();
        let groups = groups(&typed, cx);
        let chosen = &choices(cx).keys;
        let own = changeable(chosen);
        let nothing = groups.is_empty().then(|| {
            let words = t!("No command has “{words}” in it", words = typed.trim());
            div()
                .id("fg-commands-nothing")
                .role(Role::Status)
                .aria_label(words.clone())
                .test_support()
                .py(px(24.))
                .text_center()
                .text_color(p.text_secondary)
                .child(words)
        });
        let groups = groups.into_iter().map(|(title, rows)| {
            col()
                .pt(px(12.))
                .gap(px(4.))
                .child(
                    div()
                        .text_size(size::XS)
                        .text_start()
                        .text_color(p.text_secondary)
                        .child(title),
                )
                .child(
                    card(&p)
                        .overflow_hidden()
                        .children(rows.iter().map(|row| line(row, own.get(row.what), &p, cx))),
                )
        });
        col()
            .id("fg-commands")
            .role(Role::Group)
            .aria_label(t!("Commands"))
            .test_support()
            .w_full()
            .flex_none()
            .pt(px(12.))
            .child(widgets::title_row(t!("Commands"), None, None, tokens(cx)))
            .child(
                row_start()
                    .gap(px(8.))
                    .pb(px(8.))
                    .child(
                        widgets::button(
                            "fg-commands-toolbar",
                            t!("Customize toolbar…"),
                            Some(IconName::SlidersHorizontal),
                        )
                        .on_click(|_, window, cx| crate::toolbar::customize(window, cx)),
                    )
                    .child(
                        widgets::button("fg-commands-reset", t!("Restore all keys"), Some(IconName::RotateCcw))
                            .disabled(chosen.is_empty())
                            .on_click(|_, window, cx| ask_to_reset(window, cx)),
                    ),
            )
            .child(
                Input::new(&self.commands)
                    .cleanable(true)
                    .prefix(icon(IconName::Search).size_4())
                    .aria_label(t!("Find a command")),
            )
            .children(groups)
            .children(nothing)
            .into_any_element()
    }
}
