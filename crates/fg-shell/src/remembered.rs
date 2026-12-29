//! What is kept of where someone was, without the open folders with a password: their names are encrypted on the disk,
//! and stay so.

use glint_core::fsx::in_locked_folder;
use glint_model::location::Location;
use glint_model::rank::Visit;
use glint_model::store::{AppState, FolderView, OrderedMap, Session, SessionPane};
use std::path::Path;

/// The explorer's share of what is kept between runs.
pub(crate) struct Remembered {
    pub(crate) last_folder: Option<Location>,
    pub(crate) session: Option<Session>,
    pub(crate) visits: OrderedMap<Visit>,
    pub(crate) folder_views: OrderedMap<FolderView>,
}

impl Remembered {
    /// That of `app`.
    pub(crate) fn of(app: &AppState) -> Self {
        let mut session = app.session.clone();
        for pane in session.iter_mut().flat_map(|session| &mut session.panes) {
            clean(pane);
        }
        Self {
            last_folder: app.last_folder.clone().filter(|folder| !is_locked(folder)),
            session,
            visits: without(&app.visits),
            folder_views: without(&app.folder_views),
        }
    }
}

fn is_locked(folder: &Location) -> bool {
    in_locked_folder(&folder.to_path_buf())
}

/// Has the home page for each tab of `pane` that is in one, so that the others keep their numbers.
fn clean(pane: &mut SessionPane) {
    // What someone calls a tab may say as much as the name of its folder, or of one beside that.
    let mut nameless = Vec::new();
    for (at, path) in pane.paths.iter_mut().enumerate().filter(|(_, path)| is_locked(path)) {
        *path = Location::default();
        nameless.push(at);
    }
    for set in pane.sets.iter_mut().flatten() {
        if set.set.folders.paths.iter().any(is_locked) {
            nameless.push(set.tab);
        }
        clean(&mut set.set.folders);
    }
    for at in nameless {
        if let Some(name) = pane.names.as_mut().and_then(|names| names.get_mut(at)) {
            *name = None;
        }
    }
}

/// `all` but what goes by a path in one.
fn without<V: Clone>(all: &OrderedMap<V>) -> OrderedMap<V> {
    let mut kept = all.clone();
    for (key, _) in all.iter().filter(|(key, _)| in_locked_folder(Path::new(key))) {
        kept.remove(key);
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::store::{FolderSet, SessionSet};

    #[test]
    fn nothing_of_an_open_folder_with_a_password_is_kept() {
        // A place of its own, as all tests of this process share which are locked.
        let open = r"C:\fg-remembered\Safe";
        glint_core::fsx::set_locked_folders(&[open.into()]);
        let inside = Location::parse(r"C:\fg-remembered\Safe\Letters");
        let outside = Location::parse(r"C:\fg-remembered\Safer");
        let pane = |paths: &[&Location]| SessionPane {
            paths: paths.iter().map(|path| (*path).clone()).collect(),
            names: Some(paths.iter().map(|path| Some(path.text().into_owned())).collect()),
            ..SessionPane::default()
        };
        let set = SessionSet {
            tab: 1,
            set: FolderSet {
                folders: pane(&[&outside, &inside]),
                ..FolderSet::default()
            },
            ..SessionSet::default()
        };
        let mut app = AppState {
            last_folder: Some(inside.clone()),
            session: Some(Session {
                panes: vec![SessionPane {
                    sets: Some(vec![set]),
                    ..pane(&[&inside, &outside, &outside])
                }],
                ..Session::default()
            }),
            ..AppState::default()
        };
        for folder in [&inside, &outside] {
            app.visits
                .insert(folder.map_key().into_owned(), Visit { count: 1, last: 1 });
            app.folder_views.insert(folder.lower_key(), FolderView::default());
        }
        let kept = Remembered::of(&app);
        assert_eq!(kept.last_folder, None);
        assert_eq!((kept.visits.len(), kept.folder_views.len()), (1, 1));
        let home = Location::default();
        let session = kept.session.expect("a session");
        assert_eq!(session.panes[0].paths, [home.clone(), outside.clone(), outside.clone()]);
        assert_eq!(
            (session.panes[0].name_of(0), session.panes[0].name_of(2)),
            (None, Some(&*outside.text()))
        );
        let sets = session.panes[0].sets.as_ref().expect("a set");
        assert_eq!(sets[0].set.folders.paths, [outside, home]);
        // Its second pane is in one, which the name can be about.
        assert_eq!(session.panes[0].name_of(1), None);
        glint_core::fsx::set_locked_folders(&[]);
    }
}
