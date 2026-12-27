//! The tools for PDFs: a dialog for each, which asks what is needed and then has `fg_pdf` make a new file. Whatever is
//! selected stays as it is.

mod access;
mod combine;
mod pages;
mod password;
mod sheet;
mod smaller;

use crate::actions::explorer;
use crate::parts::warning_line;
use access::Access;
#[cfg(test)]
pub(crate) use access::{Pdfs, Uses};
use fg_pdf::{Facts, Source, Task};
use glint_core::actions::{Progress, Report};
use glint_core::archive::StageProgress;
use glint_explorer::explorer::{Doing, UndoWhat};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::format::plural;
use glint_model::paths::{base_name, into_text};
use glint_views::components::preview::pdf::{self, OpenError};
use glint_views::dialogs::action_run::offer_undo;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

pub(super) use combine::open as combine;
pub(super) use pages::open as pages;
pub(super) use password::{open_to_lock as lock, open_to_unlock as unlock};
pub(super) use smaller::open as smaller;

/// Has the preview show the PDFs that Windows can't open: its reader knows no AES-256, which GFiles locks them with.
pub(crate) fn init() {
    pdf::read_otherwise(|path, password| {
        let source = Source {
            path: path.to_path_buf(),
            password: password.map(|password| password.to_string().into()),
        };
        fg_pdf::plain(&source).map_err(|error| match (error.what(), error) {
            (Some(fg_pdf::What::Password { wrong }), _) => OpenError::Password { wrong },
            (Some(fg_pdf::What::NotPdf), _) => OpenError::NotPdf,
            (_, fg_pdf::Error::Io(error)) => OpenError::Unreadable(error),
            _ => OpenError::Damaged,
        })
    });
}

/// The file's name, as it is shown.
fn name_of(path: &Path) -> String {
    path.file_name().map(into_text).unwrap_or_default()
}

/// The file's name without what follows the last dot.
fn stem_of(path: &Path) -> String {
    path.file_stem().map(into_text).unwrap_or_default()
}

/// Says what is lost of the files, for someone to know before.
fn losses(files: &[Entity<Access>], keeps_lock: bool, cx: &App) -> Option<AnyElement> {
    let with = |is: fn(&Facts) -> bool| -> Vec<String> {
        let files = files.iter().map(|file| file.read(cx));
        let files = files.filter(|file| file.facts().is_some_and(|facts| is(&facts)));
        files.map(|file| name_of(&file.source().path)).collect()
    };
    let mut lost = Vec::new();
    match with(|facts| facts.is_signed).as_slice() {
        [] => {}
        [_] if files.len() == 1 => lost.push(t!(
            "This PDF is signed digitally. The signature holds for this file alone, so the new one has none."
        )),
        [one] => lost.push(t!(
            "“{name}” is signed digitally. The signature holds for that file alone, so the new one has none.",
            name = one
        )),
        many => lost.push(t!(
            "{files} are signed digitally. The signatures hold for those files alone, so the new one has none.",
            files = plural(many.len(), "file")
        )),
    }
    if !keeps_lock && !with(|facts| facts.is_locked).is_empty() {
        lost.push(t!("The new PDF has no password."));
    }
    let says = lost.join(" ");
    let line = |line: SharedString| warning_line(line, cx);
    (!lost.is_empty()).then(|| {
        col()
            .id("fg-pdf-lost")
            .role(Role::Status)
            .aria_label(says)
            .test_support()
            .gap(px(4.))
            .children(lost.into_iter().map(line))
            .into_any_element()
    })
}

/// How far along it is, in thousandths: one large PDF alone would stay at nothing until it is done.
fn far(progress: &Progress) -> StageProgress {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "between 0 and 1000"
    )]
    let part = (progress.part.clamp(0., 1.) * 1000.) as u64;
    let of = |count: usize| u64::try_from(count).unwrap_or(0) * 1000;
    StageProgress {
        done: of(progress.done) + part,
        total: of(progress.total),
    }
}

/// Does `tasks`, which the status calls `doing`, and says what became of them.
fn start(tasks: Vec<Task>, doing: &SharedString, window: &mut Window, cx: &mut App) {
    let pdfs = access::pdfs(cx);
    let saves = tasks.iter().all(|task| matches!(task.work, fg_pdf::Work::Smaller(_)));
    let work = move |stop: &AtomicBool, sink: &async_channel::Sender<StageProgress>| {
        pdfs.make(&tasks, stop, &|progress| {
            sink.try_send(far(&progress)).ok();
        })
    };
    let running =
        glint_explorer::explorer::explorer(cx).update(cx, |e, cx| e.run_work(Doing::Own(doing.to_string()), work, cx));
    window
        .spawn(cx, async move |cx| {
            let Some(done) = running.await else { return };
            cx.update(|window, cx| match done {
                Ok(report) => tell(&report, saves, window, cx),
                Err(reason) => super::failed(&t!("PDF"), reason, window, cx),
            })
            .ok();
        })
        .detach();
}

/// Says what was made, with a way back, and why the rest wasn't.
fn tell(report: &Report, saves: bool, window: &mut Window, cx: &mut App) {
    if let Some(first) = report.made.first() {
        let made = match report.made.len() {
            1 => t!("Made “{name}”", name = base_name(first)),
            many => t!("Made {files}", files = plural(many, "file")),
        };
        let made = if saves {
            let size = glint_model::format::format_size;
            t!(
                "{made}: {after} instead of {before}",
                made = made,
                after = size(report.after),
                before = size(report.before)
            )
        } else {
            made
        };
        let what = match report.made.len() {
            1 => UndoWhat::NewFile(base_name(first).to_owned()),
            many => UndoWhat::Convert(many),
        };
        offer_undo(report, what, made, window, cx);
        let made = report.made.iter().map(PathBuf::from);
        let folders: BTreeSet<PathBuf> = made.filter_map(|made| made.parent().map(PathBuf::from)).collect();
        for folder in folders {
            explorer(cx, |e, cx| e.reload_folder(&into_text(folder), cx));
        }
    }
    // What was stopped isn't a failure.
    if let Some((path, reason)) = report.failed.first().filter(|_| !report.stopped) {
        let title = match report.failed.len() {
            1 => t!("Nothing was made of “{name}”", name = base_name(path)),
            several => t!("Nothing was made of {files}", files = plural(several, "file")),
        };
        window.push_notification(Notification::error(reason.clone()).title(title), cx);
    }
}
