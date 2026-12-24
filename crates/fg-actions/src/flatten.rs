//! Everything in a folder's subfolders brought up into the folder itself.

use glint_model::paths::into_text;
use std::collections::HashSet;
use std::io;
use std::os::windows::fs::FileTypeExt as _;
use std::path::{Path, PathBuf};

/// What flattening a folder comes to. Nothing is changed by making it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// The files that move into the folder.
    pub moves: Vec<PathBuf>,
    /// The files that stay where they are, because the folder has something of that name.
    pub left: Vec<PathBuf>,
    /// The folders that couldn't be read. They stay as they are.
    pub closed: Vec<PathBuf>,
}

/// What flattening `root` comes to. A folder that is a link to somewhere else is neither entered nor moved.
///
/// # Errors
///
/// When `root` itself can't be read.
pub fn plan(root: &Path) -> io::Result<Plan> {
    let mut plan = Plan::default();
    let mut names = HashSet::new();
    let mut folders = Vec::new();
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        names.insert(key(&entry.path()));
        if is_folder(&entry) {
            folders.push(entry.path());
        }
    }
    // The files of the folders above come first: of two with one name, the one less deep moves.
    let mut at = 0;
    while let Some(folder) = folders.get(at).cloned() {
        at += 1;
        let Ok(entries) = std::fs::read_dir(&folder).and_then(Iterator::collect::<io::Result<Vec<_>>>) else {
            plan.closed.push(folder);
            continue;
        };
        for entry in entries {
            let path = entry.path();
            if is_folder(&entry) {
                folders.push(path);
            } else if entry.file_type().is_ok_and(|kind| kind.is_symlink_dir()) {
                // A link to a folder.
            } else if names.insert(key(&path)) {
                plan.moves.push(path);
            } else {
                plan.left.push(path);
            }
        }
    }
    Ok(plan)
}

/// The folders in `root` with nothing in them but such folders, each only once: not the ones within another.
#[must_use]
pub fn empty_folders(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(entries) = std::fs::read_dir(root) else {
        return found;
    };
    for entry in entries.flatten() {
        if !is_folder(&entry) {
            continue;
        }
        if is_empty(&entry.path()) {
            found.push(entry.path());
        } else {
            found.extend(empty_folders(&entry.path()));
        }
    }
    found
}

/// Whether `folder` has nothing in it but folders that have nothing in them. One that can't be read isn't empty.
fn is_empty(folder: &Path) -> bool {
    std::fs::read_dir(folder).is_ok_and(|mut entries| {
        entries.all(|entry| entry.is_ok_and(|entry| is_folder(&entry) && is_empty(&entry.path())))
    })
}

/// Whether `entry` is a folder itself and not a link to one.
fn is_folder(entry: &std::fs::DirEntry) -> bool {
    // A link says that it is one, and not that it is a folder.
    entry.file_type().is_ok_and(|kind| kind.is_dir())
}

/// The name of `path` as Windows compares names.
fn key(path: &Path) -> String {
    into_text(Path::new(path.file_name().unwrap_or_default())).to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcut::tests::Dir;

    fn names(root: &Path, paths: &[PathBuf]) -> Vec<String> {
        let mut names: Vec<String> = paths
            .iter()
            .map(|path| path.strip_prefix(root).unwrap().to_str().unwrap().replace('\\', "/"))
            .collect();
        names.sort();
        names
    }

    #[test]
    fn files_come_up_unless_their_name_is_taken() {
        let dir = Dir::new("flatten");
        for file in [
            "here.txt",
            "a/one.txt",
            "a/HERE.txt",
            "a/deep/two.txt",
            "b/one.txt",
            "a/deep/er/three.txt",
        ] {
            dir.file(file);
        }
        dir.folder("b/empty/too");
        let plan = plan(&dir).unwrap();
        assert_eq!(
            names(&dir, &plan.moves),
            ["a/deep/er/three.txt", "a/deep/two.txt", "a/one.txt"]
        );
        assert_eq!(names(&dir, &plan.left), ["a/HERE.txt", "b/one.txt"]);
        assert_eq!(names(&dir, &empty_folders(&dir)), ["b/empty"], "nothing has moved yet");
    }

    #[test]
    fn a_file_with_the_name_of_a_folder_stays() {
        let dir = Dir::new("flatten-name");
        dir.file("a/a");
        dir.file("a/b");
        assert_eq!(names(&dir, &plan(&dir).unwrap().left), ["a/a"]);
    }

    #[test]
    fn a_link_to_another_folder_is_left_alone() {
        let dir = Dir::new("flatten-link");
        dir.file("outside/precious.txt");
        dir.file("root/a/one.txt");
        glint_win::files::make_junction(&dir.join("root/a/link"), &dir.join("outside")).unwrap();
        let root = dir.join("root");
        let plan = plan(&root).unwrap();
        assert_eq!(names(&root, &plan.moves), ["a/one.txt"]);
        std::fs::remove_file(dir.join("root/a/one.txt")).unwrap();
        assert!(empty_folders(&root).is_empty(), "the link is something");
        std::fs::remove_dir(dir.join("root/a/link")).unwrap();
        assert_eq!(names(&root, &empty_folders(&root)), ["a"]);
    }

    #[test]
    fn a_folder_that_isnt_there_is_said() {
        assert!(plan(Path::new(r"C:\no such folder\at all")).is_err());
    }
}
