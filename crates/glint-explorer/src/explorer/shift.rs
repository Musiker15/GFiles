//! Moving items by their names alone, with the folders that are made and removed for it, as one step of Undo.

use super::errors::UndoError;
use super::model::Explorer;
use super::ops::marks_left;
use super::ops_types::{OpNotice, Working};
use super::source::Source;
use super::types::{ExplorerEvent, Notice};
use super::undo_types::{UndoAction, UndoWhat};
use glint_core::shift::Shift;
use glint_model::format::plural;
use glint_model::paths::into_text;
use gpui_kit::{Context, Task};
use std::io;
use std::path::Path;

/// What couldn't be moved: the first of them, why, and how many more there are.
pub(super) fn why(path: &Path, why: &io::Error, left: usize) -> String {
    let name = into_text(path.file_name().unwrap_or_default());
    let reason = crate::i18n::os_reason(why).unwrap_or_else(|| why.to_string());
    if left > 1 {
        let others = plural(left - 1, "other");
        crate::t!(
            "{name} and {others}: {reason}",
            name = name,
            others = others,
            reason = reason
        )
    } else {
        crate::t!("{name}: {reason}", name = name, reason = reason)
    }
    .to_string()
}

impl Explorer {
    /// Does `shift` at once, whatever the settings say of copies and moves: all of it is one step of Undo, and nothing
    /// else gets into that step. What was moved is said with a button for Undo. Resolves what wasn't moved, in words.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn shift(&mut self, shift: Shift, cx: &mut Context<Self>) -> Task<Result<(), String>> {
        let Some(dest) = shift
            .moves
            .first()
            .and_then(|(_, to)| to.parent())
            .map(Path::to_path_buf)
        else {
            return Task::ready(Ok(()));
        };
        let busy = self.begin_busy(Working::Moving(shift.moves.len()), cx);
        let shifting = self.source.shift(shift);
        cx.spawn(async move |this, cx| {
            let done = shifting.await;
            this.update(cx, |this, cx| {
                this.end_busy(busy, cx);
                let mut done = done.map_err(|error| error.to_string())?;
                let count = done.back.moves.len();
                if count > 0 {
                    let undo = this.remember_undo(UndoWhat::Move(count), UndoAction::Shift(done.back), cx);
                    cx.emit(ExplorerEvent::Operation(OpNotice::Moved {
                        count,
                        dest,
                        undo: Some(undo),
                    }));
                    this.reload(None, cx).detach();
                }
                if let Some(said) = marks_left(&done.uncarried) {
                    cx.emit(ExplorerEvent::Notice(Notice::Message(said)));
                }
                let left = done.failed.len();
                if left == 0 {
                    return Ok(());
                }
                let (path, error) = done.failed.swap_remove(0);
                Err(why(&path, &error, left))
            })
            .unwrap_or(Ok(()))
        })
    }
}

/// Does `shift` as a part of Undo: what takes it back again, as far as it went, and whether all of it did.
pub(super) async fn run(source: &dyn Source, shift: Shift) -> (Option<UndoAction>, Result<(), UndoError>) {
    match source.shift(shift).await {
        Ok(mut done) => {
            let back = (done.back != Shift::default()).then_some(UndoAction::Shift(done.back));
            let left = done.failed.len();
            if left == 0 {
                return (back, Ok(()));
            }
            let (path, why) = done.failed.swap_remove(0);
            (back, Err(UndoError::Shift { path, why, left }))
        }
        Err(error) => (None, Err(error.into())),
    }
}
