//! The dialog for the rules of a folder: a list of them, a form for one, and a preview of what they would do.

use super::words::{self, MB};
use super::{carry_out_asked, keep, leave, steps};
use crate::parts::{group, note, warning_line};
use fg_rules::{Action, Age, AtThem, Becomes, Conditions, File, Folder, Kind, Refused, Rule, Size, Step};
use fg_views::check_box::check_box;
use glint_explorer::core_bridge;
use glint_explorer::explorer::Tidied;
use glint_explorer::platform::pickers;
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_model::format::{now_ms, plural};
use glint_model::paths::{base_name, into_text};
use glint_views::dialogs::action_run::{Choice, Choices};
use glint_views::dialogs::batch_rename::{Item, name_by, strange_token};
use glint_views::dialogs::{self, last_line, main_action};
use std::collections::HashSet;
use std::ops::Range as Lines;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// How high a file's line in the preview is.
const LINE: Pixels = px(44.);

/// How many lines the preview has room for before it scrolls.
const MOST_LINES: usize = 8;

/// Which part of it is shown.
pub(crate) enum Page {
    /// All rules.
    List,
    /// One of them, to change or to add.
    Form(Box<Form>),
    /// What they would do.
    Preview(Preview),
}

/// Whether a number is asked for, and on which side of it a file has to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Range {
    Any,
    Above,
    Below,
}

/// What becomes of the files, before it is said how.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Does {
    Move,
    Rename,
    Recycle,
}

/// A rule as it is typed.
pub(crate) struct Form {
    /// Which rule it is. `None` for a new one.
    at: Option<usize>,
    pub(crate) name: Entity<InputState>,
    pub(crate) extensions: Entity<InputState>,
    pub(crate) kind: Option<Kind>,
    pub(crate) size: Range,
    pub(crate) megabytes: Entity<InputState>,
    pub(crate) age: Range,
    pub(crate) days: Entity<InputState>,
    pub(crate) does: Does,
    pub(crate) to: Option<PathBuf>,
    /// Why the folder that was chosen takes nothing.
    pub(crate) closed: Option<Refused>,
    pub(crate) pattern: Entity<InputState>,
    _typed: Vec<Subscription>,
}

/// What the rules would do.
#[derive(Default)]
pub(crate) struct Preview {
    /// Or why the folder can't be read. `None` while it is looked at.
    pub(crate) steps: Option<Result<Vec<Step>, String>>,
    /// Those that were unticked, by their place.
    left_out: HashSet<usize>,
    running: bool,
    stop: Arc<AtomicBool>,
    scroll: UniformListScrollHandle,
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

pub(crate) struct RulesDialog {
    pub(crate) folder: Folder,
    /// As they are kept.
    kept: Folder,
    pub(crate) page: Page,
    /// Why the rules couldn't be written.
    trouble: Option<SharedString>,
    /// None runs by itself as long as this is open, and until what was decided here is done.
    at_them: Option<AtThem>,
}

/// The dialog that is open.
#[cfg(test)]
struct Shown(WeakEntity<RulesDialog>);

#[cfg(test)]
impl Global for Shown {}

/// The dialog, while it is open.
#[cfg(test)]
pub(crate) fn shown(cx: &App) -> Option<Entity<RulesDialog>> {
    cx.try_global::<Shown>()?.0.upgrade()
}

/// Opens it for the rules of `folder`.
pub(super) fn show(folder: Folder, at_them: AtThem, window: &mut Window, cx: &mut App) {
    let name = into_text(folder.folder.file_name().unwrap_or(folder.folder.as_os_str()));
    let view = cx.new(|cx| {
        cx.on_release(|this: &mut RulesDialog, cx| {
            // Whoever unticked files and closed it wants them to stay.
            let stays = this.unticked();
            if !stays.is_empty() {
                leave(stays, this.at_them.take(), cx);
            }
        })
        .detach();
        RulesDialog {
            kept: folder.clone(),
            folder,
            page: Page::List,
            trouble: None,
            at_them: Some(at_them),
        }
    });
    #[cfg(test)]
    cx.set_global(Shown(view.downgrade()));
    dialogs::show(window, cx, t!("Rules for “{name}”", name = name), px(600.), view);
}

/// The extensions in `typed`, however they are written: `pdf, .docx; *.txt`.
fn extensions(typed: &str) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for one in typed.split([',', ';', ' ']) {
        let one = one.trim_start_matches(['*', '.']).to_lowercase();
        if !one.is_empty() && !all.contains(&one) {
            all.push(one);
        }
    }
    all
}

