//! The copy queue's side of the explorer.
//!
//! Adding a job asks glint-core's queue (`queue_add`). Core tells how every job goes with its copy-queue event
//! (all jobs); this part watches it only for the moment a job finishes: Undo is offered for what it made, what
//! didn't go is said, and the folders it touched are read again. The queue's panel (progress,
//! Pause, Resume, Cancel, the conflict question) and the taskbar progress are the copy queue view's.

use super::errors::QueueError;
use super::model::{Explorer, Prefs};
use super::ops::items_of;
use super::ops_types::{JobKind, MoveItem, OpNotice};
use super::types::ExplorerEvent;
use super::undo_types::{UndoAction, UndoWhat};
use glint_core::queue::{Failure, FailureKind, JobState, JobView, Origin};
use glint_model::format::now_ms;
use glint_model::location::Location;
use glint_model::paths::base_name;
use gpui_kit::{AsyncApp, Context, WeakEntity};
use std::path::{Path, PathBuf};

/// Adds a copy or move to the queue. One the user sent there says that the panel should show; one that Windows' engine
/// would have done shows it once it takes a while ([`Explorer::on_queue_event`]). A caller takes away what the job is for (the
/// basket's items, a cut on the clipboard) only once the queue has taken it. With the window gone there is nothing to
/// do it for: nothing is queued, and that is no error.
///
/// # Errors
///
/// Why the queue won't take the job (a folder this account may not change, a folder into itself…). Nothing is said:
/// the caller says it, or lets Windows do the job instead.
pub(super) async fn queue_take(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    kind: JobKind,
    sources: Vec<PathBuf>,
    dest: PathBuf,
    asker: Asker,
) -> Result<(), QueueError> {
    let Ok((source, verify)) = this.update(cx, |this, cx| {
        (this.source.clone(), Prefs::one(cx, |s| s.file_ops.verify_copies))
    }) else {
        return Ok(());
    };
    let origin = match asker {
        Asker::User => Origin::Asked { verify },
        Asker::App => Origin::TakenOver,
    };
    source.queue_add(kind, sources, dest, origin).await?;
    if asker == Asker::User {
        this.update(cx, |_, cx| cx.emit(ExplorerEvent::QueueOpened)).ok();
    }
    Ok(())
}

/// Who sends a copy or move to the queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Asker {
    /// The user, by a command or in Settings.
    User,
    /// Glint, in place of Windows' engine.
    App,
}

/// How long a copy that Glint sent to the queue itself runs before the panel opens for it, in ms, as Windows' own window
/// opens only for a copy that takes a while.
const SHOWN_AFTER: i64 = 1_000;

/// Whether the panel is to open for `job`: it was cut off, or Glint sent it to the queue itself and it takes a while or
/// asks.
fn needs_the_panel(job: &JobView, now: i64) -> bool {
    let at_work = matches!(job.state, JobState::Planning | JobState::Copying | JobState::Checking);
    job.state == JobState::Interrupted
        || job.taken_over
            && (job.state == JobState::Asking
                || at_work && job.started.is_some_and(|started| now - started >= SHOWN_AFTER))
}

impl Explorer {
    /// Core's copy-queue event: every job as it is now. A job that went from running to finished is handled.
    pub(super) fn on_queue_event(&mut self, jobs: &[JobView], cx: &mut Context<Self>) {
        // The jobs as last told: only a job seen running before counts as newly finished (one first told as
        // finished, such as a list that was cleared and came back, isn't new).
        let before = std::mem::take(&mut self.ops.queue_seen);
        self.ops.queue_shown.retain(|id| jobs.iter().any(|job| job.id == *id));
        for job in jobs {
            // Once for each, so that a panel the user closed stays closed.
            if needs_the_panel(job, now_ms()) && self.ops.queue_shown.insert(job.id) {
                cx.emit(ExplorerEvent::QueueOpened);
            }
        }
        let mut newly_finished = Vec::new();
        for job in jobs {
            let done = job.state.finished();
            self.ops.queue_seen.insert(job.id, done);
            if done && before.get(&job.id) == Some(&false) {
                newly_finished.push(job.clone());
            }
        }
        for job in newly_finished {
            self.job_finished(&job, cx);
        }
    }

