//! Choosing the columns of a list from all there are: the fixed ones, and every property Windows knows. All of them on
//! one side, to look through or to search, and those shown on the other, in their order.
//!
//! The dialog opens at once. Windows' properties, more than a thousand, come when they are read.

use crate::properties::title_of;
use fg_properties::{Section, place_of};
use fg_theme::{FilesPalette, palette};
use glint_core::props::{self, Known};
use glint_explorer::core_bridge::{self, Call, CallError};
use glint_explorer::explorer::{self, Tab};
use glint_explorer::state;
use glint_kit::i18n::{self, is_rtl};
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_model::collate::sort_key;
use glint_model::columns::{BIN_COLUMNS, ColumnId, RESULTS_COLUMNS, moved, offered};
use glint_model::props::{ON_DISK, PropId};
use glint_model::store::Settings;
use glint_views::dialogs::{self, cancel_button, main_action};
use gpui_kit::component::tooltip::Tooltip;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

/// How wide the dialog is.
const WIDTH: Pixels = px(720.);
/// How tall its two lists are.
const LISTS: Pixels = px(400.);
/// How wide the list of what is shown is.
const SHOWN: Pixels = px(280.);
/// How tall a line of either is.
const LINE: Pixels = px(32.);
/// The line where a dragged column would go.
const GAP_LINE: Pixels = px(2.);

/// Windows' property for the name of an item, which every list shows anyway.
const NAME: &str = "System.ItemNameDisplay";

/// The properties Windows knows, being read.
pub(crate) type Reading = Call<Arc<[Known]>, CallError>;

/// Which column. A property Windows knows gets its [`ColumnId`] once it is chosen: a run keeps those names for good, and
/// not as many as Windows has.
#[derive(Clone)]
enum Which {
    Id(ColumnId),
    /// The property that programs call this.
    Named(SharedString),
}

impl Which {
    fn id(&self) -> Option<ColumnId> {
        match self {
            Self::Id(id) => Some(*id),
            Self::Named(name) => ColumnId::of_windows(name),
        }
    }

    fn is(&self, id: ColumnId) -> bool {
        match self {
            Self::Id(own) => *own == id,
            Self::Named(name) => id.as_str() == name.as_ref(),
        }
    }

    /// What programs call it. None for a fixed one.
    fn name(&self) -> Option<&SharedString> {
        match self {
            Self::Id(_) => None,
            Self::Named(name) => Some(name),
        }
    }
}

/// A column there is.
struct Choice {
    which: Which,
    label: SharedString,
    /// Another one is called the same.
    twin: bool,
}

/// Some of the columns, under a title that folds them.
struct Part {
    title: SharedString,
    choices: Vec<Choice>,
}

/// A line of the list of all columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    /// The title of this part.
    Part(usize),
    /// Of this part, this column.
    Choice(usize, usize),
}

/// A column that is dragged, and what follows the pointer then.
#[derive(Clone)]
struct Dragged {
    which: Which,
    label: SharedString,
}

impl Render for Dragged {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        row_start()
            .h(LINE)
            .max_w(SHOWN)
            .px(px(12.))
            .rounded(px(4.))
            .border_1()
            .border_color(p.card_stroke)
            .bg(theme::tokens(cx).popover)
            .text_size(theme::size::SM)
            .text_color(p.text)
            .child(div().min_w_0().truncate().child(self.label.clone()))
    }
}

/// The dialog.
pub struct ChooseColumns {
    /// The columns shown, in their order.
    shown: Vec<ColumnId>,
    /// The one of them the keys are at.
    at: usize,
    /// What the place shows when nobody has chosen.
    usual: Vec<ColumnId>,
    fixed: Vec<ColumnId>,
    parts: Vec<Part>,
    /// The parts that are unfolded, by their titles: more of them come later.
    open: HashSet<SharedString>,
    lines: Vec<Line>,
    /// The line the keys are at.
    line: usize,
    /// Windows' properties aren't read yet.
    reading: bool,
    search: Entity<InputState>,
    all: FocusHandle,
    all_scroll: UniformListScrollHandle,
    chosen: FocusHandle,
    chosen_scroll: ScrollHandle,
    /// The gap a dragged column would go into: before the one of this number, or after the last.
    gap: Option<usize>,
    _subscriptions: [Subscription; 1],
}

