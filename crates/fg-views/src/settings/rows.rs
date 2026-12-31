//! GFiles' own settings, as Files draws them: each on a card of its own, with its name, what it means, and what is chosen
//! at the end. What a page has is told by data, so that the search and the tests know of every row.

use super::SettingsTab;
use crate::choices::{self, choices};
use crate::properties::parts::{RADIUS, card};
use fg_theme::{FilesPalette, palette};
use glint_explorer::state;
use glint_kit::kit::prelude::*;
use glint_kit::theme::{size, tokens};
use glint_model::habits::Habits;
use glint_model::store::Settings;
use glint_views::components::settings::widgets::with_mark;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use std::rc::Rc;

/// The least height of a card, and of a row within one that folds.
const ROW: Pixels = px(60.);
const INNER: Pixels = px(48.);
/// A hint is no wider than this, or its lines are too long to read.
const HINT_MOST: Rems = rems(36.);

/// What a control does with the value it is given.
pub(super) type Act<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

/// One value of a choice.
pub(crate) struct Pick {
    pub(super) name: SharedString,
    pub(super) chosen: bool,
    pub(super) choose: Act<()>,
}

impl Pick {
    /// Marked where it is what is `chosen` now.
    pub(crate) fn chosen(mut self, chosen: bool) -> Self {
        self.chosen = chosen;
        self
    }
}

/// What changes a setting.
pub(super) enum Control {
    /// On or off.
    Switch { on: bool, set: Act<bool> },
    /// One of a few.
    Choice(Vec<Pick>),
    /// Something to do.
    Button {
        name: SharedString,
        sign: IconName,
        run: Act<()>,
    },
    /// A menu of things to do.
    Menu {
        name: SharedString,
        sign: IconName,
        picks: Vec<Pick>,
    },
}

/// A setting.
pub(crate) struct Row {
    /// Its word in the ids of its elements.
    pub(super) key: String,
    pub(super) label: SharedString,
    pub(super) hint: Option<SharedString>,
    sign: Option<IconName>,
    pub(super) control: Option<Control>,
    /// It is greyed out.
    pub(super) fixed: bool,
    /// The rows under it on the same card.
    pub(super) inside: Vec<Self>,
    /// Whether they fold: closed until someone opens them.
    folds: bool,
}

impl Row {
    fn with(key: impl Into<String>, label: SharedString, control: Option<Control>) -> Self {
        Self {
            key: key.into(),
            label,
            hint: None,
            sign: None,
            control,
            fixed: false,
            inside: Vec::new(),
            folds: false,
        }
    }

    pub(crate) fn hint(mut self, hint: SharedString) -> Self {
        self.hint = Some(hint);
        self
    }

    pub(crate) fn sign(mut self, sign: IconName) -> Self {
        self.sign = Some(sign);
        self
    }

    /// Greyed out where `fixed`.
    pub(super) fn fixed(mut self, fixed: bool) -> Self {
        self.fixed = fixed;
        self
    }

    /// With `rows` under it, always in sight.
    pub(super) fn over(mut self, rows: Vec<Self>) -> Self {
        self.inside = rows;
        self
    }
}

/// A row with a switch, which `set` turns.
pub(super) fn switch(
    key: impl Into<String>,
    label: SharedString,
    on: bool,
    set: impl Fn(bool, &mut App) + 'static,
) -> Row {
    let set: Act<bool> = Rc::new(move |on, _, cx| set(on, cx));
    Row::with(key, label, Some(Control::Switch { on, set }))
}

