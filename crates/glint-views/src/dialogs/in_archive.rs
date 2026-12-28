//! What changing an archive asks first: whether items are deleted for good, what happens to names that are taken, and the
//! password.

use super::{Choice, Question, choose, confirm, password};
use crate::explorer::{self, ArchiveEdit, Explorer, Request, Subject, TakenInArchive};
use crate::kit::prelude::*;
use crate::notices::listed;
use crate::t;
use glint_model::format::plural;
use glint_model::paths::{base_name, into_text};

/// How many names are said. The others are counted.
const NAMED: usize = 3;

/// Asks what `request` wants to know, if it is one about an archive that is to be changed.
pub fn ask(request: &Request, window: &mut Window, cx: &mut App) {
    match request {
        Request::DeleteInArchive { edit, what } => ask_to_delete(edit, what, window, cx),
        Request::TakenInArchive { edit, names } => ask_taken(edit, names, window, cx),
        Request::ArchivePassword { inside, edit } => {
            let edit = edit.clone();
            password::ask_archive_password(window, cx, inside.clone(), move |_, cx| go_on(&edit, cx));
        }
        _ => {}
    }
}

/// Does `edit`, now that it may be done.
fn go_on(edit: &ArchiveEdit, cx: &mut App) {
    let edit = edit.clone();
    explorer::explorer(cx).update(cx, |_, cx| Explorer::edit_archive(edit, cx).detach());
}

fn ask_to_delete(edit: &ArchiveEdit, what: &Subject, window: &mut Window, cx: &mut App) {
    let archive = into_text(edit.archive.file_name().unwrap_or_default());
    let message = match what {
        Subject::One(name) => t!(
            "Delete “{name}” from “{archive}”? An archive has no Recycle Bin, so this can't be undone.",
            name = name,
            archive = archive
        ),
        Subject::Many(count) => t!(
            "Delete {what} from “{archive}”? An archive has no Recycle Bin, so this can't be undone.",
            what = plural(*count, "item"),
            archive = archive
        ),
    };
    let edit = edit.clone();
    confirm(
        window,
        cx,
        t!("Delete from the archive"),
        message,
        t!("Delete permanently"),
        Question::Danger,
        move |_, cx| go_on(&edit, cx),
    );
}

fn ask_taken(edit: &ArchiveEdit, taken: &[String], window: &mut Window, cx: &mut App) {
    let names: Vec<String> = taken
        .iter()
        .take(NAMED)
        .map(|path| base_name(path).to_owned())
        .collect();
    let archive = into_text(edit.archive.file_name().unwrap_or_default());
    let (message, skip, replace) = match names.as_slice() {
        [one] => (
            t!(
                "“{name}” is in “{archive}” already. If you replace it, the one there is gone for good.",
                name = one,
                archive = archive
            ),
            t!("Skip it"),
            t!("Replace it"),
        ),
        _ => (
            t!(
                "{names} are in “{archive}” already. If you replace them, the ones there are gone for good.",
                names = listed(&names, taken.len().saturating_sub(names.len())),
                archive = archive
            ),
            t!("Skip them"),
            t!("Replace them"),
        ),
    };
    let put = |id, label, taken| {
        let edit = edit.clone();
        Choice::new(id, label, move |_, cx| {
            let edit = edit.clone();
            explorer::explorer(cx).update(cx, |_, cx| Explorer::put_in_archive(edit, taken, cx).detach());
        })
    };
    choose(
        window,
        cx,
        t!("Copy into the archive"),
        message,
        vec![
            Choice::leave("in-archive-cancel", t!("Cancel")),
            put("in-archive-skip", skip, TakenInArchive::Skip),
            put("in-archive-both", t!("Keep both"), TakenInArchive::KeepBoth),
            put("in-archive-newer", t!("Replace if newer"), TakenInArchive::ReplaceOlder),
        ],
        put("in-archive-replace", replace, TakenInArchive::Replace),
        Question::Plain,
    );
}
