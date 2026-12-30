//! The bar over the rows that says which of them are shown.

use fg_database::{Condition, Table, Test};
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use std::sync::Arc;
use std::time::Duration;

/// How long after the last key the rows are asked for.
const PAUSE: Duration = Duration::from_millis(300);

/// The tests on offer, in this order.
const TESTS: [Test; 11] = [
    Test::Contains,
    Test::ContainsNot,
    Test::Is,
    Test::IsNot,
    Test::Begins,
    Test::Ends,
    Test::Less,
    Test::More,
    Test::IsNull,
    Test::IsNotNull,
    Test::Sql,
];

fn name_of(test: Test) -> SharedString {
    match test {
        Test::Contains => t!("contains"),
        Test::ContainsNot => t!("doesn't contain"),
        Test::Is => t!("is"),
        Test::IsNot => t!("isn't"),
        Test::Begins => t!("begins with"),
        Test::Ends => t!("ends with"),
        Test::Less => t!("is less than"),
        Test::More => t!("is more than"),
        Test::IsNull => t!("is NULL"),
        Test::IsNotNull => t!("isn't NULL"),
        Test::Sql => t!("condition in SQL"),
    }
}

/// The conditions changed.
pub(super) struct Changed;

/// The bar.
pub(crate) struct Filter {
    table: Arc<Table>,
    /// Conditions that are done, and shown as such.
    kept: Vec<Condition>,
    column: Entity<SelectState<Vec<SharedString>>>,
    test: Entity<SelectState<Vec<SharedString>>>,
    value: Entity<InputState>,
    typing: Option<Task<()>>,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<Changed> for Filter {}

impl Filter {
    pub(super) fn new(table: Arc<Table>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let columns: Vec<SharedString> = std::iter::once(t!("Any column"))
            .chain(table.columns.iter().map(|column| column.name.clone().into()))
            .collect();
        let first = Some(IndexPath::default());
        let column = cx.new(|cx| SelectState::new(columns, first, window, cx));
        let tests: Vec<SharedString> = TESTS.into_iter().map(name_of).collect();
        let test = cx.new(|cx| SelectState::new(tests, first, window, cx));
        let value = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Filter rows…")));
        let subscriptions = [
            cx.subscribe(&column, |this, _, _: &SelectEvent<Vec<SharedString>>, cx| {
                this.changed(cx);
            }),
            cx.subscribe(&test, |this, _, _: &SelectEvent<Vec<SharedString>>, cx| {
                this.changed(cx);
            }),
            cx.subscribe_in(&value, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => this.typed(cx),
                InputEvent::PressEnter { .. } => this.keep(window, cx),
                _ => {}
            }),
        ];
        Self {
            table,
            kept: Vec::new(),
            column,
            test,
            value,
            typing: None,
            _subscriptions: subscriptions,
        }
    }

    /// Everything the rows shown have to meet.
    pub(super) fn conditions(&self, cx: &App) -> Vec<Condition> {
        self.kept.iter().cloned().chain(self.typed_one(cx)).collect()
    }

    /// The box that a value is typed into.
    pub(crate) fn value(&self) -> &Entity<InputState> {
        &self.value
    }

    fn chosen_test(&self, cx: &App) -> Test {
        let at = self.test.read(cx).selected_index(cx).map_or(0, |at| at.row);
        TESTS.get(at).copied().unwrap_or(Test::Contains)
    }