/// [`switch`] for what takes a while, or can fail, and says so in the window.
pub(super) fn switch_in(
    key: impl Into<String>,
    label: SharedString,
    on: bool,
    set: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> Row {
    Row::with(key, label, Some(Control::Switch { on, set: Rc::new(set) }))
}

/// A switch for something in Glint's settings, read and written by `field`.
pub(super) fn flag(key: &'static str, label: SharedString, field: fn(&mut Settings) -> &mut bool, cx: &App) -> Row {
    let on = *field(&mut state::settings(cx).clone());
    switch(key, label, on, move |on, cx| {
        state::update(cx, |settings| *field(settings) = on);
    })
}

/// A switch for how lists behave.
pub(super) fn habit(key: &'static str, label: SharedString, field: fn(&mut Habits) -> &mut bool, cx: &App) -> Row {
    let on = *field(&mut { choices(cx).habits });
    switch(key, label, on, move |on, cx| {
        choices::change(cx, |choices| *field(&mut choices.habits) = on);
    })
}

/// A row with a choice between `options`, of which `now` is chosen.
pub(super) fn choice<T: Clone + PartialEq + 'static>(
    key: impl Into<String>,
    label: SharedString,
    now: &T,
    options: Vec<(T, SharedString)>,
    set: impl Fn(T, &mut App) + 'static,
) -> Row {
    let set = Rc::new(set);
    let picks = options.into_iter().map(|(value, name)| {
        let (chosen, set) = (value == *now, set.clone());
        Pick {
            name,
            chosen,
            choose: Rc::new(move |(), _, cx| set(value.clone(), cx)),
        }
    });
    Row::with(key, label, Some(Control::Choice(picks.collect())))
}

/// A row with a button.
pub(super) fn button(
    key: impl Into<String>,
    label: SharedString,
    (name, sign): (SharedString, IconName),
    run: impl Fn(&mut Window, &mut App) + 'static,
) -> Row {
    let run: Act<()> = Rc::new(move |(), window, cx| run(window, cx));
    Row::with(key, label, Some(Control::Button { name, sign, run }))
}

/// A thing to do in a menu.
pub(crate) fn pick(name: SharedString, run: impl Fn(&mut Window, &mut App) + 'static) -> Pick {
    Pick {
        name,
        chosen: false,
        choose: Rc::new(move |(), window, cx| run(window, cx)),
    }
}

/// A row with a button that opens a menu.
pub(crate) fn menu(
    key: impl Into<String>,
    label: SharedString,
    (name, sign): (SharedString, IconName),
    picks: Vec<Pick>,
) -> Row {
    Row::with(key, label, Some(Control::Menu { name, sign, picks }))
}

/// A card that folds, with `rows` under its title.
pub(super) fn expander(key: impl Into<String>, label: SharedString, rows: Vec<Row>) -> Row {
    let mut row = Row::with(key, label, None).over(rows);
    row.folds = true;
    row
}

/// The word a row is marked by when the search opened it: names aren't enough, "Tags" is one of the home page's and one
/// of the sidebar's.
pub(super) fn mark_of(key: &str) -> SharedString {
    format!("fg-setting-{key}-row").into()
}

/// The id of what a row is operated by.
#[must_use]
pub fn control_id(key: &str) -> SharedString {
    format!("fg-setting-{key}").into()
}

fn controls(row: &Row) -> Option<AnyElement> {
    let (id, label) = (control_id(&row.key), row.label.clone());
    let described = row.hint.clone();
    let element = match row.control.as_ref()? {
        Control::Switch { on, set } => {
            let set = set.clone();
            Switch::new(id)
                .checked(*on)
                .disabled(row.fixed)
                .accessibility_label(label)
                .on_click(move |on, window, cx| set(*on, window, cx))
                .into_any_element()
        }
        Control::Choice(picks) => {
            let chosen = picks.iter().find(|pick| pick.chosen);
            let chosen = chosen.map(|pick| pick.name.clone()).unwrap_or_default();
            let said = SharedString::from(format!("{label}: {chosen}"));
            opens(
                Button::new(id).label(chosen).accessibility_label(said),
                row.fixed,
                picks,
            )
        }
        Control::Button { name, sign, run } => {
            let run = run.clone();
            Button::new(id)
                .outline()
                .icon(*sign)
                .label(name.clone())
                .disabled(row.fixed)
                .accessibility_label(SharedString::from(format!("{name}: {label}")))
                .on_click(move |_, window, cx| run((), window, cx))
                .into_any_element()
        }
        Control::Menu { name, sign, picks } => {
            let button = Button::new(id).icon(*sign).label(name.clone());
            opens(button.accessibility_label(name.clone()), row.fixed, picks)
        }
    };
    Some(
        div()
            .id(SharedString::from(format!("fg-setting-{}-control", row.key)))
            .when_some(described, StatefulInteractiveElement::aria_description)
            .flex_none()
            .child(element)
            .into_any_element(),
    )
}

