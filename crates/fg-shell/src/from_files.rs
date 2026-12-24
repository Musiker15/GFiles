//! Taking over tags and settings from Files (<https://files.community>): what is there, what it changes, and what has no
//! counterpart. Nothing of Files' is changed.
//!
//! The dialog opens at once and then reads. The settings and the layouts of single folders are changed first and have an
//! Undo of their own; the tags then come as an import of Glint's, with its progress, what happened and its Undo.

mod reader;
pub(crate) mod words;

use crate::commands::TAKES;
use crate::{keeps, look};
use fg_import::{Change, FollowedLayouts, Group, Mapped, Planned, Set, Source, Tag, WindowLook};
use fg_views::check_box::check_box;
use glint_core::host::async_runtime::spawn_blocking;
use glint_core::marks::import::Has;
use glint_core::marks::{At, ImportPlan, Planned as PlanItem};
use glint_explorer::platform::{pickers, secondary};
use glint_explorer::{core_bridge, explorer, persistence, state};
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_model::format::plural;
use glint_model::location::Location;
use glint_model::marks::{Meet, meet, tidy};
use glint_model::store::FolderView;
use glint_views::dialogs::action_run::{CoreError, Fut};
use glint_views::dialogs::marks_import::{self, Backend, CoreBackend};
use glint_views::dialogs::{self, main_action, no_main};
pub(crate) use reader::{Pc, Reader};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

/// As wide as Glint's import.
const WIDTH: f32 = 640.;
/// How long the notice that offers to take the settings back stays: as long as an import's.
const NOTICE_FOR: Duration = Duration::from_secs(20);

/// The notice that offers to take the settings back.
struct SettingsToast;
/// The notice that offers the import.
struct OfferToast;
/// What the saved state remembers that notice by.
const OFFER: &str = "files-import";

/// What was read, and what it comes to.
struct Offer {
    tags: Vec<Tag>,
    planned: Planned,
    /// Whether the tags would change anything.
    marks: bool,
    /// What has a tag can't be told.
    no_list: bool,
    /// None when Files' settings can't be read.
    settings: Option<Mapped>,
    layouts: Layouts,
    /// The settings that stay behind, in words.
    without: Vec<(SharedString, Option<SharedString>)>,
}

/// The layouts of single folders, as far as there is a folder for them and room.
#[derive(Default)]
struct Layouts {
    /// What each folder gets that has none of its own here.
    views: Vec<(Location, FolderView)>,
    /// Folders another program moved, found where they are now.
    moved: usize,
    /// Folders that are gone.
    not_found: usize,
    /// Folders that look otherwise here, which they keep.
    own: usize,
    /// Folders beyond the number that GFiles remembers.
    no_room: usize,
    /// Files' list couldn't be read.
    unread: bool,
}

impl Layouts {
    fn of(followed: FollowedLayouts, unread: bool, cx: &App) -> Self {
        let memory = explorer::explorer(cx).read(cx).memory();
        let mut layouts = Self {
            moved: followed.moved,
            not_found: followed.not_found,
            unread,
            ..Self::default()
        };
        for (folder, view) in followed.views {
            match memory.folder_view(&folder) {
                None => layouts.views.push((folder, view)),
                Some(own)
                    if FolderView {
                        at: view.at,
                        ..own.clone()
                    } != view =>
                {
                    layouts.own += 1;
                }
                // Taken over before.
                Some(_) => {}
            }
        }
        let room = memory.folder_views_left();
        layouts.no_room = layouts.views.len().saturating_sub(room);
        layouts.views.truncate(room);
        layouts
    }
}

/// Where the reading stands.
enum Phase {
    Reading,
    /// There is no Files on this PC.
    Nothing,
    Failed(CoreError),
    Ready(Box<Offer>),
}

/// What is shown folded.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Fold {
    Group(Group),
    Without,
}

