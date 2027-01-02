//! What was typed in a preview and isn't in its file: it is saved, let go of or gone on with, as the person says.
//!
//! A preview goes with the selection, with the pane and with Quick Look, and none of these waits for an answer. So what was
//! typed there is kept here (`Left`) until there is one. A question closed without one lets go of nothing: the next preview
//! of the file has the text again, and Glint asks before it closes ([`ask_before`]).

use super::TextPreview;
use super::edit::run;
use crate::clipboard::copy_text;
use crate::components::preview::{pane, quick_look};
use crate::dialogs::{self, Choice, Question};
use crate::explorer;
use crate::kit::prelude::*;
use crate::{core_bridge, i18n, t};
use fg_import::by_number;
use glint_core::host::async_runtime::spawn_blocking;
use glint_core::text_edit::{self, Edited, NotSaved, Saving};
use glint_model::entries::FileEntry;
use glint_model::location::Location;
use glint_model::paths::{base_name, into_text};
use glint_win::session_end;
use gpui_kit::{EntityId, Task};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// What goes on once nothing is unsaved.
pub type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// What was typed in a preview that is gone.
pub(super) struct Left {
    /// The preview's.
    pub(super) id: EntityId,
    pub(super) entry: FileEntry,
    pub(super) file: Edited,
    /// What is in the file.
    pub(super) saved: Arc<str>,
    pub(super) text: SharedString,
    pub(super) encoding: Option<&'static str>,
    /// It is being saved.
    pub(super) saving: bool,
    /// The window that the preview was in.
    pub(super) window: AnyWindowHandle,
}

#[derive(Default)]
struct Texts {
    /// Where questions are asked about what is left: other windows close.
    main: Option<AnyWindowHandle>,
    /// Brings that window back where it is hidden: nobody would see the question.
    reveal: Option<fn(&mut App)>,
    /// How often a text couldn't be saved.
    refused: usize,
    shown: Vec<WeakEntity<TextPreview>>,
    left: Vec<Left>,
}

impl Global for Texts {}

/// Glint's main window is `window`, which `reveal` brings back where it is hidden.
pub fn ask_in(window: AnyWindowHandle, reveal: fn(&mut App), cx: &mut App) {
    let texts = cx.default_global::<Texts>();
    (texts.main, texts.reveal) = (Some(window), Some(reveal));
    cx.observe_global::<Texts>(hold_shutdown).detach();
}

/// Why Windows waits with a shutdown, as it was last told of each window.
#[derive(Default)]
pub(super) struct Held(pub(super) Vec<(AnyWindowHandle, SharedString)>);

impl Global for Held {}

/// Has Windows ask before it shuts down or signs out while something is unsaved, and say what: a session that ends asks
/// nobody in Glint. It is held up by the window that the text is in, as Windows doesn't wait for one that is hidden.
pub(super) fn hold_shutdown(cx: &mut App) {
    let main = cx.try_global::<Texts>().and_then(|texts| texts.main);
    let mut names: Vec<(AnyWindowHandle, Vec<String>)> = Vec::new();
    for text in unsaved(cx) {
        let Some(window) = text.window.or(main) else { continue };
        match names.iter_mut().find(|(one, _)| *one == window) {
            Some((_, names)) => names.push(text.name),
            None => names.push((window, vec![text.name])),
        }
    }
    let reason = |(window, names): (AnyWindowHandle, Vec<String>)| {
        let says = t!(
            "Changed in the preview and not saved: {names}",
            names = i18n::list(&names)
        );
        (window, says)
    };
    let wanted: Vec<_> = names.into_iter().map(reason).collect();
    let before = std::mem::take(&mut cx.default_global::<Held>().0);
    let over = before
        .iter()
        .filter(|(window, _)| wanted.iter().all(|(one, _)| one != window));
    let over = over.map(|(window, _)| (*window, None));
    let new = wanted.iter().filter(|one| !before.contains(one));
    let new = new.map(|(window, reason)| (*window, Some(reason.clone())));
    for (window, reason) in over.chain(new) {
        let held = window.update(cx, |_, window, _| {
            core_bridge::hwnd_of(window).map_or(Ok(()), |window| session_end::hold(window, reason.as_deref()))
        });
        // A window that is gone holds nothing up.
        if let Ok(Err(error)) = held {
            glint_core::crash::note(format_args!("Windows doesn't wait for what isn't saved: {error}"));
        }
    }
    cx.set_global(Held(wanted));
}

