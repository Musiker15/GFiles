//! Files that an app embedding these views shows itself, by their endings: it makes them into Markdown.

use super::sources::{Fut, Unread};
use crate::kit::prelude::*;
use glint_core::doctext::Reading;
use glint_model::entries::FileEntry;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::{PoisonError, RwLock};

/// Process-wide, as which view a file gets is asked without the app.
static ENDINGS: RwLock<BTreeSet<String>> = RwLock::new(BTreeSet::new());

type Reads = dyn Fn(&FileEntry, &mut App) -> Fut<Result<Reading, SharedString>>;

/// Makes a file into Markdown. Empty when there is nothing to show, and an error in words when it can't.
pub(super) struct Reader(Rc<Reads>);

impl Global for Reader {}

/// Has the preview show files with these `endings` as what `read` makes of them. Those of an earlier call are shown as
/// before. Glint has none.
pub fn show_for(
    cx: &mut App,
    endings: BTreeSet<String>,
    read: impl Fn(&FileEntry, &mut App) -> Fut<Result<Reading, SharedString>> + 'static,
) {
    *ENDINGS.write().unwrap_or_else(PoisonError::into_inner) = endings;
    cx.set_global(Reader(Rc::new(read)));
}

/// Whether the app shows files with this ending.
pub(super) fn shows(ending: &str) -> bool {
    let endings = ENDINGS.read().unwrap_or_else(PoisonError::into_inner);
    !endings.is_empty() && endings.contains(ending)
}

/// What the app makes of `entry`'s file.
pub(super) fn read(entry: &FileEntry, cx: &mut App) -> Fut<Result<Reading, Unread>> {
    let reading = cx.try_global::<Reader>().map(|own| own.0.clone());
    let reading = reading.map(|read| read(entry, cx));
    Box::pin(async move {
        match reading {
            Some(reading) => reading.await.map_err(|why| Unread::App(why.into())),
            None => Ok(Reading::default()),
        }
    })
}
