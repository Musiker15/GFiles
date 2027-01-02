//! Gives an ordinary folder a password, and takes one away: everything is copied and compared, and only then someone is
//! asked whether what it was copied from may go.

use super::{close, failed, held, name_of};
use crate::actions::explorer;
use fg_actions::free_name;
use fg_locked::{Error, Moved, Only, Tree};
use fg_views::preview_window;
use glint_core::archive::StageProgress;
use glint_core::host::previews;
use glint_explorer::explorer::Doing;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::format::plural;
use glint_model::paths::into_text;
use glint_views::components::preview::text::unsaved::{self, Among};
use glint_views::dialogs::{self, Choice, Question};
use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::AtomicBool;

/// How many bytes are in `folder`. What can't be read counts nothing: the copy says so.
fn size_of(folder: &Path) -> u64 {
    let Ok(all) = fs::read_dir(folder) else { return 0 };
    all.flatten()
        .filter_map(|entry| Some((entry.path(), entry.metadata().ok()?)))
        .map(|(path, facts)| if facts.is_dir() { size_of(&path) } else { facts.len() })
        .sum()
}

/// Runs `work` with a notice that says `doing`. It is given what tells how far it is.
fn run<T: Send + 'static>(
    doing: &SharedString,
    source: PathBuf,
    work: impl FnOnce(&dyn Fn(&Moved), &AtomicBool) -> Result<T, Error> + Send + 'static,
    cx: &mut App,
) -> Task<Option<Result<T, Error>>> {
    let work = move |stop: &AtomicBool, sink: &async_channel::Sender<StageProgress>| {
        let total = size_of(&source);
        work(
            &|moved| {
                let done = moved.bytes.min(total);
                sink.try_send(StageProgress { done, total }).ok();
            },
            stop,
        )
    };
    glint_explorer::explorer::explorer(cx).update(cx, |e, cx| e.run_work(Doing::Own(doing.to_string()), work, cx))
}

/// Shows `folder` anew, where a tab shows what is around it.
fn reload_around(folder: &Path, cx: &mut App) {
    if let Some(parent) = folder.parent() {
        explorer(cx, |e, cx| e.reload_folder(&into_text(parent), cx));
    }
}

/// A locked folder that was made for a copy, and what keeps others out of it until someone has said what becomes of the
/// original.
type New = (Tree, Option<Only>);

/// Copies `original` into `folder`, the locked one that was made for it, and asks whether the original may go.
pub(super) fn start(original: PathBuf, folder: PathBuf, new: New, window: &mut Window, cx: &mut App) {
    let doing = t!("Protecting “{name}”", name = name_of(&original));
    let copying = run(
        &doing,
        original.clone(),
        {
            let (original, folder) = (original.clone(), folder.clone());
            move |says, stop| {
                let moved = new.0.take_in(&original, says, stop);
                if moved.is_err() {
                    // It was made for this, and has nothing that isn't in the original.
                    let _ = fs::remove_dir_all(&folder);
                }
                moved.map(|moved| (moved, new))
            }
        },
        cx,
    );
    window
        .spawn(cx, async move |cx| {
            let Some(done) = copying.await else { return };
            cx.update(|window, cx| {
                reload_around(&folder, cx);
                match done {
                    Ok((moved, new)) => ask_about_original(original, folder, &moved, new, window, cx),
                    Err(Error::Stopped) => {}
                    Err(error) => {
                        let title = t!("Couldn't protect “{name}”", name = name_of(&original));
                        failed(title, &error, window, cx);
                    }
                }
            })
            .ok();
        })
        .detach();
}