    /// A queued copy or move finished: Undo offered as for Windows' own, what didn't go said, what a move took out of
    /// the basket and the lists, and the folder it went into read again.
    fn job_finished(&mut self, job: &JobView, cx: &mut Context<Self>) {
        // A move that nothing went of has copied.
        let moving = job.kind == JobKind::Move && !job.stayed;
        if moving {
            self.basket_moved(job.made.iter().map(|m| m.from.as_str()), cx);
            // Not what was made: a folder that a file couldn't leave is still there, and whoever is in it stays.
            self.take_along(&job.went.iter().map(|m| (&m.from, &m.to)).collect(), cx);
        }
        if !job.made.is_empty() {
            let count = items_of(&job.sources, job.made.iter().map(|made| Path::new(&made.from)));
            // The queue reports its jobs' paths as text.
            let dest = PathBuf::from(&job.dest);
            if moving {
                // The last one first: what came into a folder after that had moved leaves it before the folder goes back.
                let items = job
                    .made
                    .iter()
                    .rev()
                    .filter_map(|m| MoveItem::back(Path::new(&m.from), PathBuf::from(&m.to)))
                    .collect();
                let undo = self.push_undo(UndoWhat::Move(count), UndoAction::MoveBack(items), cx);
                cx.emit(ExplorerEvent::Operation(OpNotice::Moved {
                    count,
                    dest,
                    undo: Some(undo),
                }));
            } else {
                let made = job.made.iter().map(|m| PathBuf::from(&m.to)).collect();
                let undo = self.remember_undo(UndoWhat::Copy(count), UndoAction::Recycle(made), cx);
                cx.emit(ExplorerEvent::Operation(OpNotice::Copied {
                    count,
                    dest,
                    undo: Some(undo),
                }));
            }
        }
        if !job.errors.is_empty() {
            // The items that didn't go come first: the notice is titled by them when there are any.
            let mut failures: Vec<&Failure> = job.errors.iter().collect();
            failures.sort_by_key(|failure| failure.kind != FailureKind::NotDone);
            let detail = failures
                .iter()
                .take(3)
                // For translators: an item a copy or move left out, then why, in Windows' words or Glint's: "a.jpg:
                // Access is denied".
                .map(|e| crate::t!("{name}: {reason}", name = base_name(&e.path), reason = &e.error))
                .collect::<Vec<_>>()
                .join("\n");
            cx.emit(ExplorerEvent::Operation(OpNotice::QueueErrors {
                kind: job.kind,
                not_done: job.failures(FailureKind::NotDone),
                marks_left: job.failures(FailureKind::MarksLeft),
                detail,
            }));
        }
        // It doesn't say what it skipped, so what a move was given is looked for where it was.
        if moving {
            self.drop_missing(job.sources.iter().map(Path::new).collect(), cx);
        }
        // The queue names its folders as text.
        let dest = Location::parse(&job.dest);
        for id in self.visible_tabs() {
            let shown = self.tabs.get(&id);
            if shown.is_some_and(|t| t.find.is_none() && t.location.same(&dest)) {
                self.reload(Some(id), cx).detach();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::fake::explorer_on_disk;
    use super::*;
    use crate::testing;
    use glint_core::queue::Made;
    use glint_model::i18n::{Language, speaking};
    use gpui_kit::TestAppContext;

    /// A folder that went into one of its name is told of by what left it, and is one item all the same: in the notice and in
    /// Undo's step. Undo begins with the last.
    #[gpui_kit::test]
    fn a_folder_that_a_move_took_in_part_is_one_item(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (explorer, _disk, events) = explorer_on_disk(cx);
        let made = |name: &str| Made {
            from: format!("C:\\a\\{name}"),
            to: format!("C:\\b\\{name}"),
        };
        let finish = |cx: &mut TestAppContext, stayed: bool| {
            let job = JobView {
                id: 1,
                kind: JobKind::Move,
                sources: ["C:\\a\\sub".to_owned(), "C:\\a\\one.txt".to_owned()].into(),
                dest: "C:\\b".into(),
                state: JobState::Done,
                made: ["sub\\inner", "sub\\deep.txt", "one.txt"].map(made).into(),
                stayed,
                ..JobView::default()
            };
            explorer.update(cx, |e, cx| {
                e.job_finished(&job, cx);
                let step = e.ops.undo.last().expect("there is something to take back");
                (step.what.clone(), step.action.clone())
            })
        };
        let back = ["one.txt", "sub\\deep.txt", "sub\\inner"].map(|name| {
            let made = made(name);
            MoveItem::back(Path::new(&made.from), made.to.into()).expect("it has a folder")
        });
        assert_eq!(
            finish(cx, false),
            (UndoWhat::Move(2), UndoAction::MoveBack(back.to_vec()))
        );
        let moved = events.borrow().iter().find_map(|event| match event {
            ExplorerEvent::Operation(OpNotice::Moved { count, .. }) => Some(*count),
            _ => None,
        });
        assert_eq!(moved, Some(2));
        // All the originals are where they were: Undo recycles the copies, and doesn't put them over those.
        let copies = ["sub\\inner", "sub\\deep.txt", "one.txt"].map(|name| made(name).to.into());
        assert_eq!(
            finish(cx, true),
            (UndoWhat::Copy(2), UndoAction::Recycle(copies.to_vec()))
        );
    }

    /// What each item failed with is one sentence of the interface's language, so the language puts its own
    /// punctuation between the name and why. The two were joined with an English ": ".
    #[gpui_kit::test]
    fn what_an_item_failed_with_is_one_sentence_of_the_language(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (explorer, _disk, events) = explorer_on_disk(cx);
        let job = JobView {
            id: 1,
            kind: JobKind::Copy,
            sources: vec!["C:\\a\\one.txt".into()],
            dest: "C:\\b".into(),
            state: JobState::Done,
            errors: vec![Failure {
                path: "C:\\a\\one.txt".into(),
                kind: FailureKind::NotDone,
                error: "Access is denied".into(),
            }],
            ..JobView::default()
        };
        explorer.update(cx, |e, cx| speaking(Language::Pseudo, || e.job_finished(&job, cx)));
        let detail = events.borrow().iter().find_map(|event| match event {
            ExplorerEvent::Operation(OpNotice::QueueErrors { detail, .. }) => Some(detail.clone()),
            _ => None,
        });
        assert_eq!(detail.as_deref(), Some("[one.txt: Access is denied ·]"));
    }
}