/// The dialog.
struct FromFiles {
    reader: Arc<dyn Reader>,
    backend: Arc<dyn Backend>,
    phase: Phase,
    /// The reading that counts: a file chosen meanwhile is read instead.
    seq: u64,
    tags: bool,
    layouts: bool,
    /// The groups that aren't wanted.
    left_out: HashSet<Group>,
    open: HashSet<Fold>,
}

/// Whether there is somewhere to keep what would be taken over: another window's process and a measured run keep
/// nothing.
pub(crate) fn is_offered(cx: &App) -> bool {
    !secondary::is_secondary() && keeps(cx)
}

/// Says once, with this PC's Files there, that its tags and settings can be taken over. A start in the `tray` shows no
/// window, so it leaves that to a later one.
pub(crate) fn offer(tray: bool, window: &mut Window, cx: &mut App, reader: Arc<dyn Reader>) {
    let said = persistence::app(cx).is_some_and(|app| app.notices.contains_key(OFFER));
    if tray || said || !is_offered(cx) {
        return;
    }
    let finding = reader.find();
    window
        .spawn(cx, async move |cx| {
            if !matches!(finding.await, Ok(true)) {
                return;
            }
            // The window may be closed by now.
            cx.update(|window, cx| {
                if persistence::first_notice(cx, OFFER, "1") {
                    window.push_notification(offered(reader), cx);
                }
            })
            .ok();
        })
        .detach();
}

/// The notice of [`offer`], there until it is answered.
fn offered(reader: Arc<dyn Reader>) -> Notification {
    Notification::info(t!("Its tags and settings can be taken over."))
        .title(t!("Coming from Files?"))
        .id::<OfferToast>()
        .content(move |_, _, _| {
            let reader = reader.clone();
            row_start()
                .id("from-files-offer")
                .test_support()
                .pt(px(8.))
                .gap(px(8.))
                .child(
                    Button::new("from-files-look")
                        .small()
                        .label(t!("Take a look…"))
                        .on_click(move |_, window, cx| {
                            window.remove_notification::<OfferToast>(cx);
                            open_with(window, cx, reader.clone(), Arc::new(CoreBackend));
                        }),
                )
                .child(
                    Button::new("from-files-not-now")
                        .small()
                        .label(t!("Not now"))
                        .on_click(|_, window, cx| window.remove_notification::<OfferToast>(cx)),
                )
                .into_any_element()
        })
        .autohide(false)
}

/// Opens the dialog, which reads this PC's Files.
pub(crate) fn open(window: &mut Window, cx: &mut App) {
    if is_offered(cx) {
        open_with(window, cx, Arc::new(Pc), Arc::new(CoreBackend));
    }
}

/// [`open`] with what reads and what marks given.
pub(crate) fn open_with(window: &mut Window, cx: &mut App, reader: Arc<dyn Reader>, backend: Arc<dyn Backend>) {
    let view = cx.new(|cx| {
        let mut this = FromFiles {
            reader,
            backend,
            phase: Phase::Reading,
            seq: 0,
            tags: true,
            layouts: true,
            left_out: HashSet::new(),
            open: HashSet::new(),
        };
        let reading = this.reader.read();
        this.take_in(reading, cx);
        this
    });
    dialogs::show(window, cx, t!("Take over from Files"), px(WIDTH), view);
}

/// Whether applying `plan` changes anything: a label is new, or an item gets marks it hasn't.
fn brings(plan: &ImportPlan) -> bool {
    plan.labels.iter().any(|label| label.new)
        || plan.items.iter().any(|item| match (&item.at, &item.has) {
            (At::Away | At::Missing, _) | (_, Has::Nothing) => true,
            (_, Has::Marks(has)) => meet(has, &item.gets, Meet::default()).0 != tidy(has),
            (_, Has::Unknown(_)) => false,
        })
}