/// What `tab` shows when nobody has chosen.
fn usual(tab: &Tab, cx: &App) -> Vec<ColumnId> {
    if tab.find.is_some() {
        RESULTS_COLUMNS.to_vec()
    } else if tab.location.is_recycle_bin() {
        BIN_COLUMNS.to_vec()
    } else if state::settings(cx).folder.per_folder_views {
        tab.kind.def().columns.to_vec()
    } else {
        Settings::default().list_columns
    }
}

/// Opens the dialog for the active tab's list.
pub fn open(window: &mut Window, cx: &mut App) {
    let explorer = explorer::explorer(cx);
    let Some(tab) = explorer.read(cx).active_tab() else {
        return;
    };
    let (shown, usual) = (tab.columns.clone(), usual(tab, cx));
    let bin = tab.location.is_recycle_bin() && tab.find.is_none();
    let reading = core_bridge::call(async { Ok(props::catalog().await) });
    open_with(shown, usual, bin, reading, window, cx);
}

/// [`open`] for a list that shows `shown`, in the Recycle Bin or not, with what reads Windows' properties given.
pub(crate) fn open_with(
    shown: Vec<ColumnId>,
    usual: Vec<ColumnId>,
    bin: bool,
    reading: Reading,
    window: &mut Window,
    cx: &mut App,
) -> Entity<ChooseColumns> {
    let view = cx.new(|cx| ChooseColumns::new(shown, usual, offered(bin), reading, window, cx));
    dialogs::show(window, cx, t!("Choose columns"), WIDTH, view.clone());
    let search = view.read(cx).search.clone();
    search.update(cx, |search, cx| search.focus(window, cx));
    view
}

/// The parts there are: the `fixed` columns, then Windows' as the page "Details" of the properties divides them, and
/// what isn't there under "Other".
fn parts(fixed: &[ColumnId], known: &[Known]) -> Vec<Part> {
    let mut by_section: Vec<(Section, Vec<(usize, Choice)>)> = Vec::new();
    let mut other = Vec::new();
    // What isn't Windows' and says something everywhere.
    let mut ours = Vec::new();
    for known in known {
        // Windows has properties of its own for some of the fixed ones.
        if ColumnId::own_of_windows(&known.name).is_some() || known.name == NAME {
            continue;
        }
        // One without a dot is no property once it is read back from the settings.
        if !known.name.contains('.') || !PropId::is_name(&known.name) {
            continue;
        }
        let choice = Choice {
            which: Which::Named(known.name.clone().into()),
            label: known.label.clone().into(),
            twin: false,
        };
        if known.name == ON_DISK {
            ours.push(choice);
            continue;
        }
        let Some((section, place)) = place_of(&known.name) else {
            other.push(choice);
            continue;
        };
        match by_section.iter_mut().find(|(one, _)| *one == section) {
            Some((_, choices)) => choices.push((place, choice)),
            None => by_section.push((section, vec![(place, choice)])),
        }
    }
    let first = |choices: &[(usize, Choice)]| choices.iter().map(|(place, _)| *place).min();
    by_section.sort_by_key(|(_, choices)| first(choices));
    other.sort_by_cached_key(|choice| sort_key(&choice.label));
    let fixed = fixed.iter().map(|&id| Choice {
        which: Which::Id(id),
        label: i18n::translate(id.def().label),
        twin: false,
    });
    let mut parts = vec![Part {
        title: t!("Columns"),
        choices: fixed.chain(ours).collect(),
    }];
    parts.extend(by_section.into_iter().map(|(section, mut choices)| {
        choices.sort_by_key(|(place, _)| *place);
        Part {
            title: title_of(section).1,
            choices: choices.into_iter().map(|(_, choice)| choice).collect(),
        }
    }));
    if !other.is_empty() {
        parts.push(Part {
            title: t!("Other"),
            choices: other,
        });
    }
    let mut called: HashMap<SharedString, usize> = HashMap::new();
    for choice in parts.iter().flat_map(|part| &part.choices) {
        *called.entry(choice.label.clone()).or_default() += 1;
    }
    for choice in parts.iter_mut().flat_map(|part| &mut part.choices) {
        choice.twin = called.get(&choice.label).is_some_and(|times| *times > 1);
    }
    parts
}

