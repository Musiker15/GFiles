//! What the layouts of names and of cards show of an item beside its name: its picture, its marks, and how it stands
//! out from the others.

use super::thumbnail::{Look, thumbnail_square};
use super::tile::{Frame, Paint, SAME_OPACITY, faded, marked_name, note_mark};
use crate::components::file_list::cells::{mark_names, row_marks};
use crate::components::file_list::diff;
use crate::dialogs::tags::tag_dots;
use crate::kit::prelude::*;
use glint_model::entries::{DiffStatus, FileEntry};
use glint_model::file_types::kind_of;

/// An item's marks and what they say of it.
pub(super) struct Said {
    /// Its label and its tags: by name, or as dots where names aren't the habit.
    pub named: Option<AnyElement>,
    /// Its comment's note.
    pub note: Option<AnyElement>,
    /// Its label's color behind it.
    pub wash: Option<Div>,
    /// How it differs from the other pane's.
    pub badge: Option<AnyElement>,
    /// How far it steps back.
    pub faded: Option<f32>,
    /// What a screen reader calls it.
    pub aria: String,
}

impl Said {
    pub(super) fn of(frame: &Frame, i: usize, entry: &FileEntry, paint: &Paint, cx: &App) -> Said {
        let t = &frame.tokens;
        let marks = frame.facts.read(cx).marks_of(&frame.facts_key, &entry.path);
        let labels = &crate::state::settings(cx).labels;
        let seen = marks.map(|marks| glint_model::marks::shown(labels, marks));
        let comment = marks
            .and_then(|marks| marks.comment.as_deref())
            .filter(|comment| !comment.trim().is_empty());
        let marked = marks
            .filter(|marks| !marks.is_empty())
            .map(|marks| row_marks(marks, labels));
        let named = marked.as_ref().and_then(|marked| {
            if frame.habits.mark_names {
                mark_names(i, marked.label.as_ref(), &marked.tags, t)
            } else {
                tag_dots(("file-grid-tags", i), &marked.tags, cx).map(IntoElement::into_any_element)
            }
        });
        let wash = marked
            .as_ref()
            .and_then(|marked| marked.label.as_ref())
            .filter(|_| !paint.selected && !paint.dropping())
            .map(|label| div().absolute().inset_0().bg(label.wash));
        let status = frame.diffs.as_ref().and_then(|diffs| diffs.status(entry));
        Said {
            named,
            note: comment.map(|comment| note_mark(i, comment, t).into_any_element()),
            wash,
            badge: status
                .and_then(diff::diff_badge)
                .map(|badge| diff::badge_element(("file-grid-diff", i), &entry.name, &badge, cx).into_any_element()),
            // The same in both panes: dimmer than anything else, unless selected.
            faded: if !paint.selected && status == Some(DiffStatus::Same) {
                Some(SAME_OPACITY)
            } else {
                faded(entry, &frame.cut, frame.dragging.as_deref())
            },
            aria: marked_name(&entry.name, seen.as_ref(), comment),
        }
    }
}

/// The item's picture in a square `side` wide: a known folder's own, what is in the file where the layout shows that,
/// or the kind's.
pub(super) fn picture(frame: &Frame, entry: &FileEntry, side: f32, cx: &App) -> AnyElement {
    let kind = kind_of(entry);
    let known = entry
        .dir
        .then(|| crate::explorer::explorer(cx).read(cx).known_id_of(&entry.path))
        .flatten();
    if let Some(known) = known {
        return crate::art::known_folder(known, px(side), cx).into_any_element();
    }
    if !frame.wants_picture(entry) {
        return crate::art::kind(kind, px(side), cx).into_any_element();
    }
    let look = frame.thumbs.read(cx).look_arriving(entry, side, frame.scale);
    if look.arriving() {
        frame.arriving.set(true);
    }
    match look {
        Look::Icon => crate::art::kind(kind, px(side), cx).into_any_element(),
        look => thumbnail_square(&look, kind, side, side, false, cx).into_any_element(),
    }
}
