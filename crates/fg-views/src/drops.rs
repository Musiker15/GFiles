//! Files held over the sidebar, the tiles of the home page and the tabs, and let go there. The list, the grid, the
//! columns and the address bar are Glint's and answer for themselves (`glint_views::drops`).

use glint_explorer::explorer::{Explorer, droppable, explorer};
use glint_explorer::platform::dragdrop::{Answer, are_promised};
use glint_kit::kit::prelude::*;
use glint_model::location::{Location, Place};
use glint_model::paths::{into_text, is_device_path};
use glint_views::drops;
use std::path::PathBuf;
use std::time::Duration;

/// How long files are held over a closed row before it opens, and over a tab before it comes to the front
/// (`Constants.cs:195-196`).
pub(crate) const OPENS_ROW: Duration = Duration::from_millis(500);
pub(crate) const OPENS_TAB: Duration = Duration::from_millis(1300);

/// The folder that `files` dropped on `location` go into. `None` where that does nothing: a page of the app's own, an
/// archive in which nothing can be changed, the folder they are all in, and a folder among them or in one of them.
fn folder(location: &Location, files: &[PathBuf], cx: &App) -> Option<PathBuf> {
    let folder = location.to_path_buf();
    let takes = match location {
        // What has yet to be made can't be deleted.
        Location::Place(place) => {
            *place == Place::RecycleBin && !are_promised(files) && files.iter().any(|file| droppable(file, &folder))
        }
        Location::Archive { .. } => {
            // What is on a phone has no path to pack it by.
            let can_come = !files.iter().any(|file| is_device_path(&into_text(file)));
            can_come
                && explorer(cx).read(cx).is_in_changeable_archive(&folder)
                && files.iter().any(|file| droppable(file, &folder))
        }
        Location::Disk(_) | Location::Device(_) => files.iter().any(|file| droppable(file, &folder)),
    };
    (takes && !files.is_empty()).then_some(folder)
}

/// Says what letting go of the dragged files over `location`, called `name`, would do, and gives whether it would do
/// anything. Where it wouldn't, no answer is given, which refuses them.
pub(crate) fn answer(location: &Location, name: &str, event: &DragMoveEvent<ExternalPaths>, cx: &App) -> bool {
    let Some(folder) = folder(location, drops::dragged(event), cx) else {
        return false;
    };
    drops::answer(cx, Answer::Accept(drops::into_folder(name, &folder, cx)));
    true
}

/// Copies, moves or links the files let go over `location`, as the drag says.
pub(crate) fn take(location: &Location, files: &ExternalPaths, cx: &mut App) {
    let files = files.paths().to_vec();
    let Some(folder) = folder(location, &files, cx) else {
        return;
    };
    let Some(action) = drops::action(&files, &folder, cx) else {
        return;
    };
    explorer(cx).update(cx, |_, cx| Explorer::drop_files(files, &folder, action, cx).detach());
}

/// What of a view, by its key, files are held over: it lights where they can be let go, and may open after a while.
pub(crate) struct Held<K> {
    over: Option<(K, bool)>,
    opening: Option<Task<()>>,
}

impl<K> Default for Held<K> {
    fn default() -> Self {
        Self {
            over: None,
            opening: None,
        }
    }
}

impl<K: PartialEq + 'static> Held<K> {
    /// The files are over `key`, which takes them or doesn't. Held there for `after`, they have `open` done, once.
    pub(crate) fn enter<V: 'static>(
        &mut self,
        key: K,
        takes: bool,
        after: Duration,
        open: Option<impl FnOnce(&mut V, &mut Context<V>) + 'static>,
        cx: &mut Context<V>,
    ) {
        if let Some((over, taken)) = &mut self.over
            && *over == key
        {
            if *taken != takes {
                *taken = takes;
                cx.notify();
            }
            return;
        }
        self.over = Some((key, takes));
        // The one before is dropped with its task, and so never opens.
        self.opening = open.map(|open| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(after).await;
                this.update(cx, |this, cx| {
                    if cx.has_active_drag() {
                        open(this, cx);
                    }
                })
                .ok();
            })
        });
        cx.notify();
    }

    /// The files aren't over `key`, or no longer.
    pub(crate) fn leave<V: 'static>(&mut self, key: &K, cx: &mut Context<V>) {
        if self.over.as_ref().is_some_and(|(over, _)| over == key) {
            self.let_go();
            cx.notify();
        }
    }

    /// They are over nothing. A drag that leaves the window or is cancelled tells no element, so a view calls this as
    /// it draws without one.
    pub(crate) fn let_go(&mut self) {
        self.over = None;
        self.opening = None;
    }

    /// Whether `key` is what they would go into.
    pub(crate) fn lights(&self, key: &K) -> bool {
        self.over.as_ref().is_some_and(|(over, takes)| over == key && *takes)
    }
}

/// The look of what the files would go into.
pub(crate) fn lit<E: Styled>(element: E, accent: Hsla) -> E {
    element.border_1().border_color(accent).bg(accent.opacity(0.15))
}