/// Whether the column is what all of `words`, in small letters, are about.
fn is_about(choice: &Choice, words: &[String]) -> bool {
    let label = choice.label.to_lowercase();
    let name = choice.which.name().map(|name| name.to_lowercase()).unwrap_or_default();
    words.iter().all(|word| label.contains(word) || name.contains(word))
}

impl ChooseColumns {
    fn new(
        shown: Vec<ColumnId>,
        usual: Vec<ColumnId>,
        fixed: Vec<ColumnId>,
        reading: Reading,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Search columns")));
        let typed = cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.line = 0;
                this.all_scroll.scroll_to_item(0, ScrollStrategy::Top);
                this.lay_out(cx);
            }
        });
        cx.spawn(async move |this, cx| {
            let known = reading.await.unwrap_or_default();
            this.update(cx, |this, cx| {
                this.reading = false;
                this.parts = parts(&this.fixed, &known);
                this.lay_out(cx);
            })
            .ok();
        })
        .detach();
        let parts = parts(&fixed, &[]);
        let mut this = Self {
            shown,
            at: 0,
            usual,
            fixed,
            open: parts.iter().map(|part| part.title.clone()).collect(),
            parts,
            lines: Vec::new(),
            line: 0,
            reading: true,
            search,
            all: cx.focus_handle().tab_stop(true),
            all_scroll: UniformListScrollHandle::new(),
            chosen: cx.focus_handle().tab_stop(true),
            chosen_scroll: ScrollHandle::new(),
            gap: None,
            _subscriptions: [typed],
        };
        this.lay_out(cx);
        this
    }

    /// What is typed, in small letters.
    fn words(&self, cx: &App) -> Vec<String> {
        let typed = self.search.read(cx).value();
        typed.split_whitespace().map(str::to_lowercase).collect()
    }

    /// Lists the lines anew: what is unfolded, or while something is typed all that it is about.
    fn lay_out(&mut self, cx: &mut Context<Self>) {
        let words = self.words(cx);
        self.lines.clear();
        for (at, part) in self.parts.iter().enumerate() {
            let found = |(_, choice): &(usize, &Choice)| is_about(choice, &words);
            let choices: Vec<usize> = part.choices.iter().enumerate().filter(found).map(|(n, _)| n).collect();
            if choices.is_empty() {
                continue;
            }
            self.lines.push(Line::Part(at));
            if !words.is_empty() || self.open.contains(&part.title) {
                self.lines.extend(choices.into_iter().map(|n| Line::Choice(at, n)));
            }
        }
        self.line = self.line.min(self.lines.len().saturating_sub(1));
        cx.notify();
    }

    fn choice(&self, part: usize, at: usize) -> Option<&Choice> {
        self.parts.get(part)?.choices.get(at)
    }

    /// What the column is called.
    fn label(&self, id: ColumnId) -> SharedString {
        let choices = self.parts.iter().flat_map(|part| &part.choices);
        match (choices.into_iter().find(|choice| choice.which.is(id)), id) {
            (Some(choice), _) => choice.label.clone(),
            // Windows hasn't said it yet, or doesn't know it any more.
            (None, ColumnId::Property(prop)) => prop.name().into(),
            (None, _) => i18n::translate(id.def().label),
        }
    }

    /// Shows the column behind the others, or doesn't any more. The last one stays.
    fn switch(&mut self, id: ColumnId, cx: &mut Context<Self>) {
        match self.shown.iter().position(|one| *one == id) {
            Some(at) => self.remove(at, cx),
            None => self.put(id, self.shown.len(), cx),
        }
    }

    fn remove(&mut self, at: usize, cx: &mut Context<Self>) {
        if at < self.shown.len() && self.shown.len() > 1 {
            self.shown.remove(at);
            self.at = self.at.min(self.shown.len() - 1);
            cx.notify();
        }
    }

    /// Puts the column into the gap before the one at `gap`, or behind the last.
    fn put(&mut self, id: ColumnId, gap: usize, cx: &mut Context<Self>) {
        if self.shown.contains(&id) {
            self.shown = moved(&self.shown, id, self.shown.get(gap).copied());
        } else {
            self.shown.insert(gap.min(self.shown.len()), id);
        }
        self.at = self.shown.iter().position(|one| *one == id).unwrap_or(0);
        self.chosen_scroll.scroll_to_item(self.at);
        cx.notify();
    }

    fn fold(&mut self, part: usize, open: bool, cx: &mut Context<Self>) {
        let Some(title) = self.parts.get(part).map(|part| part.title.clone()) else {
            return;
        };
        if open {
            self.open.insert(title);
        } else {
            self.open.remove(&title);
        }
        self.lay_out(cx);
    }

    /// Whether the part's columns are listed.
    fn is_open(&self, part: usize, cx: &App) -> bool {
        !self.words(cx).is_empty() || self.parts.get(part).is_some_and(|part| self.open.contains(&part.title))
    }

    /// What a click on the line, or the space bar, does.
    fn press(&mut self, line: Line, cx: &mut Context<Self>) {
        match line {
            Line::Part(part) => self.fold(part, !self.is_open(part, cx), cx),
            Line::Choice(part, at) => {
                if let Some(id) = self.choice(part, at).and_then(|choice| choice.which.id()) {
                    self.switch(id, cx);
                }
            }
        }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.shown.clone();
        window.close_dialog(cx);
        explorer::explorer(cx).update(cx, |explorer, cx| explorer.set_columns(shown, cx));
    }

    /// The keys in the list of all columns.
    fn key_in_all(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() || self.lines.is_empty() {
            return;
        }
        let key = event.keystroke.key.as_str();
        let on = self.lines.get(self.line).copied();
        let (back, forth) = if is_rtl() { ("right", "left") } else { ("left", "right") };
        if let Some(to) = step(key, self.line, self.lines.len()) {
            self.line = to;
            self.all_scroll.scroll_to_item(to, ScrollStrategy::Nearest);
            cx.notify();
        } else if let ("space", Some(line)) = (key, on) {
            self.press(line, cx);
        } else if let (true, Some(Line::Part(part))) = (key == back || key == forth, on) {
            self.fold(part, key == forth, cx);
        } else if let (true, Some(Line::Choice(part, _))) = (key == back, on) {
            // To the title over it.
            self.line = self
                .lines
                .iter()
                .position(|line| *line == Line::Part(part))
                .unwrap_or(0);
            self.all_scroll.scroll_to_item(self.line, ScrollStrategy::Nearest);
            cx.notify();
        } else {
            return;
        }
        cx.stop_propagation();
    }

    /// The keys in the list of what is shown.
    fn key_in_shown(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (key, modifiers) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        let id = self.shown.get(self.at).copied();
        if modifiers == Modifiers::alt() {
            let gap = match key {
                "up" => self.at.checked_sub(1),
                "down" if self.at + 1 < self.shown.len() => Some(self.at + 2),
                "down" => None,
                _ => return,
            };
            if let (Some(gap), Some(id)) = (gap, id) {
                self.put(id, gap, cx);
            }
        } else if modifiers.modified() {
            return;
        } else if let Some(to) = step(key, self.at, self.shown.len()) {
            self.at = to;
            self.chosen_scroll.scroll_to_item(to);
            cx.notify();
        } else if key == "delete" {
            self.remove(self.at, cx);
        } else {
            return;
        }
        cx.stop_propagation();
    }

    /// A column is dragged somewhere: over the list of what is shown it finds its gap.
    fn over_shown(&mut self, event: &DragMoveEvent<Dragged>, cx: &mut Context<Self>) {
        let at = event.event.position;
        let gap = event.bounds.contains(&at).then(|| {
            let y = at.y - self.chosen_scroll.offset().y;
            let bounds = |n| self.chosen_scroll.bounds_for_item(n);
            let above = |line: Bounds<Pixels>| y < line.center().y;
            let before = (0..self.shown.len()).find(|n| bounds(*n).is_some_and(above));
            before.unwrap_or(self.shown.len())
        });
        if self.gap != gap {
            self.gap = gap;
            cx.notify();
        }
    }

    /// A line of either list, before what is in it.
    fn line(id: impl Into<ElementId>, lit: bool, p: &FilesPalette) -> Stateful<Div> {
        let hover = p.subtle_secondary;
        row_start()
            .id(id)
            .h(LINE)
            .w_full()
            .flex_none()
            .px(px(8.))
            .gap(px(8.))
            .rounded(px(4.))
            .border_1()
            .border_color(if lit { p.accent } else { transparent_black() })
            .hover(move |style| style.bg(hover))
    }

    fn part_line(&self, n: usize, part: usize, lit: bool, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let Some(one) = self.parts.get(part) else {
            return div().into_any_element();
        };
        let open = self.is_open(part, cx);
        let chevron = match (open, is_rtl()) {
            (true, _) => IconName::ChevronDown,
            (false, false) => IconName::ChevronRight,
            (false, true) => IconName::ChevronLeft,
        };
        Self::line(("fg-columns-line", n), lit, p)
            .role(Role::TreeItem)
            .aria_label(one.title.clone())
            .aria_expanded(open)
            .child(icon(chevron).size(px(16.)).flex_none().text_color(p.text_secondary))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(one.title.clone()),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.click(n, window, cx)))
            .test_support()
            .into_any_element()
    }

    fn choice_line(&self, n: usize, choice: &Choice, lit: bool, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let on = self.shown.iter().any(|id| choice.which.is(*id));
        let words = self.words(cx);
        let by_name = !words.is_empty() && {
            let label = choice.label.to_lowercase();
            !words.iter().all(|word| label.contains(word))
        };
        let more = choice.which.name().filter(|_| choice.twin || by_name).cloned();
        let said: SharedString = match &more {
            Some(name) => format!("{}, {name}", choice.label).into(),
            None => choice.label.clone(),
        };
        let dragged = Dragged {
            which: choice.which.clone(),
            label: choice.label.clone(),
        };
        Self::line(("fg-columns-line", n), lit, p)
            .role(Role::TreeItem)
            .aria_label(said)
            .aria_selected(on)
            .child(div().size(px(16.)).flex_none())
            .child(
                div()
                    .size(px(16.))
                    .flex_none()
                    .when(on, |mark| mark.child(icon(IconName::Check).size(px(16.)))),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_shrink_0()
                    .max_w_full()
                    .truncate()
                    .child(choice.label.clone()),
            )
            .children(more.map(|name| {
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(theme::size::XS)
                    .text_color(p.text_secondary)
                    .child(name)
            }))
            .when_some(choice.which.name().cloned(), |line, name| {
                line.tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
            })
            .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
            .on_click(cx.listener(move |this, _, window, cx| this.click(n, window, cx)))
            .test_support()
            .into_any_element()
    }

    /// The line `n` of the list of all columns was clicked.
    fn click(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.all, cx);
        self.line = n;
        if let Some(line) = self.lines.get(n).copied() {
            self.press(line, cx);
        }
    }

    /// The lines in `range` of the list of all columns.
    fn lines_of(&self, range: Range<usize>, window: &Window, cx: &Context<Self>) -> Vec<AnyElement> {
        let p = palette(cx);
        let keys = self.all.is_focused(window);
        let one = |n: usize| {
            let lit = keys && self.line == n;
            match *self.lines.get(n)? {
                Line::Part(part) => Some(self.part_line(n, part, lit, &p, cx)),
                Line::Choice(part, at) => Some(self.choice_line(n, self.choice(part, at)?, lit, &p, cx)),
            }
        };
        range.filter_map(one).collect()
    }

    /// What there is below the list of all columns: that more come, or that nothing is called so.
    fn told(&self, p: &FilesPalette, cx: &App) -> Option<AnyElement> {
        let said = if self.reading {
            t!("Loading…")
        } else if self.lines.is_empty() {
            t!(
                "No column has “{words}” in it",
                words = self.search.read(cx).value().trim()
            )
        } else {
            return None;
        };
        let line = div()
            .id("fg-columns-told")
            .role(Role::Status)
            .aria_label(said.clone())
            .test_support()
            .flex_none()
            .p(px(8.))
            .text_start()
            .text_color(p.text_secondary)
            .child(said);
        Some(line.into_any_element())
    }

    fn all_columns(&self, p: &FilesPalette, cx: &mut Context<Self>) -> AnyElement {
        let lines = uniform_list(
            "fg-columns-lines",
            self.lines.len(),
            cx.processor(|this, range: Range<usize>, window, cx| this.lines_of(range, window, cx)),
        );
        col()
            .flex_1()
            .min_w_0()
            .h_full()
            .gap(px(8.))
            .child(
                Input::new(&self.search)
                    .cleanable(true)
                    .prefix(icon(IconName::Search).size_4())
                    .aria_label(t!("Search columns")),
            )
            .child(
                div()
                    .id("fg-columns-all")
                    .role(Role::Tree)
                    .aria_label(t!("All columns"))
                    .track_focus(&self.all)
                    .on_key_down(cx.listener(Self::key_in_all))
                    .test_support()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(p.card_stroke)
                    .child(lines.track_scroll(&self.all_scroll).size_full())
                    .vertical_scrollbar(&self.all_scroll),
            )
            .children(self.told(p, cx))
            .into_any_element()
    }

    fn shown_line(&self, at: usize, id: ColumnId, lit: bool, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let label = self.label(id);
        let dragged = Dragged {
            which: Which::Id(id),
            label: label.clone(),
        };
        let gap = |line: Div| {
            line.absolute()
                .left_0()
                .right_0()
                .h(GAP_LINE)
                .rounded(GAP_LINE / 2.)
                .bg(p.accent)
        };
        let last = at + 1 == self.shown.len();
        Self::line(("fg-columns-shown", at), lit, p)
            .role(Role::ListBoxOption)
            .aria_label(label.clone())
            .aria_selected(self.at == at)
            .relative()
            .child(
                icon(IconName::GripVertical)
                    .size(px(16.))
                    .flex_none()
                    .text_color(p.text_secondary),
            )
            .child(div().flex_1().min_w_0().truncate().text_start().child(label.clone()))
            .child(
                Button::new(("fg-columns-remove", at))
                    .ghost()
                    .xsmall()
                    .icon(IconName::X)
                    .accessibility_label(t!("Remove {name}", name = label))
                    .tooltip(t!("Remove"))
                    .tab_stop(false)
                    .disabled(self.shown.len() == 1)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.remove(at, cx);
                    })),
            )
            .when(self.gap == Some(at), |line| line.child(gap(div()).top_0()))
            .when(last && self.gap == Some(at + 1), |line| {
                line.child(gap(div()).bottom_0())
            })
            .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
            .on_click(cx.listener(move |this, _, window, cx| {
                window.focus(&this.chosen, cx);
                this.at = at;
                cx.notify();
            }))
            .test_support()
            .into_any_element()
    }

    fn shown_columns(&self, p: &FilesPalette, window: &Window, cx: &Context<Self>) -> AnyElement {
        let keys = self.chosen.is_focused(window);
        let lines = self.shown.iter().enumerate();
        let lines = lines.map(|(at, id)| self.shown_line(at, *id, keys && self.at == at, p, cx));
        col()
            .w(SHOWN)
            .flex_none()
            .h_full()
            .gap(px(8.))
            .child(
                row_start()
                    .h(px(32.))
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t!("Shown, in this order")),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(p.card_stroke)
                    .child(
                        col()
                            .id("fg-columns-chosen")
                            .role(Role::ListBox)
                            .aria_label(t!("Shown, in this order"))
                            .aria_description(t!("Alt+Up and Alt+Down move a column, Delete removes it"))
                            .track_focus(&self.chosen)
                            .on_key_down(cx.listener(Self::key_in_shown))
                            .test_support()
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.chosen_scroll)
                            .on_drag_move(cx.listener(|this, event, _, cx| this.over_shown(event, cx)))
                            .on_drop(cx.listener(|this, dragged: &Dragged, _, cx| {
                                if let (Some(gap), Some(id)) = (this.gap.take(), dragged.which.id()) {
                                    this.put(id, gap, cx);
                                }
                            }))
                            .children(lines),
                    )
                    .vertical_scrollbar(&self.chosen_scroll),
            )
            .into_any_element()
    }
}