/// `preview` is there from now on. Answers what was typed in one of the same file before it, for it to go on with.
pub(super) fn begin(entry: &FileEntry, preview: WeakEntity<TextPreview>, cx: &mut App) -> Option<Left> {
    let texts = cx.default_global::<Texts>();
    texts.shown.retain(|shown| shown.upgrade().is_some());
    texts.shown.push(preview);
    let of_file = |left: &Left| left.entry.path == entry.path && !left.saving;
    let place = texts.left.iter().position(of_file)?;
    Some(texts.left.remove(place))
}

/// The previews that are there.
fn shown(cx: &App) -> Vec<Entity<TextPreview>> {
    let texts = cx.try_global::<Texts>();
    let shown = texts.iter().flat_map(|texts| &texts.shown);
    shown.filter_map(WeakEntity::upgrade).collect()
}

/// The preview with this id, while it is there.
fn preview(id: EntityId, cx: &App) -> Option<Entity<TextPreview>> {
    shown(cx).into_iter().find(|preview| preview.entity_id() == id)
}

/// What is left of the preview with this id.
fn left_of(id: EntityId, cx: &mut App) -> Option<&mut Left> {
    let left = &mut cx.default_global::<Texts>().left;
    left.iter_mut().find(|left| left.id == id)
}

/// Lets go of what is left of that preview, and answers it.
fn take(id: EntityId, cx: &mut App) -> Option<Left> {
    let left = &mut cx.default_global::<Texts>().left;
    let place = left.iter().position(|left| left.id == id)?;
    Some(left.remove(place))
}

/// How long the preview of a file that was renamed or moved has to begin anew, before somebody is asked about its text.
const NEW_PREVIEW: Duration = Duration::from_millis(600);

/// A preview went with something in it that isn't saved.
pub(super) fn left(left: Left, cx: &mut App) {
    let (id, saving, is_there) = (left.id, left.saving, left.file.path().exists());
    cx.default_global::<Texts>().left.push(left);
    // One that is being saved is asked about only when that fails.
    if saving {
        return;
    }
    if is_there {
        return ask(id, None, Saving::default(), cx);
    }
    // The preview of a file that was renamed goes as well, and a new one comes, which goes on with the text.
    cx.spawn(async move |cx| {
        cx.background_executor().timer(NEW_PREVIEW).await;
        let file = cx.update(|cx| left_of(id, cx).map(|left| left.file.clone()));
        let Some(file) = file else { return };
        let file = cx.background_spawn(async move { where_it_is(file) }).await;
        cx.update(|cx| {
            let Some(left) = left_of(id, cx) else { return };
            if left.file.path() != file.path() {
                left.entry.path = file.path().to_path_buf();
                base_name(&into_text(file.path())).clone_into(&mut left.entry.name);
                left.file = file;
            }
            if !goes_on(id, cx) {
                ask(id, None, Saving::default(), cx);
            }
        });
    })
    .detach();
}

/// `file` where it is now: a file that isn't there may have another name, or be in another folder of its drive.
fn where_it_is(file: Edited) -> Edited {
    let Some((volume, number)) = file.number().filter(|_| !file.path().exists()) else {
        return file;
    };
    let is_deleted = |path: &Path| path.iter().any(|part| part.eq_ignore_ascii_case("$Recycle.Bin"));
    let root: PathBuf = file.path().components().take(2).collect();
    let found = by_number::path_of(&root, number);
    let found = found.filter(|path| {
        by_number::identity_of(path) == Some(by_number::Identity { volume, number }) && !is_deleted(path)
    });
    match found {
        Some(path) => file.moved_to(path),
        None => file,
    }
}

/// Whether the preview with this id, there or gone, is being saved.
fn is_saving(id: EntityId, cx: &mut App) -> bool {
    match preview(id, cx) {
        Some(preview) => preview.read(cx).is_saving(),
        None => left_of(id, cx).is_some_and(|left| left.saving),
    }
}

/// Saves what was typed in the preview with this id, whether it is there or gone. Answers whether it is in the file; when
/// it isn't, the person is asked what to do.
pub(super) fn save(id: EntityId, how: Saving, cx: &mut App) -> Task<bool> {
    if is_saving(id, cx) {
        return save_after(id, how, cx);
    }
    let begun = match preview(id, cx) {
        Some(preview) => preview.update(cx, TextPreview::begin_to_save),
        None => left_of(id, cx).map(|left| {
            left.saving = true;
            (left.file.clone(), left.text.clone())
        }),
    };
    // It was saved or let go of meanwhile.
    let Some((file, text)) = begun else {
        return Task::ready(true);
    };
    let typed = text.to_string();
    let saving = run(async move {
        let file = spawn_blocking(move || where_it_is(file)).await?;
        text_edit::save(file, typed, how).await
    });
    cx.spawn(async move |cx| {
        let saved = saving.await;
        cx.update(|cx| has_saved(id, saved, &text, how, cx))
    })
}

