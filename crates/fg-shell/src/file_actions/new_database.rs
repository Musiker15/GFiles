//! An empty database of `SQLite` in the folder shown.

use super::{failed, name_of, select};
use crate::actions::explorer;
use fg_database::{Open, Refused};
use glint_explorer::explorer::{UndoAction, UndoWhat};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use std::path::{Path, PathBuf};

/// Makes a database called `name` in `folder`, with a number after it if there is something of that name. Says where it is.
///
/// # Errors
///
/// When it can't be made there.
fn make(folder: &Path, name: &str) -> Result<PathBuf, Refused> {
    let numbered = (2..).map(|n| format!("{name} ({n})"));
    let paths = std::iter::once(name.to_owned()).chain(numbered);
    let mut paths = paths.map(|name| folder.join(format!("{name}.sqlite")));
    let path = paths.find(|path| !path.exists()).unwrap_or_default();
    Open::make(&path).map(|()| path)
}

/// Makes one in `folder`, whose name can be typed at once.
pub(super) fn open(folder: PathBuf, window: &mut Window, cx: &mut App) {
    let into = folder.clone();
    let making = cx.background_spawn(async move {
        // For translators: the name a new database is given on the disk, before its ".sqlite".
        make(&into, &t!("New database"))
    });
    window
        .spawn(cx, async move |cx| {
            let made = making.await;
            cx.update(|window, cx| match made {
                Ok(path) => {
                    explorer(cx, |e, cx| {
                        let what = UndoWhat::NewFile(name_of(&path));
                        e.remember_undo(what, UndoAction::Recycle(vec![path.clone()]), cx);
                    });
                    select(&folder, vec![path], true, cx);
                }
                Err(refused) => failed(&t!("New SQLite database"), refused.says, window, cx),
            })
            .ok();
        })
        .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_one_takes_no_name_that_is_there() {
        let folder = std::env::temp_dir().join(format!("gfiles-new-database-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let names: Vec<_> = (0..3)
            .map(|_| make(&folder, "New").map(|path| name_of(&path)))
            .collect();
        let sizes = std::fs::read_dir(&folder).expect("read").map(|file| {
            let file = file.expect("a file");
            file.metadata().expect("read").len()
        });
        let sizes: Vec<u64> = sizes.collect();
        std::fs::remove_dir_all(&folder).ok();
        let names: Vec<String> = names.into_iter().map(|name| name.expect("made")).collect();
        assert_eq!(names, ["New.sqlite", "New (2).sqlite", "New (3).sqlite"]);
        // Each of them is one already, with a first page, and not just an empty file.
        assert!(sizes.len() == 3 && sizes.iter().all(|size| *size >= 512), "{sizes:?}");
        assert!(make(&folder.join("absent"), "New").is_err());
    }
}