/// Where the arrows, Home and End bring the keys from the line `at` of `count`. None for another key.
fn step(key: &str, at: usize, count: usize) -> Option<usize> {
    let last = count.saturating_sub(1);
    match key {
        "up" => Some(at.saturating_sub(1)),
        "down" => Some((at + 1).min(last)),
        "home" => Some(0),
        "end" => Some(last),
        "pageup" => Some(at.saturating_sub(10)),
        "pagedown" => Some((at + 10).min(last)),
        _ => None,
    }
}

impl Render for ChooseColumns {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !cx.has_active_drag() {
            self.gap = None;
        }
        main_action(cx, true, Self::save);
        let p = palette(cx);
        let all = self.all_columns(&p, cx);
        col()
            .id("fg-choose-columns")
            .role(Role::Group)
            .aria_label(t!("Choose columns"))
            .test_support()
            .gap(px(16.))
            .text_size(theme::size::SM)
            .text_color(p.text)
            // The dialog layer is outside the window's tree, so the start-aligned text is set here too.
            .text_start()
            .child(
                row_start()
                    .items_start()
                    .h(LISTS)
                    .gap(px(16.))
                    .child(all)
                    .child(self.shown_columns(&p, window, cx)),
            )
            .child(
                row_start()
                    .gap(px(8.))
                    .child(
                        Button::new("fg-columns-usual")
                            .label(t!("Restore defaults"))
                            .disabled(self.shown == self.usual)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.shown = this.usual.clone();
                                this.at = 0;
                                cx.notify();
                            })),
                    )
                    .child(div().flex_1())
                    .child(cancel_button("fg-columns-cancel"))
                    .child(
                        Button::new("fg-columns-save")
                            .primary()
                            .label(t!("Save"))
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
    }
}

#[cfg(test)]
impl ChooseColumns {
    /// The columns shown, in their order.
    pub(crate) fn shown(&self) -> &[ColumnId] {
        &self.shown
    }

    /// The columns listed, by what they are called.
    pub(crate) fn listed(&self) -> Vec<SharedString> {
        let labels = self.lines.iter().filter_map(|line| match *line {
            Line::Part(_) => None,
            Line::Choice(part, at) => self.choice(part, at).map(|choice| choice.label.clone()),
        });
        labels.collect()
    }

    /// The box to search in.
    pub(crate) fn search(&self) -> &Entity<InputState> {
        &self.search
    }

    /// Whom the keys go to: all columns, or those shown.
    pub(crate) fn keys(&self) -> [&FocusHandle; 2] {
        [&self.all, &self.chosen]
    }
}