/// [`save`], once what is being saved already is done.
fn save_after(id: EntityId, how: Saving, cx: &mut App) -> Task<bool> {
    let refused = |cx: &App| cx.try_global::<Texts>().map_or(0, |texts| texts.refused);
    let before = refused(cx);
    cx.spawn(async move |cx| {
        while cx.update(|cx| is_saving(id, cx)) {
            cx.background_executor().timer(Duration::from_millis(50)).await;
        }
        let more = cx.update(|cx| {
            // The person was asked about that already.
            if refused(cx) != before {
                return Err(());
            }
            let is_unsaved = unsaved(cx).iter().any(|text| text.id == id);
            Ok(is_unsaved.then(|| save(id, how, cx)))
        });
        match more {
            Err(()) => false,
            Ok(None) => true,
            Ok(Some(saving)) => saving.await,
        }
    })
}

/// Saving `text` ended as `saved` says.
fn has_saved(id: EntityId, saved: Result<Edited, NotSaved>, text: &SharedString, how: Saving, cx: &mut App) -> bool {
    let (saved, error) = match saved {
        Ok(file) => (Some((file, Arc::from(text.as_ref()))), None),
        Err(error) => (None, Some(error)),
    };
    let is_saved = saved.is_some();
    if let Some(preview) = preview(id, cx) {
        let window = preview.read(cx).window;
        let told = window.update(cx, |_, window, cx| {
            preview.update(cx, |preview, cx| preview.has_saved(saved, how, window, cx));
        });
        if told.is_err() {
            glint_core::crash::note(format_args!("the window of a text went while it was being saved"));
        }
    } else if let Some(left) = left_of(id, cx) {
        left.saving = false;
        if let Some((file, saved)) = saved {
            (left.file, left.saved) = (file, saved);
            if left.text == *text {
                take(id, cx);
            } else {
                ask(id, None, Saving::default(), cx);
            }
        }
    }
    if let Some(error) = error {
        cx.default_global::<Texts>().refused += 1;
        ask(id, Some(&error), how, cx);
    }
    is_saved
}

/// Asks what to do with what was typed in the preview with this id. It wasn't saved because of `error`, when that was tried
/// already, as `how` says.
pub(super) fn ask(id: EntityId, error: Option<&NotSaved>, how: Saving, cx: &mut App) {
    let there = preview(id, cx).map(|preview| {
        let preview = preview.read(cx);
        (preview.entry.name.clone(), preview.window, preview.is_ending())
    });
    let main = cx.try_global::<Texts>().and_then(|texts| texts.main);
    let is_there = there.is_some();
    let asked =
        there.or_else(|| left_of(id, cx).map(|left| (left.entry.name.clone(), main.unwrap_or(left.window), true)));
    let Some((name, window, leaves)) = asked else { return };
    let reason = error.map(|error| SharedString::from(error.to_string()));
    let (title, message, saves, how) = match (error, reason) {
        (Some(error), Some(reason)) if error.is_overcome() => (
            t!("Save {name} anyway?", name = name),
            reason,
            t!("Save anyway"),
            Saving {
                over_others: true,
                ..how
            },
        ),
        (Some(NotSaved::NoSuchLetter { .. }), Some(reason)) => (
            t!("Save {name} as UTF-8?", name = name),
            reason,
            t!("Save as UTF-8"),
            Saving { as_utf8: true, ..how },
        ),
        (_, Some(reason)) => (t!("Couldn't save {name}", name = name), reason, t!("Try again"), how),
        (_, None) => (
            t!("Save the changes to {name}?", name = name),
            t!("You changed its text in the preview."),
            t!("Save"),
            how,
        ),
    };
    // What another app wrote can't be got back.
    let question = match error {
        Some(NotSaved::Changed) => Question::Danger,
        _ => Question::Plain,
    };
    // What was typed for a file that is gone has no preview to go on in. It can be taken along.
    let is_lost = !is_there && matches!(error, Some(NotSaved::Gone));
    // From within a view or one that goes, the window can't be asked in.
    cx.defer(move |cx| {
        window
            .update(cx, |_, window, cx| {
                let keep = t!("Keep editing");
                let mut others = vec![if is_lost {
                    Choice::new("unsaved-copy", t!("Copy text"), move |window, cx| copy(id, window, cx))
                } else if is_there {
                    Choice::leave_and("unsaved-keep", keep, move |window, cx| go_on(id, window, cx))
                } else {
                    Choice::new("unsaved-keep", keep, move |window, cx| go_on(id, window, cx))
                }];
                if leaves {
                    let discard = |id| move |window: &mut Window, cx: &mut App| let_go(id, window, cx);
                    others.push(Choice::new("unsaved-discard", t!("Don't save"), discard(id)));
                }
                let main = Choice::new("unsaved-save", saves, move |_, cx| save(id, how, cx).detach());
                dialogs::choose(window, cx, title, message, others, main, question);
            })
            .ok();
        let reveal = cx.try_global::<Texts>().and_then(|texts| texts.reveal);
        if let Some(reveal) = reveal.filter(|_| Some(window) == main) {
            reveal(cx);
        }
    });
}