impl Form {
    fn new(at: Option<usize>, rule: Option<&Rule>, window: &mut Window, cx: &mut Context<RulesDialog>) -> Self {
        let mut typed = Vec::new();
        let mut input = |value: String, hint: &str, cx: &mut Context<RulesDialog>| {
            let hint = SharedString::from(hint.to_owned());
            let input = cx.new(|cx| InputState::new(window, cx).default_value(value).placeholder(hint));
            typed.push(cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()));
            input
        };
        let asked = rule.map(|rule| rule.conditions.clone()).unwrap_or_default();
        let (size, megabytes) = match asked.size {
            Some(Size::Above(bytes)) => (Range::Above, bytes.div_ceil(MB)),
            Some(Size::Below(bytes)) => (Range::Below, bytes.div_ceil(MB)),
            None => (Range::Any, 100),
        };
        let (age, days) = match asked.age {
            Some(Age::Above(days)) => (Range::Above, days),
            Some(Age::Below(days)) => (Range::Below, days),
            None => (Range::Any, 30),
        };
        let (does, to, pattern) = match rule.map(|rule| rule.then.clone()) {
            None => (Does::Move, None, None),
            Some(Action::Move(to)) => (Does::Move, Some(to), None),
            Some(Action::Rename(pattern)) => (Does::Rename, None, Some(pattern)),
            Some(Action::Recycle) => (Does::Recycle, None, None),
        };
        Self {
            at,
            name: input(
                asked.name,
                &t!("Part of the name, or a pattern such as {example}", example = "IMG_*"),
                cx,
            ),
            extensions: input(asked.extensions.join(", "), "pdf, docx", cx),
            kind: asked.kind,
            size,
            megabytes: input(megabytes.to_string(), "", cx),
            age,
            days: input(days.to_string(), "", cx),
            does,
            to,
            closed: None,
            pattern: input(pattern.unwrap_or_else(|| "{date} {name}".into()), "", cx),
            _typed: typed,
        }
    }

    /// The rule as it is typed, or what it lacks.
    ///
    /// # Errors
    ///
    /// What is still wrong, in words.
    fn rule(&self, cx: &App) -> Result<Rule, SharedString> {
        let text = |input: &Entity<InputState>| input.read(cx).value().trim().to_owned();
        let number = |input: &Entity<InputState>| text(input).parse::<u32>().ok();
        let size = match self.size {
            Range::Any => None,
            wanted => {
                let bytes = number(&self.megabytes).map(|megabytes| u64::from(megabytes) * MB);
                let bytes = bytes.ok_or_else(|| t!("Type how many megabytes, as a whole number"))?;
                Some(if wanted == Range::Above {
                    Size::Above(bytes)
                } else {
                    Size::Below(bytes)
                })
            }
        };
        let age = match self.age {
            Range::Any => None,
            wanted => {
                let days = number(&self.days).ok_or_else(|| t!("Type how many days, as a whole number"))?;
                Some(if wanted == Range::Above {
                    Age::Above(days)
                } else {
                    Age::Below(days)
                })
            }
        };
        let conditions = Conditions {
            name: text(&self.name),
            extensions: extensions(&text(&self.extensions)),
            kind: self.kind,
            size,
            age,
        };
        if conditions.is_empty() {
            return Err(t!(
                "Say which files it is for. A name of {all} is for all of them.",
                all = "*"
            ));
        }
        let then = match self.does {
            Does::Recycle => Action::Recycle,
            Does::Move => match self.closed {
                Some(why) => return Err(words::refused_target(why)),
                None => Action::Move(self.to.clone().ok_or_else(|| t!("Choose the folder they go to"))?),
            },
            Does::Rename => {
                let pattern = text(&self.pattern);
                if let Some(token) = strange_token(&pattern) {
                    return Err(t!("{token} can't be used here", token = token));
                }
                let sample = Item::from_path(r"C:\a.txt");
                if pattern.is_empty() || name_by(&sample, &pattern, 1, None, now_ms()).is_none() {
                    return Err(t!("This pattern makes no name that Windows takes"));
                }
                Action::Rename(pattern)
            }
        };
        Ok(Rule { conditions, then })
    }
}