/// `button`, with a menu of `picks`.
fn opens(button: Button, fixed: bool, picks: &[Pick]) -> AnyElement {
    let picks: Vec<_> = picks
        .iter()
        .map(|pick| (pick.name.clone(), pick.chosen, pick.choose.clone()))
        .collect();
    button
        .outline()
        .disabled(fixed)
        .dropdown_caret(true)
        .dropdown_menu(move |menu, _, _| {
            picks.iter().cloned().fold(menu, |menu, (name, chosen, choose)| {
                let item = PopupMenuItem::new(name).checked(chosen);
                menu.item(item.on_click(move |_, window, cx| choose((), window, cx)))
            })
        })
        .into_any_element()
}

/// The name of a row over its hint. A press on them turns a switch, too.
fn words(row: &Row, p: &FilesPalette) -> AnyElement {
    let turns = match &row.control {
        Some(Control::Switch { on, set }) if !row.fixed => Some((!*on, set.clone())),
        _ => None,
    };
    let hint = row.hint.clone().map(|hint| {
        div()
            .max_w(HINT_MOST)
            .text_size(size::XS)
            .text_color(p.text_secondary)
            .child(hint)
    });
    col()
        .id(SharedString::from(format!("fg-setting-{}-name", row.key)))
        .flex_1()
        .min_w(px(160.))
        .text_start()
        .when(row.fixed, |words| words.text_color(p.text_secondary))
        .child(row.label.clone())
        .children(hint)
        .when_some(turns, |words, (on, set)| {
            words
                .cursor_pointer()
                .on_click(move |_, window, cx| set(on, window, cx))
        })
        .into_any_element()
}

/// The line of a row: its sign, its words and its control, which goes under the words where there is no room.
fn line(row: &Row, least: Pixels, cx: &App) -> Stateful<Div> {
    let p = palette(cx);
    let line = row_start()
        .id(mark_of(&row.key))
        .role(Role::Group)
        .aria_label(row.label.clone())
        .relative()
        .flex_wrap()
        .items_center()
        .min_h(least)
        .gap_x(px(16.))
        .gap_y(px(8.))
        .px(px(16.))
        .py(px(10.));
    with_mark(line, &mark_of(&row.key), tokens(cx))
        .children(row.sign.map(|sign| icon(sign).size(px(18.)).flex_none()))
        .child(words(row, &p))
        .children(controls(row))
}

impl SettingsTab {
    /// `row` on a card of its own.
    pub(super) fn own_row(&self, row: &Row, cx: &Context<Self>) -> AnyElement {
        let p = palette(cx);
        let open = !row.folds || self.unfolded.contains(&row.key);
        let mut title = line(row, ROW, cx);
        if row.folds {
            let sign = if open {
                IconName::ChevronUp
            } else {
                IconName::ChevronDown
            };
            let (key, hover, ring) = (row.key.clone(), p.control_secondary, p.accent);
            title = title
                .role(Role::Button)
                .aria_expanded(open)
                .tab_index(0)
                .rounded(RADIUS)
                .border_1()
                .border_color(transparent_black())
                .hover(move |style| style.bg(hover))
                .focus_visible(move |style| style.border_color(ring))
                .child(icon(sign).size(px(12.)).flex_none().text_color(p.text_secondary))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.unfolded.remove(&key) {
                        this.unfolded.insert(key.clone());
                    }
                    cx.notify();
                }));
        }
        let inside = open.then(|| {
            row.inside.iter().map(|inner| {
                div()
                    .border_t_1()
                    .border_color(p.divider)
                    // Level with the words of the card's title.
                    .when(row.sign.is_some(), |inner| inner.ps(8.5))
                    .child(line(inner, INNER, cx).test_support())
            })
        });
        card(&p)
            .flex_none()
            .w_full()
            .overflow_hidden()
            .child(title.test_support())
            .children(inside.into_iter().flatten())
            .into_any_element()
    }
}