/// Copies what was typed for a file that is gone, and asks again: nothing of it is let go of yet.
fn copy(id: EntityId, window: &mut Window, cx: &mut App) {
    let Some(text) = left_of(id, cx).map(|left| left.text.clone()) else {
        return;
    };
    let note = match copy_text(cx, text.to_string()) {
        Ok(()) => Notification::success(t!("Copied")),
        Err(error) => Notification::error(error.to_string()).title(t!("Couldn't copy the text")),
    };
    window.push_notification(note, cx);
    ask(id, Some(&NotSaved::Gone), Saving::default(), cx);
}

/// Does `then` with `preview` in the window that it is in, which may be `window`.
fn in_its_window(
    preview: &Entity<TextPreview>,
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(&mut TextPreview, &mut Window, &mut Context<TextPreview>),
) {
    let its = preview.read(cx).window;
    if its == window.window_handle() {
        return preview.update(cx, |preview, cx| then(preview, window, cx));
    }
    // A window that is gone took its preview along.
    its.update(cx, |_, window, cx| {
        preview.update(cx, |preview, cx| then(preview, window, cx));
    })
    .ok();
}

/// Lets go of what was typed.
fn let_go(id: EntityId, window: &mut Window, cx: &mut App) {
    match preview(id, cx) {
        Some(preview) => in_its_window(&preview, window, cx, TextPreview::end),
        None => drop(take(id, cx)),
    }
}

/// A preview that shows the file of what is left of another one, and in which nothing is changed.
fn preview_for(id: EntityId, cx: &mut App) -> Option<Entity<TextPreview>> {
    let path = left_of(id, cx)?.entry.path.clone();
    shown(cx).into_iter().find(|preview| {
        let preview = preview.read(cx);
        preview.entry.path == path && preview.editing.is_none()
    })
}

/// Whether what is left of the preview with this id was taken up by one that shows its file.
fn goes_on(id: EntityId, cx: &mut App) -> bool {
    let Some(preview) = preview_for(id, cx) else {
        return false;
    };
    let Some(left) = take(id, cx) else { return false };
    let window = preview.read(cx).window;
    window
        .update(cx, |_, window, cx| {
            preview.update(cx, |preview, cx| preview.take_up(left, window, cx));
        })
        .is_ok()
}

/// Goes on with what was typed: in the preview it is in, or in one of its file.
fn go_on(id: EntityId, window: &mut Window, cx: &mut App) {
    if let Some(preview) = preview(id, cx) {
        return in_its_window(&preview, window, cx, TextPreview::stay);
    }
    // The pane shows the file already when Quick Look went, which was over it.
    if let Some(preview) = preview_for(id, cx) {
        if let Some(left) = take(id, cx) {
            in_its_window(&preview, window, cx, |preview, window, cx| {
                preview.take_up(left, window, cx);
                preview.stay(window, cx);
            });
        }
        return;
    }
    let Some(path) = left_of(id, cx).map(|left| left.entry.path.clone()) else {
        return;
    };
    let Some(explorer) = explorer::try_explorer(cx) else {
        return;
    };
    let found = explorer.update(cx, |explorer, cx| explorer.reveal_in_app(&path, cx));
    window
        .spawn(cx, async move |cx| {
            if found.await {
                cx.update(|window, cx| {
                    if !pane::should_show(cx) {
                        quick_look::open(window, cx);
                    }
                })
                .ok();
            } else {
                // There is nothing to show it in.
                cx.update(|_, cx| ask(id, Some(&NotSaved::Gone), Saving::default(), cx))
                    .ok();
            }
        })
        .detach();
}

/// Which of the texts that aren't saved are meant.
pub enum Among {
    /// Those in this window, which is about to close. What is left of a preview that is gone is the main window's.
    In(AnyWindowHandle),
    /// Those of the files in this folder or on this drive, which is about to go.
    At(String),
}