/// Asks whether `original` may go, now that all of it is in `folder`.
fn ask_about_original(original: PathBuf, folder: PathBuf, moved: &Moved, new: New, window: &mut Window, cx: &mut App) {
    let mut message = vec![t!(
        "{files} are encrypted in “{new}”, and each was read again and compared.",
        files = files_of(moved),
        new = name_of(&folder)
    )];
    if !moved.left_out.is_empty() {
        message.push(t!(
            "{links} didn't come along, as a protected folder can't have any.",
            links = plural(moved.left_out.len(), "link")
        ));
    }
    if let Some(first) = moved.streams.first() {
        message.push(t!(
            "{files} had more data streams beside the content, which didn't come along: {first}",
            files = plural(moved.streams.len(), "file"),
            first = first
        ));
    }
    message.push(t!(
        "The original “{name}” is still there without protection. Delete it for good? It doesn't go to the Recycle Bin.",
        name = name_of(&original)
    ));
    // The one whose button is pressed takes it. Nobody opens the new one until then.
    let new = Rc::new(std::cell::RefCell::new(Some(new)));
    dialogs::choose(
        window,
        cx,
        t!("Delete the original?"),
        SharedString::from(message.join("\n\n")),
        vec![Choice::leave("fg-protect-keep", t!("Keep both"))],
        Choice::new("fg-protect-delete", t!("Delete the original"), move |window, cx| {
            if let Some((tree, only)) = new.take() {
                let changed = move |plain: &Path| tree.lacks(plain);
                replace(original.clone(), folder.clone(), only, changed, window, cx);
            }
        }),
        Question::Danger,
    );
}

/// How many files were copied.
fn files_of(moved: &Moved) -> String {
    plural(usize::try_from(moved.files).unwrap_or(usize::MAX), "file")
}

/// Deletes `old` for good and gives `new` its name, unless `changed` says that something in `old` isn't in `new`.
/// `only` keeps others from the locked one of the two until that is done.
fn replace(
    old: PathBuf,
    new: PathBuf,
    only: Option<Only>,
    changed: impl FnOnce(&Path) -> Result<Option<String>, Error> + Send + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    // What was changed in a preview there can't be saved any more once it is gone.
    let there = Among::At(into_text(&old));
    if unsaved::is_any_among(&there, cx) {
        let all = Cell::new(Some((old, new, only, changed)));
        let again = move |window: &mut Window, cx: &mut App| {
            if let Some((old, new, only, changed)) = all.take() {
                replace(old, new, only, changed, window, cx);
            }
        };
        return unsaved::ask_before_leaving(&there, window, cx, Rc::new(again));
    }
    explorer(cx, |e, cx| {
        let old = into_text(&old);
        e.forget_names_in(&old, cx);
        e.leave_place(&old, cx);
    });
    preview_window::leave(&into_text(&old), cx);
    let doing = t!("Deleting “{name}”", name = name_of(&old));
    let deleting = run(
        &doing,
        PathBuf::new(),
        {
            let old = old.clone();
            move |_, _| {
                if let Some(changed) = changed(&old)? {
                    return Ok(Some(changed));
                }
                // A preview that has a file in there open would stop this halfway.
                let _freed = previews::release(&[into_text(&old)]);
                fs::remove_dir_all(&old)?;
                // Its own name is free now. With another it is as good.
                let _ = fs::rename(&new, &old);
                drop(only);
                Ok(None)
            }
        },
        cx,
    );
    window
        .spawn(cx, async move |cx| {
            let Some(done) = deleting.await else { return };
            cx.update(|window, cx| {
                reload_around(&old, cx);
                let title = t!("Couldn't delete “{name}”", name = name_of(&old));
                match done {
                    Ok(None) => {}
                    Ok(Some(changed)) => {
                        let says = t!(
                            "This isn't in the copy as it is now, so nothing was deleted: {file}",
                            file = changed
                        );
                        window.push_notification(Notification::warning(says).title(title), cx);
                    }
                    Err(error) => failed(title, &error, window, cx),
                }
            })
            .ok();
        })
        .detach();
}

/// Asks before everything in the open `folder` is copied into an ordinary one.
pub(super) fn ask_to_undo(folder: PathBuf, window: &mut Window, cx: &mut App) {
    let message = t!(
        "GFiles copies everything in “{name}” into an ordinary folder beside it, which anyone at this PC can read.",
        name = name_of(&folder)
    );
    dialogs::confirm(
        window,
        cx,
        t!("Remove the protection?"),
        message,
        t!("Remove the protection"),
        Question::Plain,
        move |window, cx| undo(folder.clone(), window, cx),
    );
}