impl RulesDialog {
    /// Keeps the rules as they are now. `anew` when a rule is another one.
    fn changed(&mut self, anew: bool, cx: &mut Context<Self>) {
        self.trouble = match keep(&self.kept, &self.folder, anew, cx) {
            Ok(None) => {
                self.kept = self.folder.clone();
                None
            }
            Ok(Some(now)) => {
                self.folder = now.clone();
                self.kept = now;
                Some(t!("Another window changed these rules. Here they are as they are now."))
            }
            Err(why) => Some(why.into()),
        };
        cx.notify();
    }

    pub(crate) fn edit(&mut self, at: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let rule = at.and_then(|at| self.folder.rules.get(at)).cloned();
        let form = Form::new(at, rule.as_ref(), window, cx);
        form.name.update(cx, |name, cx| name.focus(window, cx));
        self.page = Page::Form(Box::new(form));
        cx.notify();
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        let stays = self.unticked();
        if !stays.is_empty() {
            leave(stays, None, cx);
        }
        self.page = Page::List;
        cx.notify();
    }

    /// Takes the form's rule.
    fn take(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Page::Form(form) = &self.page else { return };
        let Ok(rule) = form.rule(cx) else { return };
        match form.at.and_then(|at| self.folder.rules.get_mut(at)) {
            Some(was) => *was = rule,
            None => self.folder.rules.push(rule),
        }
        self.page = Page::List;
        self.changed(true, cx);
    }

    fn step_rule(&mut self, at: usize, to: usize, cx: &mut Context<Self>) {
        if at.max(to) < self.folder.rules.len() {
            self.folder.rules.swap(at, to);
            self.changed(true, cx);
        }
    }

    fn remove(&mut self, at: usize, cx: &mut Context<Self>) {
        if at < self.folder.rules.len() {
            self.folder.rules.remove(at);
            // Rules made later aren't to run without anyone having said so.
            self.folder.by_itself &= !self.folder.rules.is_empty();
            self.changed(true, cx);
        }
    }

    fn browse(window: &mut Window, cx: &mut Context<Self>) {
        let options = pickers::Options::new()
            .title(t!("Where the files go").to_string())
            .owner(core_bridge::hwnd_of(window));
        let picked = pickers::open_folder(options);
        cx.spawn_in(window, async move |this, cx| {
            let Some(folder) = pickers::chosen(picked, cx).await.map(PathBuf::from) else {
                return;
            };
            let asked = folder.clone();
            // On a share that is asleep this takes a while.
            let closed = cx
                .background_spawn(async move { fg_rules::refused_target(&asked) })
                .await;
            this.update(cx, |this, cx| this.choose(folder, closed, cx)).ok();
        })
        .detach();
    }

    /// Has the files go to `folder`, or says why that is `closed` to them.
    pub(crate) fn choose(&mut self, folder: PathBuf, closed: Option<Refused>, cx: &mut Context<Self>) {
        if let Page::Form(form) = &mut self.page {
            form.closed = closed;
            form.to = Some(folder);
            cx.notify();
        }
    }

