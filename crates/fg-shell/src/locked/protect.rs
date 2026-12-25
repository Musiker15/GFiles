//! Gives an ordinary folder a password, and takes one away: everything is copied and compared, and only then someone is
//! asked whether what it was copied from may go.

use super::{Held, close, failed, held, name_of};
use crate::actions::explorer;
use fg_actions::free_name;
use fg_locked::{Error, Moved, Tree};
use glint_core::archive::StageProgress;
use glint_explorer::explorer::Doing;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::format::plural;
use glint_model::paths::into_text;
use glint_views::dialogs::{self, Choice, Question};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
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

/// Copies `original` into `folder`, the locked one that was made for it, and asks whether the original may go.
pub(super) fn start(original: PathBuf, folder: PathBuf, tree: Tree, window: &mut Window, cx: &mut App) {
    let doing = t!("Protecting “{name}”", name = name_of(&original));
    let copying = run(
        &doing,
        original.clone(),
        {
            let (original, folder) = (original.clone(), folder.clone());
            move |says, stop| {
                let moved = tree.take_in(&original, says, stop);
                if moved.is_err() {
                    // It was made for this, and has nothing that isn't in the original.
                    let _ = fs::remove_dir_all(&folder);
                }
                moved.map(|moved| (moved, tree))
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
                    Ok((moved, tree)) => ask_about_original(original, folder, &moved, tree, window, cx),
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
fn ask_about_original(
    original: PathBuf,
    folder: PathBuf,
    moved: &Moved,
    tree: Tree,
    window: &mut Window,
    cx: &mut App,
) {
    let files = plural(usize::try_from(moved.files).unwrap_or(usize::MAX), "file");
    let message = if moved.left_out.is_empty() {
        t!(
            "{files} are encrypted in “{new}”, and each was read again and compared. The original “{name}” is still there without protection. Delete it for good? It doesn't go to the Recycle Bin.",
            files = files,
            new = name_of(&folder),
            name = name_of(&original)
        )
    } else {
        t!(
            "{files} are encrypted in “{new}”, and each was read again and compared. {links} didn't come along, as a protected folder can't have any. The original “{name}” is still there without protection. Delete it for good? It doesn't go to the Recycle Bin.",
            files = files,
            links = plural(moved.left_out.len(), "link"),
            new = name_of(&folder),
            name = name_of(&original)
        )
    };
    // The one whose button is pressed takes it.
    let tree = Rc::new(std::cell::RefCell::new(Some(tree)));
    dialogs::choose(
        window,
        cx,
        t!("Delete the original?"),
        message,
        vec![Choice::leave("fg-protect-keep", t!("Keep both"))],
        Choice::new("fg-protect-delete", t!("Delete the original"), move |window, cx| {
            if let Some(tree) = tree.take() {
                let is_whole = move |plain: &Path| tree.lacks(plain);
                replace(original.clone(), folder.clone(), is_whole, window, cx);
            }
        }),
        Question::Danger,
    );
}

/// Deletes `old` for good and gives `new` its name, unless `changed` says that something in `old` isn't in `new`.
fn replace(
    old: PathBuf,
    new: PathBuf,
    changed: impl FnOnce(&Path) -> Result<Option<String>, Error> + Send + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    explorer(cx, |e, cx| e.leave_place(&into_text(&old), cx));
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
                fs::remove_dir_all(&old)?;
                // Its own name is free now. With another it is as good.
                let _ = fs::rename(&new, &old);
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
                            "It was changed since it was copied, so nothing was deleted: {file}",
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
    let message = t!(
        "{files} of “{name}” are in “{new}” now, without protection. Delete the protected folder for good? It doesn't go to the Recycle Bin.",
        files = plural(usize::try_from(moved.files).unwrap_or(usize::MAX), "file"),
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

/// Deletes the locked `folder` for good, unless something in it isn't in `plain` as it is.
fn delete_locked(folder: PathBuf, plain: PathBuf, window: &mut Window, cx: &mut App) {
    let Some(open) = held(&folder, cx) else { return };
    let comparing = compare(open, plain.clone(), cx);
    window
        .spawn(cx, async move |cx| {
            let missing = comparing.await;
            if matches!(missing, Ok(None)) {
                let closing = cx.update(|_, cx| close(folder.clone(), false, cx)).ok();
                let Some(closing) = closing else { return };
                if closing.await.is_err() {
                    let says = t!("A program has a file of it open, so nothing was deleted.");
                    cx.update(|window, cx| window.push_notification(Notification::warning(says), cx))
                        .ok();
                    return;
                }
            }
            cx.update(|window, cx| replace(folder, plain, move |_| missing, window, cx))
                .ok();
        })
        .detach();
}

/// Finds something in what `open` holds that isn't in `plain` as it is.
fn compare(open: Arc<dyn Held>, plain: PathBuf, cx: &App) -> Task<Result<Option<String>, Error>> {
    cx.background_spawn(async move { open.tree().is_missing_in(&plain) })
}
