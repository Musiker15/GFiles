//! Everything in a folder's subfolders brought up into the folder itself.

use glint_model::folder_icon::is_of_the_look;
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
    /// The folders in the folder, each before the one it is in: those that are empty then can go.
    pub folders: Vec<PathBuf>,
}

/// What flattening `root` comes to. A folder that is a link to somewhere else is neither entered nor moved. `icon_of` says
/// which file in a folder its icon is in, if one is: that stays there, as everything does that says how the folder looks.
///
/// # Errors
///
/// When `root` itself can't be read, or is a link: its files are somewhere else.
pub fn plan(root: &Path, icon_of: impl Fn(&Path) -> Option<PathBuf>) -> io::Result<Plan> {
    /// Where the marks of a folder's files are on a drive without streams. They go along with each file.
    const MARKS: &str = ".glint-marks";
    if !std::fs::symlink_metadata(root)?.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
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
        let icon = icon_of(&folder);
        for entry in entries {
            let path = entry.path();
            if is_folder(&entry) {
                folders.push(path);
            } else if entry.file_type().is_ok_and(|kind| kind.is_symlink_dir()) {
                // A link to a folder.
            } else if entry.file_name() == MARKS {
                // Its lines follow the files.
            } else if entry.file_name().to_str().is_some_and(is_of_the_look)
                || icon.as_ref().is_some_and(|icon| key(icon) == key(&path))
            {
                // It says how its own folder looks, which stays with it. The one above would look so.
            } else if names.insert(key(&path)) {
                plan.moves.push(path);
            } else {
                plan.left.push(path);
            }
        }
    }
    folders.retain(|folder| !plan.closed.contains(folder));
    folders.reverse();
    plan.folders = folders;
    Ok(plan)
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
        let plan = plan(&dir, |_| None).unwrap();
        assert_eq!(
            names(&dir, &plan.moves),
            ["a/deep/er/three.txt", "a/deep/two.txt", "a/one.txt"]
        );
        assert_eq!(names(&dir, &plan.left), ["a/HERE.txt", "b/one.txt"]);
        // Each folder goes before the one it is in.
        let at = |name: &str| {
            plan.folders
                .iter()
                .position(|folder| *folder == dir.join(name))
                .unwrap()
        };
        assert!(at("a\\deep\\er") < at("a\\deep") && at("a\\deep") < at("a"));
        assert!(at("b\\empty\\too") < at("b\\empty") && at("b\\empty") < at("b"));
    }

    #[test]
    fn what_says_how_a_folder_looks_stays_with_it() {
        let dir = Dir::new("flatten-look");
        for file in [
            "a/Desktop.ini",
            "a/.gfiles-folder-3b82f6-star.ico",
            "a/one.txt",
            "a/own.ico",
            "a/other.ico",
            "b/own.ico",
        ] {
            dir.file(file);
        }
        let a = dir.join("a");
        let plan = plan(&dir, |folder| (folder == a).then(|| a.join("Own.ico"))).unwrap();
        assert_eq!(
            (names(&dir, &plan.moves), plan.left),
            (
                vec!["a/one.txt".into(), "a/other.ico".into(), "b/own.ico".into()],
                Vec::new()
            )
        );
    }

    #[test]
    fn where_marks_are_kept_beside_the_files_they_are_no_file_to_move() {
        let dir = Dir::new("flatten-marks");
        dir.file("a/.glint-marks");
        dir.file("a/one.txt");
        let plan = plan(&dir, |_| None).unwrap();
        assert_eq!(
            (names(&dir, &plan.moves), plan.left),
            (vec!["a/one.txt".into()], Vec::new())
        );
    }

    #[test]
    fn a_file_with_the_name_of_a_folder_stays() {
        let dir = Dir::new("flatten-name");
        dir.file("a/a");
        dir.file("a/b");
        assert_eq!(names(&dir, &plan(&dir, |_| None).unwrap().left), ["a/a"]);
    }

    #[test]
    fn a_link_to_another_folder_is_left_alone() {
        let dir = Dir::new("flatten-link");
        dir.file("outside/precious.txt");
        dir.file("root/a/one.txt");
        glint_win::files::make_junction(&dir.join("root/a/link"), &dir.join("outside")).unwrap();
        let root = dir.join("root");
        let plan = plan(&root, |_| None).unwrap();
        assert_eq!(names(&root, &plan.moves), ["a/one.txt"]);
        assert_eq!(names(&root, &plan.folders), ["a"]);
        // Nor is it flattened itself.
        assert!(super::plan(&dir.join("root/a/link"), |_| None).is_err());
        std::fs::remove_dir(dir.join("root/a/link")).unwrap();
    }

    #[test]
    fn a_folder_that_isnt_there_is_said() {
        assert!(plan(Path::new(r"C:\no such folder\at all"), |_| None).is_err());
    }
}