    /// Looks what the rules would do.
    pub(crate) fn look(&mut self, cx: &mut Context<Self>) {
        let preview = Preview::default();
        let (stop, folder) = (preview.stop.clone(), self.folder.clone());
        self.page = Page::Preview(preview);
        cx.notify();
        let (asked, halt) = (folder.clone(), stop.clone());
        let looking = cx.background_spawn(async move {
            let files: std::io::Result<Vec<File>> = fg_rules::files(&asked.folder, asked.subfolders, &halt);
            files.map(|files| asked.chosen(files, now_ms()))
        });
        cx.spawn(async move |this, cx| {
            let found = match looking.await {
                Ok(chosen) => Ok(steps(folder, chosen, cx).await),
                Err(error) => Err(error.to_string()),
            };
            this.update(cx, |this, cx| {
                // Another look may have begun since.
                if let Page::Preview(preview) = &mut this.page
                    && Arc::ptr_eq(&preview.stop, &stop)
                {
                    preview.steps = Some(found);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The steps that are ticked.
    pub(crate) fn wanted(&self) -> Vec<Step> {
        self.parted().0
    }

    /// The steps that are ticked, and the files that were unticked.
    fn parted(&self) -> (Vec<Step>, Vec<File>) {
        let (mut wanted, mut stays) = (Vec::new(), Vec::new());
        if let Page::Preview(preview) = &self.page
            && let Some(Ok(steps)) = &preview.steps
        {
            for (at, step) in steps.iter().enumerate() {
                if preview.left_out.contains(&at) {
                    stays.push(step.file.clone());
                } else if !matches!(step.becomes, Becomes::Stays(_)) {
                    wanted.push(step.clone());
                }
            }
        }
        (wanted, stays)
    }

    /// The files that were unticked, unless they are being taken care of.
    fn unticked(&self) -> Vec<File> {
        match &self.page {
            Page::Preview(preview) if !preview.running => self.parted().1,
            _ => Vec::new(),
        }
    }

    pub(crate) fn tick(&mut self, at: usize, on: bool, cx: &mut Context<Self>) {
        if let Page::Preview(preview) = &mut self.page {
            if on {
                preview.left_out.remove(&at);
            } else {
                preview.left_out.insert(at);
            }
            cx.notify();
        }
    }

    /// Does what is ticked.
    pub(crate) fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (wanted, stays) = self.parted();
        let Page::Preview(preview) = &mut self.page else { return };
        if wanted.is_empty() || preview.running {
            return;
        }
        preview.running = true;
        let at_them = self.at_them.take();
        window.close_dialog(cx);
        let asked = wanted.len();
        cx.spawn_in(window, async move |_, cx| {
            let done = carry_out_asked(wanted, stays, at_them, cx).await;
            cx.update(|window, cx| tell(asked, &done, window, cx)).ok();
        })
        .detach();
    }

    fn row(&self, at: usize, rule: &Rule, cx: &mut Context<Self>) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let (asked, does) = (words::conditions(&rule.conditions), words::action(&rule.then));
        let button = |id: &'static str, sign: IconName, says: SharedString, off: bool| {
            Button::new((id, at))
                .ghost()
                .xsmall()
                .icon(sign)
                .accessibility_label(says.clone())
                .tooltip(says)
                .disabled(off)
        };
        let last = at + 1 == self.folder.rules.len();
        row_start()
            .id(("fg-rule", at))
            .role(Role::ListItem)
            .aria_label(SharedString::from(format!("{asked}: {does}")))
            .test_support()
            .w_full()
            .px(px(10.))
            .py(px(6.))
            .gap(px(8.))
            .rounded(px(4.))
            .border_1()
            .border_color(t.border)
            .child(
                col().flex_1().min_w_0().child(div().truncate().child(asked)).child(
                    div()
                        .truncate()
                        .text_size(theme::size::XS)
                        .text_color(t.muted_foreground)
                        .child(does),
                ),
            )
            .child(
                button("fg-rule-up", IconName::ArrowUp, t!("Move up"), at == 0)
                    .on_click(cx.listener(move |this, _, _, cx| this.step_rule(at, at.saturating_sub(1), cx))),
            )
            .child(
                button("fg-rule-down", IconName::ArrowDown, t!("Move down"), last)
                    .on_click(cx.listener(move |this, _, _, cx| this.step_rule(at, at + 1, cx))),
            )
            .child(
                button("fg-rule-edit", IconName::Pencil, t!("Edit"), false)
                    .on_click(cx.listener(move |this, _, window, cx| this.edit(Some(at), window, cx))),
            )
            .child(
                button("fg-rule-remove", IconName::Trash, t!("Remove"), false)
                    .on_click(cx.listener(move |this, _, _, cx| this.remove(at, cx))),
            )
            .into_any_element()
    }

    fn list(&self, cx: &mut Context<Self>) -> AnyElement {
        main_action(cx, false, |_: &mut Self, _, _| {});
        let none = self.folder.rules.is_empty();
        let rows = self.folder.rules.iter().enumerate();
        let rows: Vec<_> = rows.map(|(at, rule)| self.row(at, rule, cx)).collect();
        let hint = if none {
            t!("A rule says which files it is for and what becomes of them, for example: all PDFs go to Documents.")
        } else {
            t!("A file goes by the first rule that fits.")
        };
        let add = Button::new("fg-rules-add")
            .label(t!("Add rule…"))
            .on_click(cx.listener(|this, _, window, cx| this.edit(None, window, cx)));
        let preview = Button::new("fg-rules-preview")
            .label(t!("Preview"))
            .disabled(none)
            .on_click(cx.listener(|this, _, _, cx| this.look(cx)));
        let close = Button::new("fg-rules-close")
            .primary()
            .label(t!("Close"))
            .on_click(|_, window, cx| window.close_dialog(cx));
        col()
            .gap(px(12.))
            .child(note(hint, cx))
            .when(!none, |view| {
                view.child(
                    col()
                        .id("fg-rules-list")
                        .role(Role::List)
                        .aria_label(t!("Rules"))
                        .gap(px(6.))
                        .max_h(px(320.))
                        .overflow_y_scroll()
                        .children(rows),
                )
                .child(
                    check_box("fg-rules-subfolders")
                        .label(t!("Also for the files in subfolders"))
                        .checked(self.folder.subfolders)
                        .on_click(cx.listener(|this, on: &bool, _, cx| {
                            this.folder.subfolders = *on;
                            this.changed(false, cx);
                        })),
                )
                .child(
                    check_box("fg-rules-by-itself")
                        .label(t!("Run by themselves"))
                        .checked(self.folder.by_itself)
                        .on_click(cx.listener(|this, on: &bool, _, cx| {
                            this.folder.by_itself = *on;
                            this.changed(false, cx);
                        })),
                )
                .child(note(
                    t!("Then they are for every file that is in the folder or comes into it, once it has stayed the same for 30 seconds and no program has it open. They run while GFiles does, but not while this window is open."),
                    cx,
                ))
            })
            .children(self.trouble.clone().map(|why| warning_line(why, cx)))
            .child(last_line([add, preview]).child(close))
            .into_any_element()
    }

    fn form(form: &Form, cx: &mut Context<Self>) -> AnyElement {
        let rule = form.rule(cx);
        main_action(cx, rule.is_ok(), Self::take);
        let mut kinds = vec![Choice::new(None, t!("Any"))];
        kinds.extend(Kind::ALL.map(|kind| Choice::new(Some(kind), words::kind(kind))));
        let kinds = Choices::new("fg-rule-kind", t!("Kind"), form.kind)
            .options(kinds)
            .columns(4)
            .on_pick(cx.listener(|this, kind, _, cx| {
                this.with_form(cx, |form| form.kind = *kind);
            }));
        let size = Choices::new("fg-rule-size", t!("Size"), form.size)
            .options(vec![
                Choice::new(Range::Any, t!("Any")),
                Choice::new(Range::Above, t!("Larger than")),
                Choice::new(Range::Below, t!("Smaller than")),
            ])
            .columns(3)
            .on_pick(cx.listener(|this, size, _, cx| {
                this.with_form(cx, |form| form.size = *size);
            }));
        let age = Choices::new("fg-rule-age", t!("Age"), form.age)
            .options(vec![
                Choice::new(Range::Any, t!("Any")),
                Choice::new(Range::Above, t!("Older than")),
                Choice::new(Range::Below, t!("Not older than")),
            ])
            .columns(3)
            .on_pick(cx.listener(|this, age, _, cx| {
                this.with_form(cx, |form| form.age = *age);
            }));
        let does = Choices::new("fg-rule-does", t!("What becomes of them"), form.does)
            .options(vec![
                Choice::new(Does::Move, t!("Move to a folder")),
                Choice::new(Does::Rename, t!("Rename")),
                Choice::new(Does::Recycle, t!("Recycle Bin")),
            ])
            .columns(3)
            .on_pick(cx.listener(|this, does, _, cx| {
                this.with_form(cx, |form| form.does = *does);
            }));
        let number = |choices: Choices<Range>, asked: Range, input: &Entity<InputState>, unit: SharedString| {
            row_start()
                .gap(px(8.))
                .child(div().flex_1().child(choices))
                .when(asked != Range::Any, |row| {
                    row.child(div().w(px(70.)).child(Input::new(input).aria_label(unit.clone())))
                        .child(div().flex_none().child(unit))
                })
        };
        let wrong = rule.as_ref().err().cloned();
        col()
            .gap(px(12.))
            .child(group(t!("Name"), Input::new(&form.name).aria_label(t!("Name")), cx))
            .child(group(
                t!("File extensions"),
                Input::new(&form.extensions).aria_label(t!("File extensions")),
                cx,
            ))
            .child(group(t!("Kind"), kinds, cx))
            .child(group(
                t!("Size"),
                number(size, form.size, &form.megabytes, t!("MB")),
                cx,
            ))
            .child(group(t!("Age"), number(age, form.age, &form.days, t!("days")), cx))
            .child(group(t!("What becomes of them"), does, cx))
            .children(Self::how(form, cx))
            .children(wrong.map(|wrong| {
                div()
                    .id("fg-rule-wrong")
                    .role(Role::Status)
                    .aria_label(wrong.clone())
                    .test_support()
                    .child(note(wrong, cx))
            }))
            .child(last_line([
                Button::new("fg-rule-back")
                    .label(t!("Back"))
                    .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
                Button::new("fg-rule-take")
                    .primary()
                    .label(t!("Save"))
                    .disabled(rule.is_err())
                    .on_click(cx.listener(|this, _, window, cx| this.take(window, cx))),
            ]))
            .into_any_element()
    }

    /// The folder they go to, or the pattern of their names.
    fn how(form: &Form, cx: &mut Context<Self>) -> Option<AnyElement> {
        match form.does {
            Does::Recycle => None,
            Does::Move => {
                let to = form
                    .to
                    .as_ref()
                    .map_or_else(|| t!("No folder chosen yet"), |to| into_text(to).into());
                Some(
                    row_start()
                        .gap(px(8.))
                        .child(div().flex_1().min_w_0().truncate().child(to))
                        .child(
                            Button::new("fg-rule-browse")
                                .label(t!("Browse…"))
                                .on_click(cx.listener(|_, _, window, cx| Self::browse(window, cx))),
                        )
                        .into_any_element(),
                )
            }
            Does::Rename => {
                // The names as values: `t!` would read their braces as blanks to fill.
                let says = t!(
                    "{name} is the name it has, {date} the day it was changed, {taken} the day a photo was taken and {n} a number. All others of Batch rename work, too, but {label} and {tags}. A file whose name looks like that already keeps it.",
                    name = "{name}",
                    date = "{date}",
                    taken = "{taken}",
                    n = "{n}",
                    label = "{label}",
                    tags = "{tags}"
                );
                Some(
                    col()
                        .gap(px(4.))
                        .child(Input::new(&form.pattern).aria_label(t!("Pattern of the name")))
                        .child(note(says, cx))
                        .into_any_element(),
                )
            }
        }
    }

    pub(crate) fn with_form(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Form)) {
        if let Page::Form(form) = &mut self.page {
            change(form);
            cx.notify();
        }
    }

    fn lines(&mut self, range: Lines<usize>, _: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = theme::tokens(cx).clone();
        let Page::Preview(preview) = &self.page else {
            return Vec::new();
        };
        let Some(Ok(steps)) = &preview.steps else {
            return Vec::new();
        };
        let line = |at: usize| {
            let step = steps.get(at)?;
            let stays = matches!(step.becomes, Becomes::Stays(_));
            // One of a subfolder says so.
            let own = step
                .file
                .path
                .strip_prefix(&self.folder.folder)
                .unwrap_or(&step.file.path);
            let (name, becomes) = (SharedString::from(into_text(own)), words::step(step));
            Some(
                row_start()
                    .id(("fg-rules-file", at))
                    .h(LINE)
                    .w_full()
                    .px(px(8.))
                    .gap(px(8.))
                    .child(
                        check_box(("fg-rules-tick", at))
                            .accessibility_label(SharedString::from(format!("{name}: {becomes}")))
                            .checked(!stays && !preview.left_out.contains(&at))
                            .disabled(stays)
                            .on_click(cx.listener(move |this, on: &bool, _, cx| this.tick(at, *on, cx))),
                    )
                    .child(
                        col().flex_1().min_w_0().child(div().truncate().child(name)).child(
                            row_start()
                                .gap(px(4.))
                                .text_size(theme::size::XS)
                                .text_color(t.muted_foreground)
                                .child(icon(IconName::ArrowRight).size_3().flex_none())
                                .child(div().min_w_0().truncate().child(becomes)),
                        ),
                    )
                    .into_any_element(),
            )
        };
        range.filter_map(line).collect()
    }

    fn preview(&self, preview: &Preview, cx: &mut Context<Self>) -> AnyElement {
        let wanted = self.wanted().len();
        main_action(cx, wanted > 0, Self::go);
        let t = theme::tokens(cx).clone();
        let says = match &preview.steps {
            None => t!("Looking…"),
            Some(Err(why)) => t!("Windows can't read the folder: {reason}", reason = why),
            Some(Ok(steps)) if steps.is_empty() => t!("No file here fits a rule that has something to do."),
            Some(Ok(_)) => t!("Nothing has happened yet. Untick what is to stay as it is."),
        };
        let count = preview
            .steps
            .as_ref()
            .and_then(|steps| steps.as_ref().ok())
            .map_or(0, Vec::len);
        let lines = uniform_list(
            "fg-rules-lines",
            count,
            cx.processor(|this, range: Lines<usize>, window, cx| this.lines(range, window, cx)),
        );
        #[expect(clippy::cast_precision_loss, reason = "a few lines at most")]
        let height = LINE * count.min(MOST_LINES) as f32;
        col()
            .gap(px(12.))
            .child(
                div()
                    .id("fg-rules-says")
                    .role(Role::Status)
                    .aria_label(says.clone())
                    .test_support()
                    .child(note(says, cx)),
            )
            .when(count > 0, |view| {
                view.child(
                    div()
                        .id("fg-rules-files")
                        .role(Role::List)
                        .aria_label(t!("Files"))
                        .relative()
                        .h(height)
                        .rounded(px(4.))
                        .border_1()
                        .border_color(t.border)
                        .child(lines.track_scroll(&preview.scroll).size_full())
                        .vertical_scrollbar(&preview.scroll),
                )
            })
            .child(last_line([
                Button::new("fg-rules-back")
                    .label(t!("Back"))
                    .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
                Button::new("fg-rules-go")
                    .primary()
                    .label(t!("Tidy {what}", what = plural(wanted, "file")))
                    .disabled(wanted == 0)
                    .on_click(cx.listener(|this, _, window, cx| this.go(window, cx))),
            ]))
            .into_any_element()
    }
}

impl Render for RulesDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match &self.page {
            Page::List => self.list(cx),
            Page::Form(form) => Self::form(form, cx),
            Page::Preview(preview) => self.preview(preview, cx),
        };
        col()
            .id("fg-rules")
            .role(Role::Group)
            .aria_label(t!("Rules"))
            .test_support()
            .text_size(theme::size::SM)
            .text_start()
            .child(page)
    }
}

/// Says what stayed though it was `asked` for. What was done, the explorer says with its way back.
fn tell(asked: usize, done: &Tidied, window: &mut Window, cx: &mut App) {
    let left = asked.saturating_sub(done.done);
    if left == 0 {
        return;
    }
    let why = done.left.iter().find(|(_, why)| !why.is_empty());
    let says = why.map_or_else(
        || t!("They changed after the preview."),
        |(path, why)| {
            let name = base_name(&into_text(path)).to_owned();
            t!("{name}: {reason}", name = name, reason = why)
        },
    );
    let title = t!("Left as they were: {what}", what = plural(left, "file"));
    window.push_notification(Notification::info(says).title(title), cx);
}

#[cfg(test)]
mod tests {
    use super::extensions;

    #[test]
    fn extensions_are_read_however_they_are_written() {
        assert_eq!(extensions("pdf, .DOCX;*.txt  pdf"), ["pdf", "docx", "txt"]);
        assert_eq!(extensions("*.tar.gz"), ["tar.gz"]);
        assert_eq!(extensions(" , *"), [] as [&str; 0]);
    }
}
