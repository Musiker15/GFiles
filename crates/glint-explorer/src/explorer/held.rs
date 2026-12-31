//! What a program has open can't be deleted, moved or renamed. Windows has a dialog of its own for that, which names the
//! program and leaves the rest to the person. Here it is asked first ([`Ask::Held`]), where the program can be closed too.

use super::errors::FileOpError;
use super::model::Explorer;
use super::ops::run_op;
use super::ops_types::{Ask, FileOp, HeldAnswer, HeldAsk, OnHeld};
use super::types::ExplorerEvent;
use glint_core::held::Going;
use gpui_kit::{AsyncApp, WeakEntity};
use std::path::{Component, Path, PathBuf};

/// The items that leave their place with `op`, and how.
pub(super) fn leaving(op: &FileOp) -> Option<(Vec<PathBuf>, Going)> {
    match op {
        FileOp::Delete { paths, .. } => Some((paths.clone(), Going::Deleted)),
        FileOp::Move { sources, dest } => {
            let stay = sources.iter().all(|source| same_drive(source, dest));
            Some((sources.clone(), if stay { Going::Moved } else { Going::Deleted }))
        }
        FileOp::Rename { path, .. } => Some((vec![path.clone()], Going::Moved)),
        // What comes back or is deleted from the Recycle Bin no program has open, and copying leaves everything there.
        FileOp::Copy { .. }
        | FileOp::CopyInto { .. }
        | FileOp::MoveBack { .. }
        | FileOp::Restore { .. }
        | FileOp::Purge { .. } => None,
    }
}

/// Whether both paths begin with the same drive.
fn same_drive(one: &Path, other: &Path) -> bool {
    let drive = |path: &Path| match path.components().next() {
        Some(Component::Prefix(prefix)) => Some(prefix.as_os_str().to_ascii_lowercase()),
        _ => None,
    };
    drive(one) == drive(other)
}

/// Takes `items` out of `op`.
fn without(op: &mut FileOp, items: &[PathBuf]) {
    if let FileOp::Delete { paths, .. } | FileOp::Move { sources: paths, .. } = op {
        paths.retain(|path| !items.contains(path));
    }
}

/// Whether `op` may go on: asks what to do about items that a program has open, until none is left or the person has had
/// enough. What they skip is taken out of `op`.
pub(super) async fn out_of_the_way(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, op: &mut FileOp) -> bool {
    loop {
        let Some((paths, going)) = leaving(op) else { return true };
        if paths.is_empty() {
            return false;
        }
        let count = paths.len();
        let Ok(looking) = this.update(cx, |this, _| this.source.in_the_way(paths, going)) else {
            return false;
        };
        let Some(held) = looking.await else { return true };
        let others = held.items.len() < count;
        let (answer, heard) = HeldAnswer::new();
        let items = held.items.clone();
        let question = Ask::Held(HeldAsk { held, others, answer });
        this.update(cx, |_, cx| cx.emit(ExplorerEvent::Ask(question))).ok();
        match heard.recv().await {
            Ok(OnHeld::Again) => {}
            Ok(OnHeld::Skip) => without(op, &items),
            Err(_) => return false,
        }
    }
}

/// Gives the item at `path` the name `name`, once no program keeps it. Resolves `false` when the person cancelled.
///
/// # Errors
///
/// As [`run_op`]'s.
pub(super) async fn rename(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    path: &Path,
    name: &str,
) -> Result<bool, FileOpError> {
    let mut op = FileOp::Rename {
        path: path.to_path_buf(),
        name: name.into(),
    };
    if !out_of_the_way(this, cx, &mut op).await {
        return Ok(false);
    }
    run_op(this, cx, op).await
}