/// Whether `item` has a label that isn't the one Files' tags would give it: it stays, and that tag is left out.
fn keeps_its_label(item: &PlanItem) -> bool {
    let Has::Marks(has) = &item.has else { return false };
    let folded = |label: &Option<String>| label.as_ref().map(|name| name.to_lowercase());
    has.label.is_some() && item.gets.label.is_some() && folded(&has.label) != folded(&item.gets.label)
}

impl FromFiles {
    /// Waits for `reading` and works out what it comes to. A reading that was asked for later counts instead.
    fn take_in(&mut self, reading: Fut<Option<Source>, CoreError>, cx: &mut Context<Self>) {
        self.seq += 1;
        self.phase = Phase::Reading;
        self.open.clear();
        let seq = self.seq;
        let have = state::settings(cx).labels.clone();
        // On core's runtime, which looks at each item.
        let working = core_bridge::call(async move {
            let Some(source) = reading.await? else { return Ok(None) };
            let planned = fg_import::plan(&source, have).await.map_err(CoreError::failed)?;
            let layouts = source.layouts.clone().unwrap_or_default();
            let layouts = spawn_blocking(move || fg_import::follow_layouts(layouts));
            let layouts = layouts.await.map_err(CoreError::failed)?;
            Ok(Some((source, planned, layouts)))
        });
        cx.spawn(async move |this, cx| {
            let read: Result<_, CoreError> = working.await;
            // The dialog may be closed by now, and then nobody wants it.
            this.update(cx, |this, cx| {
                if this.seq == seq {
                    // A Files with one layout for all folders has old ones it doesn't use.
                    let alike = |source: &Source| {
                        let settings = source.settings.as_ref();
                        settings
                            .is_some_and(|all| all.get("SyncFolderPreferencesAcrossDirectories") == Some(&true.into()))
                    };
                    this.layouts = !matches!(&read, Ok(Some((source, ..))) if alike(source));
                    this.phase = match read {
                        Ok(Some((source, planned, layouts))) => {
                            Phase::Ready(Box::new(Offer::of(source, planned, layouts, cx)))
                        }
                        Ok(None) => Phase::Nothing,
                        Err(error) => Phase::Failed(error),
                    };
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Asks for an export of Files' settings and reads that instead.
    fn choose_archive(&self, window: &Window, cx: &mut Context<Self>) {
        let picking = self.reader.pick_archive(core_bridge::hwnd_of(window));
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = pickers::chosen(picking, cx).await else {
                return;
            };
            this.update(cx, |this, cx| {
                let reading = this.reader.read_archive(path);
                this.take_in(Box::pin(async move { reading.await.map(Some) }), cx);
            })
            .ok();
        })
        .detach();
    }

    /// The changes of the groups that are wanted.
    fn wanted(&self) -> Vec<Change> {
        let Phase::Ready(offer) = &self.phase else {
            return Vec::new();
        };
        let changes = offer.settings.iter().flat_map(|mapped| &mapped.changes);
        changes
            .filter(|change| !self.left_out.contains(&change.group))
            .cloned()
            .collect()
    }

    /// The marks, when they are wanted and there are any.
    fn wanted_marks(&self) -> Option<&ImportPlan> {
        match &self.phase {
            Phase::Ready(offer) if self.tags && offer.marks => Some(&offer.planned.plan),
            _ => None,
        }
    }

    /// The layouts of single folders, when they are wanted.
    fn wanted_layouts(&self) -> &[(Location, FolderView)] {
        match &self.phase {
            Phase::Ready(offer) if self.layouts => &offer.layouts.views,
            _ => &[],
        }
    }

    /// Closes the dialog and takes over what is ticked.
    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (changes, plan) = (self.wanted(), self.wanted_marks().cloned());
        let layouts = self.wanted_layouts().to_vec();
        if changes.is_empty() && layouts.is_empty() && plan.is_none() {
            return;
        }
        window.close_dialog(cx);
        if !changes.is_empty() || !layouts.is_empty() {
            take_settings(changes, layouts, window, cx);
        }
        if let Some(plan) = plan {
            marks_import::apply_plan(window, cx, &self.backend, plan);
        }
    }

    fn toggle(&mut self, fold: Fold, cx: &mut Context<Self>) {
        if !self.open.remove(&fold) {
            self.open.insert(fold);
        }
        cx.notify();
    }
}

impl Offer {
    fn of(source: Source, planned: Planned, layouts: FollowedLayouts, cx: &App) -> Self {
        if let Err(why) = &source.tagged {
            glint_core::crash::note(format_args!("Files' list of tagged items wasn't read: {why}"));
        }
        if let Err(why) = &source.layouts {
            glint_core::crash::note(format_args!("Files' layouts of single folders weren't read: {why}"));
        }
        let settings = source
            .settings
            .map(|files| fg_import::map(&files, state::settings(cx), &look::now(cx), TAKES));
        Self {
            tags: source.tags,
            marks: brings(&planned.plan),
            planned,
            no_list: source.tagged.is_err(),
            layouts: Layouts::of(layouts, source.layouts.is_err(), cx),
            without: settings
                .as_ref()
                .map(|mapped| words::left_behind(&mapped.without))
                .unwrap_or_default(),
            settings,
        }
    }
}

/// What the last import changed, each setting with its value before, and the folders that got a layout.
struct Taken {
    settings: Vec<(Option<Set>, Change)>,
    layouts: Vec<(Location, FolderView)>,
}

/// It can be taken back until the app ends or another import comes.
struct Last(Option<Taken>);

impl Global for Last {}

/// Whether there is an import to take back.
pub(crate) fn can_take_back(cx: &App) -> bool {
    cx.try_global::<Last>().is_some_and(|last| last.0.is_some())
}

/// Takes the last import back, but for what was changed since.
pub(crate) fn take_back(cx: &mut App) {
    if !can_take_back(cx) {
        return;
    }
    let Some(taken) = cx.global_mut::<Last>().0.take() else {
        return;
    };
    change_settings(&mut look::now(cx), cx, |settings, look| {
        for (was, change) in taken.settings.iter().rev() {
            change.take_back(was.as_ref(), settings, look);
        }
    });
    take_layouts_back(&taken.layouts, cx);
    if let Some(window) = cx.windows().first() {
        // It may still offer the same.
        window
            .update(cx, |_, window, cx| window.remove_notification::<SettingsToast>(cx))
            .ok();
    }
    cx.refresh_windows();
}

/// Changes the settings, gives folders their layouts and offers to take that back.
fn take_settings(changes: Vec<Change>, layouts: Vec<(Location, FolderView)>, window: &mut Window, cx: &mut App) {
    let mut look = look::now(cx);
    let settings = state::settings(cx);
    let taken: Vec<(Option<Set>, Change)> = changes
        .into_iter()
        .map(|change| (change.set.now(settings, &look), change))
        .collect();
    change_settings(&mut look, cx, |settings, look| {
        for (_, change) in &taken {
            change.apply(settings, look);
        }
    });
    // One that got a view of its own while the dialog was open keeps it.
    let memory = explorer::explorer(cx).read(cx).memory();
    let layouts: Vec<_> = layouts
        .into_iter()
        .filter(|(folder, _)| memory.folder_view(folder).is_none())
        .collect();
    if !layouts.is_empty() {
        let put = layouts.iter().cloned().map(|(folder, view)| (folder, Some(view)));
        let put = put.collect();
        explorer::explorer(cx).update(cx, |e, cx| e.put_folder_views(put, cx));
    }
    let counts = [(taken.len(), "setting"), (layouts.len(), "folder")];
    let counts = counts.into_iter().filter(|(count, _)| *count > 0);
    let counts: Vec<String> = counts.map(|(count, noun)| plural(count, noun)).collect();
    let words = glint_kit::i18n::join(&counts, glint_kit::i18n::Separator::Dot);
    cx.set_global(Last(Some(Taken {
        settings: taken,
        layouts,
    })));
    let note = Notification::success(words)
        .title(t!("Taken over from Files"))
        .id::<SettingsToast>()
        .action(move |_, _, _| {
            Button::new("from-files-undo")
                .label(t!("Undo"))
                .on_click(|_, _, cx| cx.defer(take_back))
        })
        .hide_after(NOTICE_FOR);
    window.push_notification(note, cx);
}

/// Takes from these folders the layouts they got, but for those that someone changed since. None had one before.
fn take_layouts_back(layouts: &[(Location, FolderView)], cx: &mut App) {
    explorer::explorer(cx).update(cx, |e, cx| {
        let same = |(folder, view): &&(Location, FolderView)| e.memory().folder_view(folder) == Some(view);
        let gone: Vec<_> = layouts
            .iter()
            .filter(same)
            .map(|(folder, _)| (folder.clone(), None))
            .collect();
        if !gone.is_empty() {
            e.put_folder_views(gone, cx);
        }
    });
}

/// Changes the settings and the window's look together.
fn change_settings(
    look: &mut WindowLook,
    cx: &mut App,
    change: impl FnOnce(&mut glint_model::store::Settings, &mut WindowLook),
) {
    state::update(cx, |settings| change(settings, look));
    look::change(look, cx);
}

/// The heading of a part.
fn heading(text: SharedString, t: &theme::Tokens) -> Div {
    div()
        .text_size(theme::size::XS)
        .font_weight(FontWeight::MEDIUM)
        .text_color(t.muted_foreground)
        .child(text)
}

/// A quieter line under what it explains.
fn hint(text: SharedString, t: &theme::Tokens) -> Div {
    div()
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
        .child(text)
}

/// A line that says `text`, for the eye as `parts`.
fn line(id: String, text: SharedString, parts: Div) -> AnyElement {
    parts
        .id(SharedString::from(id))
        .role(Role::Label)
        .aria_label(text)
        .test_support()
        .into_any_element()
}

/// Space at a line's start, under a check box's label.
const INDENT: f32 = 6.;

impl FromFiles {
    /// The button that unfolds `fold`, named `name`.
    fn more(&self, id: String, fold: Fold, name: SharedString, cx: &mut Context<Self>) -> AnyElement {
        let open = self.open.contains(&fold);
        let sign = if open {
            IconName::ChevronUp
        } else {
            IconName::ChevronDown
        };
        let t = theme::tokens(cx);
        let hover = t.accent;
        row()
            .id(SharedString::from(id))
            .role(Role::Button)
            .aria_label(name)
            .aria_expanded(open)
            .tab_index(0)
            .test_support()
            .size(space(6.))
            .flex_none()
            .justify_center()
            .rounded(theme::size::RADIUS_SM)
            .hover(move |style| style.bg(hover))
            .focus_visible(move |style| style.bg(hover))
            .child(icon(sign).size_4().text_color(t.muted_foreground))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle(fold, cx)))
            .into_any_element()
    }

    /// The tags and what has them.
    fn tags(&self, offer: &Offer, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let items = &offer.planned.plan.items;
        let found = [plural(offer.tags.len(), "tag"), plural(items.len(), "item")];
        let found: SharedString = glint_kit::i18n::join(&found, glint_kit::i18n::Separator::Dot).into();
        let count = |is: fn(&PlanItem) -> bool| items.iter().filter(|item| is(item)).count();
        let (own, unread) = (
            count(keeps_its_label),
            count(|item| matches!(item.has, Has::Unknown(_))),
        );
        let rows = [
            (
                "moved",
                offer.planned.moved,
                t!("Moved since, found where they are now"),
            ),
            (
                "away",
                count(|item| item.at == At::Away),
                t!("On a drive that isn't connected, so they wait"),
            ),
            ("own", own, t!("With another label, which they keep")),
            ("unread", unread, t!("Labels and tags couldn't be read")),
            ("gone", offer.planned.not_found, t!("Not found, so left out")),
            ("no-longer", offer.planned.no_longer, t!("No longer tagged in Files")),
            ("unknown", offer.planned.unknown, t!("With a tag Files no longer has")),
        ];
        let rows = rows.into_iter().filter(|(_, n, _)| *n > 0).map(|(key, n, words)| {
            let text = t!("{what}: {n}", what = words, n = n);
            line(format!("from-files-tags-{key}"), text.clone(), hint(text, t))
        });
        let dots = offer.tags.iter().map(|tag| {
            row_start()
                .gap(space(1.))
                .child(
                    div()
                        .size(rems(0.625))
                        .flex_none()
                        .rounded_full()
                        .bg(theme::label_tone(tag.color)),
                )
                .child(tag.name.clone())
        });
        let says = if offer.marks {
            None
        } else if offer.tags.is_empty() {
            Some(t!("Files has no tags that can be read."))
        } else if own + unread + offer.planned.not_found == 0 && !offer.no_list {
            Some(t!("All of it is here already."))
        } else {
            None
        };
        col()
            .gap(space(1.))
            .child(
                check_box("from-files-tags")
                    .label(t!("Tags"))
                    .checked(self.tags && offer.marks)
                    .disabled(!offer.marks)
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        this.tags = *on;
                        cx.notify();
                    })),
            )
            .child(
                col()
                    .ps(INDENT)
                    .gap(space(1.))
                    .child(line(
                        "from-files-tags-found".into(),
                        found.clone(),
                        div().text_color(t.muted_foreground).child(found),
                    ))
                    .child(row_start().flex_wrap().gap(space(3.)).children(dots))
                    .children(rows)
                    .children(says.map(|says| line("from-files-tags-says".into(), says.clone(), hint(says, t))))
                    .children(offer.no_list.then(Self::no_list)),
            )
            .into_any_element()
    }

    /// The folders with a layout of their own. None where Files has none.
    fn layouts(&self, layouts: &Layouts, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let any = !layouts.views.is_empty();
        let rows = [
            ("moved", layouts.moved, t!("Moved since, found where they are now")),
            ("own", layouts.own, t!("With another layout here, which they keep")),
            ("gone", layouts.not_found, t!("Not found, so left out")),
            (
                "no-room",
                layouts.no_room,
                t!("More than {app} remembers", app = crate::NAME),
            ),
        ];
        let mut rows: Vec<AnyElement> = rows
            .into_iter()
            .filter(|(_, n, _)| *n > 0)
            .map(|(key, n, words)| {
                let text = t!("{what}: {n}", what = words, n = n);
                line(format!("from-files-layouts-{key}"), text.clone(), hint(text, t))
            })
            .collect();
        if layouts.unread {
            let text = t!("Which folders have a layout of their own couldn't be read.");
            rows.push(line("from-files-layouts-unread".into(), text.clone(), hint(text, t)));
        }
        if !any && rows.is_empty() {
            return None;
        }
        let found: SharedString = plural(layouts.views.len(), "folder").into();
        Some(
            col()
                .gap(space(1.))
                .child(
                    row_start()
                        .gap(space(2.))
                        .child(
                            check_box("from-files-layouts")
                                .label(t!("Layouts of single folders"))
                                .checked(self.layouts && any)
                                .disabled(!any)
                                .on_click(cx.listener(|this, on: &bool, _, cx| {
                                    this.layouts = *on;
                                    cx.notify();
                                })),
                        )
                        .child(line("from-files-layouts-found".into(), found.clone(), hint(found, t))),
                )
                .child(col().ps(INDENT).gap(space(1.)).children(rows))
                .into_any_element(),
        )
    }

    /// What has a tag couldn't be read, and the way around it.
    fn no_list() -> AnyElement {
        let says = t!(
            "Which items have a tag couldn't be read. In Files, open Settings, Advanced, and export the settings. Then choose that file below."
        );
        line("from-files-no-list".into(), says.clone(), div().child(says))
    }

    /// The groups of settings.
    fn settings(&self, offer: &Offer, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let part = col().gap(space(1.)).child(heading(t!("Settings"), t));
        let Some(mapped) = &offer.settings else {
            return part
                .child(hint(t!("Files' settings couldn't be read."), t))
                .into_any_element();
        };
        let mut at = 0;
        let groups: Vec<AnyElement> = words::GROUPS
            .into_iter()
            .map(|group| {
                let changes: Vec<(usize, &Change)> = mapped
                    .changes
                    .iter()
                    .filter(|change| change.group == group)
                    .map(|change| {
                        at += 1;
                        (at - 1, change)
                    })
                    .collect();
                self.group(group, &changes, t, cx)
            })
            .collect();
        part.children(groups).into_any_element()
    }

    /// One group: its box, how much it changes, and that, once unfolded.
    fn group(
        &self,
        group: Group,
        changes: &[(usize, &Change)],
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (key, title) = (words::key(group), words::title(group));
        let none = changes.is_empty();
        let says = if none {
            t!("the same already")
        } else {
            plural(changes.len(), "setting").into()
        };
        let box_ = check_box(SharedString::from(format!("from-files-group-{key}")))
            .label(title.clone())
            .checked(!none && !self.left_out.contains(&group))
            .disabled(none)
            .on_click(cx.listener(move |this, on: &bool, _, cx| {
                if *on {
                    this.left_out.remove(&group);
                } else {
                    this.left_out.insert(group);
                }
                cx.notify();
            }));
        let fold = Fold::Group(group);
        let more = t!("What changes: {group}", group = title);
        let rows: Vec<AnyElement> = changes
            .iter()
            .filter(|_| self.open.contains(&fold))
            .map(|(at, change)| Self::change(*at, change, t, cx))
            .collect();
        col()
            .child(
                row_start()
                    .gap(space(2.))
                    .h(space(6.))
                    .child(box_)
                    .child(hint(says, t).flex_1())
                    .when(!none, |row| {
                        row.child(self.more(format!("from-files-more-{key}"), fold, more, cx))
                    }),
            )
            .children(rows)
            .into_any_element()
    }

    /// One setting: its name, what it is, and what it gets.
    fn change(at: usize, change: &Change, t: &theme::Tokens, cx: &App) -> AnyElement {
        let name = words::name(&change.set);
        let was = change.set.now(state::settings(cx), &look::now(cx));
        let was = was.map_or_else(|| t!("not set"), |was| words::value(&was));
        let gets = words::value(&change.set);
        let says = t!(
            "{setting}: now {before}, then {after}",
            setting = name,
            before = was,
            after = gets
        );
        let parts = row_start()
            .ps(INDENT)
            .gap(space(2.))
            .child(div().flex_1().min_w_0().child(name))
            .child(div().text_color(t.muted_foreground).child(was))
            .child(icon(IconName::ArrowRight).size_3p5().text_color(t.muted_foreground))
            .child(div().child(gets));
        line(format!("from-files-change-{at}"), says, parts)
    }

    /// The settings GFiles hasn't.
    fn without(&self, offer: &Offer, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        if offer.without.is_empty() {
            return None;
        }
        let title = t!("Without a counterpart");
        let lines = offer.without.iter().enumerate();
        let lines = lines
            .filter(|_| self.open.contains(&Fold::Without))
            .map(|(at, (name, value))| {
                let says = value.as_ref().map_or_else(
                    || name.clone(),
                    |value| t!("{setting}: {value}", setting = name, value = value),
                );
                let parts = row_start()
                    .ps(INDENT)
                    .gap(space(2.))
                    .child(div().flex_1().min_w_0().child(name.clone()))
                    .children(
                        value
                            .clone()
                            .map(|value| div().text_color(t.muted_foreground).truncate().child(value)),
                    );
                line(format!("from-files-without-{at}"), says, parts)
            });
        Some(
            col()
                .child(
                    row_start()
                        .gap(space(2.))
                        .h(space(6.))
                        .child(heading(title.clone(), t))
                        .child(hint(plural(offer.without.len(), "setting").into(), t).flex_1())
                        .child(self.more("from-files-more-without".into(), Fold::Without, title, cx)),
                )
                .children(lines)
                .into_any_element(),
        )
    }

    /// The whole offer.
    fn offer(&self, offer: &Offer, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let pinned = t!("Already here: both show what is pinned to Windows' Quick access.");
        col()
            .id("from-files-offer")
            .gap(space(3.))
            // The scrollbar lies over what scrolls, and takes the clicks there.
            .pe(4.)
            .max_h(rems(28.))
            .overflow_y_scrollbar()
            .child(self.tags(offer, t, cx))
            .child(self.settings(offer, t, cx))
            .children(self.layouts(&offer.layouts, t, cx))
            .child(line(
                "from-files-pinned".into(),
                pinned.clone(),
                col()
                    .gap(space(1.))
                    .child(heading(t!("Pinned folders"), t))
                    .child(pinned),
            ))
            .children(self.without(offer, t, cx))
            .into_any_element()
    }

    /// The buttons: another source, and the way out, or on.
    fn buttons(&self, cx: &mut Context<Self>) -> Div {
        let ready = matches!(self.phase, Phase::Ready(_));
        let can = !self.wanted().is_empty() || !self.wanted_layouts().is_empty() || self.wanted_marks().is_some();
        if matches!(self.phase, Phase::Reading) {
            no_main(cx);
        } else if ready {
            main_action(cx, can, Self::apply);
        } else {
            main_action(cx, true, |_, window, cx| window.close_dialog(cx));
        }
        let archive = Button::new("from-files-archive")
            .ghost()
            .label(t!("Choose Files' export…"))
            .on_click(cx.listener(|this, _, window, cx| this.choose_archive(window, cx)));
        let cancel = Button::new("from-files-cancel")
            .ghost()
            .label(if ready { t!("Cancel") } else { t!("Close") })
            .on_click(|_, window, cx| window.close_dialog(cx));
        row_start()
            .gap(space(2.))
            .child(archive)
            .child(div().flex_1())
            .child(cancel)
            .when(ready, |row| {
                row.child(
                    Button::new("from-files-apply")
                        .primary()
                        .label(t!("Take over"))
                        .disabled(!can)
                        .on_click(cx.listener(|this, _, window, cx| this.apply(window, cx))),
                )
            })
    }
}

impl Render for FromFiles {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let says = |id: &'static str, role: Role, words: SharedString| {
            div()
                .id(id)
                .role(role)
                .aria_label(words.clone())
                .test_support()
                .child(words)
        };
        let body = match &self.phase {
            Phase::Reading => says("from-files-reading", Role::Status, t!("Reading what Files has…"))
                .text_color(t.muted_foreground)
                .into_any_element(),
            Phase::Nothing => says(
                "from-files-nothing",
                Role::Status,
                t!("There is no Files on this PC. An export of its settings from another PC works too."),
            )
            .into_any_element(),
            Phase::Failed(error) => says("from-files-error", Role::Alert, error.to_string().into())
                .text_color(t.destructive)
                .into_any_element(),
            Phase::Ready(offer) => self.offer(offer, &t, cx),
        };
        let buttons = self.buttons(cx);
        col()
            .id("from-files")
            .role(Role::Group)
            .aria_label(t!("Take over from Files"))
            .test_support()
            .gap(space(4.))
            .text_size(theme::size::SM)
            .text_start()
            .pt(space(1.))
            .child(body)
            .child(buttons)
    }
}