fn undo(folder: PathBuf, window: &mut Window, cx: &mut App) {
    let Some(open) = held(&folder, cx) else { return };
    // For translators: the name of a protected folder's ordinary copy. {name} is the folder's.
    let name = t!("{name} (not protected)", name = name_of(&folder));
    let plain = free_name(folder.parent().unwrap_or(&folder), name.as_ref().as_ref(), "");
    let copying = run(
        &t!("Removing the protection of “{name}”", name = name_of(&folder)),
        folder.clone(),
        {
            let plain = plain.clone();
            move |says, stop| {
                fs::create_dir(&plain)?;
                let moved = open.tree().take_out(&plain, says, stop);
                if moved.is_err() {
                    // Nobody asked for half of it in the open.
                    let _ = fs::remove_dir_all(&plain);
                }
                moved
            }
        },
        cx,
    );
    window
        .spawn(cx, async move |cx| {
            let Some(done) = copying.await else { return };
            cx.update(|window, cx| {
                reload_around(&folder, cx);
                match done {
                    Ok(moved) => ask_about_locked(folder, plain, &moved, window, cx),
                    Err(Error::Stopped) => {}
                    Err(error) => {
                        let title = t!("Couldn't remove the protection of “{name}”", name = name_of(&folder));
                        failed(title, &error, window, cx);
                    }
                }
            })
            .ok();
        })
        .detach();
}

/// Asks whether the locked `folder` may go, now that all of it is in `plain`.
fn ask_about_locked(folder: PathBuf, plain: PathBuf, moved: &Moved, window: &mut Window, cx: &mut App) {
    if let Some(first) = moved.left_out.first() {
        let says = t!(
            "{files} are in “{new}” now, without protection. GFiles can't read {others} in the protected folder, such as a second copy that a cloud made, so that folder stays: {first}",
            files = files_of(moved),
            new = name_of(&plain),
            others = plural(moved.left_out.len(), "item"),
            first = first
        );
        let title = t!("The protected folder stays");
        return window.push_notification(Notification::warning(says).title(title).autohide(false), cx);
    }
    let message = t!(
        "{files} of “{name}” are in “{new}” now, without protection. Delete the protected folder for good? It doesn't go to the Recycle Bin.",
        files = files_of(moved),
        name = name_of(&folder),
        new = name_of(&plain)
    );
    dialogs::choose(
        window,
        cx,
        t!("Delete the protected folder?"),
        message,
        vec![Choice::leave("fg-protect-keep", t!("Keep both"))],
        Choice::new(
            "fg-protect-delete",
            t!("Delete the protected one"),
            move |window, cx| {
                delete_locked(folder.clone(), plain.clone(), window, cx);
            },
        ),
        Question::Danger,
    );
}

/// Deletes the locked `folder` for good, unless something in it isn't in `plain` as it is. It is locked before that is
/// looked at: until then programs can still change something there.
fn delete_locked(folder: PathBuf, plain: PathBuf, window: &mut Window, cx: &mut App) {
    let Some(tree) = held(&folder, cx).map(|open| open.tree()) else {
        return;
    };
    let closing = close(folder.clone(), false, cx);
    window
        .spawn(cx, async move |cx| {
            let is_closed = closing.await.is_ok();
            cx.update(|window, cx| {
                if !is_closed {
                    let says = t!("A program has a file of it open, so nothing was deleted.");
                    return window.push_notification(Notification::warning(says), cx);
                }
                match tree.only_here() {
                    Ok(only) => {
                        let changed = {
                            let plain = plain.clone();
                            move |_: &Path| tree.is_missing_in(&plain)
                        };
                        replace(folder, plain, Some(only), changed, window, cx);
                    }
                    Err(error) => {
                        let title = t!("Couldn't delete “{name}”", name = name_of(&folder));
                        failed(title, &error, window, cx);
                    }
                }
            })
            .ok();
        })
        .detach();
}