    /// The condition that is being typed, if it is one yet.
    fn typed_one(&self, cx: &App) -> Option<Condition> {
        let test = self.chosen_test(cx);
        let value = self.value.read(cx).value().to_string();
        if test.takes_a_value() && value.trim().is_empty() {
            return None;
        }
        let at = self.column.read(cx).selected_index(cx).map_or(0, |at| at.row);
        Some(Condition {
            column: if test == Test::Sql { None } else { at.checked_sub(1) },
            test,
            value,
        })
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        self.typing = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            this.update(cx, Self::changed).ok();
        }));
        cx.notify();
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.typing = None;
        cx.emit(Changed);
        cx.notify();
    }

    /// Keeps the condition that was typed, and makes room for another.
    fn keep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(condition) = self.typed_one(cx) {
            self.kept.push(condition);
            let first = Some(IndexPath::default());
            self.value.update(cx, |value, cx| value.set_value("", window, cx));
            self.test
                .update(cx, |test, cx| test.set_selected_index(first, window, cx));
            self.column
                .update(cx, |column, cx| column.set_selected_index(first, window, cx));
            self.changed(cx);
        }
    }

    /// Leaves out no rows any more.
    pub(super) fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.kept.clear();
        let first = Some(IndexPath::default());
        self.value.update(cx, |value, cx| value.set_value("", window, cx));
        // Some tests take no value, so one alone leaves rows out.
        self.test
            .update(cx, |test, cx| test.set_selected_index(first, window, cx));
        self.changed(cx);
    }

    /// Adds `condition` to those that are done.
    pub(super) fn add(&mut self, condition: Condition, cx: &mut Context<Self>) {
        if !self.kept.contains(&condition) {
            self.kept.push(condition);
            self.changed(cx);
        }
    }

    /// A condition in words.
    fn said(&self, condition: &Condition) -> SharedString {
        if condition.test == Test::Sql {
            return condition.value.clone().into();
        }
        let column = condition
            .column
            .and_then(|at| self.table.columns.get(at))
            .map_or_else(|| t!("Any column"), |column| column.name.clone().into());
        let test = name_of(condition.test);
        if condition.test.takes_a_value() {
            t!(
                "{column} {test} “{value}”",
                column = column,
                test = test,
                value = condition.value.clone()
            )
        } else {
            format!("{column} {test}").into()
        }
    }
}

impl Render for Filter {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = theme::tokens(cx);
        let (border, muted) = (tokens.border, tokens.muted);
        let test = self.chosen_test(cx);
        let chips = self.kept.iter().enumerate().map(|(at, condition)| {
            let said = self.said(condition);
            row_start()
                .h(px(24.))
                .max_w(px(320.))
                .ps(2.)
                .rounded(px(4.))
                .border_1()
                .border_color(border)
                .bg(muted)
                .text_size(theme::size::XS)
                .child(div().min_w_0().truncate().child(isolate(said.clone())))
                .child(
                    Button::new(("fg-database-condition", at))
                        .ghost()
                        .xsmall()
                        .icon(IconName::X)
                        .accessibility_label(t!("Remove the condition {condition}", condition = said))
                        .tooltip(t!("Remove"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.kept.remove(at);
                            this.changed(cx);
                        })),
                )
        });
        let kept = (!self.kept.is_empty()).then(|| row_start().flex_wrap().gap(px(6.)).children(chips));
        col()
            .id("fg-database-filter")
            .role(Role::Search)
            .aria_label(t!("Filter"))
            .test_support()
            .flex_none()
            .p(px(8.))
            .gap(px(6.))
            .children(kept)
            .child(
                row_start()
                    .gap(px(6.))
                    .when(test != Test::Sql, |bar| {
                        bar.child(
                            div()
                                .w(px(150.))
                                .flex_none()
                                .child(Select::new(&self.column).small().accessibility_label(t!("Column"))),
                        )
                    })
                    .child(
                        div()
                            .w(px(150.))
                            .flex_none()
                            .child(Select::new(&self.test).small().accessibility_label(t!("Condition"))),
                    )
                    .child(
                        div().flex_1().min_w(px(80.)).child(
                            Input::new(&self.value)
                                .small()
                                .cleanable(true)
                                .disabled(!test.takes_a_value())
                                .aria_label(t!("Value")),
                        ),
                    )
                    .child(
                        Button::new("fg-database-and")
                            .ghost()
                            .small()
                            .icon(IconName::Plus)
                            .accessibility_label(t!("Add another condition"))
                            .tooltip(t!("Add another condition"))
                            .disabled(self.typed_one(cx).is_none())
                            .on_click(cx.listener(|this, _, window, cx| this.keep(window, cx))),
                    ),
            )
    }
}