/// A text that isn't saved.
struct Unsaved {
    /// The preview's that it was typed in, which is there or gone.
    id: EntityId,
    name: String,
    path: PathBuf,
    /// The window of a preview that is there.
    window: Option<AnyWindowHandle>,
}

/// The texts that were typed in a preview and aren't saved.
fn unsaved(cx: &App) -> Vec<Unsaved> {
    let of = |id, entry: &FileEntry, window| Unsaved {
        id,
        name: entry.name.clone(),
        path: entry.path.clone(),
        window,
    };
    let shown = shown(cx).into_iter().filter_map(|preview| {
        let id = preview.entity_id();
        let preview = preview.read(cx);
        preview
            .is_unsaved()
            .then(|| of(id, &preview.entry, Some(preview.window)))
    });
    let texts = cx.try_global::<Texts>();
    let left = texts.iter().flat_map(|texts| &texts.left);
    shown.chain(left.map(|left| of(left.id, &left.entry, None))).collect()
}

/// Those of them that are `among`.
fn unsaved_among(among: &Among, cx: &App) -> Vec<Unsaved> {
    let main = cx.try_global::<Texts>().and_then(|texts| texts.main);
    let mut texts = unsaved(cx);
    texts.retain(|text| match among {
        Among::In(window) => text.window.or(main).is_none_or(|one| one == *window),
        Among::At(place) => Location::from_path(&text.path).is_in(place),
    });
    texts
}

/// Whether something was typed in one of those previews that isn't saved.
#[must_use]
pub fn is_any_among(among: &Among, cx: &App) -> bool {
    !unsaved_among(among, cx).is_empty()
}

/// Whether something was typed in a preview that isn't saved.
#[must_use]
pub fn is_any(cx: &App) -> bool {
    !unsaved(cx).is_empty()
}

/// `typed` was typed in a preview of the file at `path` that is gone and isn't saved, for the tests of what asks about it.
///
/// # Panics
///
/// When the file can't be read.
#[cfg(any(test, feature = "test-support"))]
pub fn typed_in(path: &str, typed: &str, window: AnyWindowHandle, cx: &mut App) {
    let entry = crate::testing::entry_of(path);
    let opened = text_edit::open(entry.path.clone(), None);
    let (saved, file) = glint_core::host::async_runtime::block_on(opened).expect("a text that can be edited");
    let left = Left {
        id: cx.new(|_| ()).entity_id(),
        entry,
        file,
        saved: saved.into(),
        text: typed.to_owned().into(),
        encoding: None,
        saving: false,
        window,
    };
    cx.default_global::<Texts>().left.push(left);
}

/// Does `then`, which ends Glint or puts its window away, once nothing is unsaved: at once, or as the person says.
pub fn ask_before(window: &mut Window, cx: &mut App, then: Then) {
    ask_about(unsaved(cx), window, cx, then);
}

/// [`ask_before`], of those texts alone.
pub fn ask_before_leaving(among: &Among, window: &mut Window, cx: &mut App, then: Then) {
    ask_about(unsaved_among(among, cx), window, cx, then);
}

fn ask_about(texts: Vec<Unsaved>, window: &mut Window, cx: &mut App, then: Then) {
    if texts.is_empty() {
        return then(window, cx);
    }
    let (ids, names): (Vec<_>, Vec<_>) = texts.into_iter().map(|text| (text.id, text.name)).unzip();
    let (ids, names) = (Rc::<[EntityId]>::from(ids), i18n::list(&names));
    let discard = {
        let (ids, then) = (ids.clone(), then.clone());
        move |window: &mut Window, cx: &mut App| {
            for id in ids.iter() {
                let_go(*id, window, cx);
            }
            then(window, cx);
        }
    };
    let save_all = move |window: &mut Window, cx: &mut App| {
        let saving: Vec<_> = ids.iter().map(|id| save(*id, Saving::default(), cx)).collect();
        let then = then.clone();
        window
            .spawn(cx, async move |cx| {
                let mut all = true;
                for saved in saving {
                    all &= saved.await;
                }
                // One that wasn't is asked about.
                if all {
                    cx.update(|window, cx| then(window, cx)).ok();
                }
            })
            .detach();
    };
    dialogs::choose(
        window,
        cx,
        t!("Save your changes first?"),
        t!("Changed in the preview and not saved: {names}", names = names),
        vec![
            Choice::leave("unsaved-cancel", t!("Cancel")),
            Choice::new("unsaved-discard-all", t!("Don't save"), discard),
        ],
        Choice::new("unsaved-save-all", t!("Save"), save_all),
        Question::Plain,
    );
}
