//! Moving items on one drive by their names alone, with the folders made and removed for it, as one step whose way back
//! is a step of the same kind. Windows' file engine isn't asked: it takes a saved page's folder along with the page,
//! asks about each name, and puts what is removed into a Recycle Bin that not every drive has.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::marks::Transfer;
use crate::marks::carry::{Uncarried, carry};
use glint_model::entries::attr;
use glint_model::paths::into_text;
use glint_win::files::{attributes, move_no_replace, set_attributes};
use std::io;
use std::path::{Path, PathBuf};

/// A folder that is made, or was removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    /// Where it is.
    pub path: PathBuf,
    /// Its `FILE_ATTRIBUTE_*` bits.
    pub attributes: u32,
}

impl Folder {
    /// One without anything special about it.
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            attributes: attr::DIRECTORY,
        }
    }
}

/// What is moved, in this order: folders are made, items are moved, folders are removed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shift {
    /// The folders to make where they aren't there, each after the one it is in.
    pub make: Vec<Folder>,
    /// Where each item is, and where it goes.
    pub moves: Vec<(PathBuf, PathBuf)>,
    /// The folders to remove where nothing is in them any more, each before the one it is in.
    pub remove: Vec<PathBuf>,
}

/// What became of a [`Shift`].
#[derive(Debug, Default)]
pub struct Shifted {
    /// What takes back all that was done. Empty when nothing was.
    pub back: Shift,
    /// What couldn't be made or moved, and why. It is where it was.
    pub failed: Vec<(PathBuf, io::Error)>,
    /// The items whose marks didn't come along.
    pub uncarried: Vec<Uncarried>,
}

/// Does `shift` on a thread of the engine's.
///
/// # Errors
///
/// When the task that runs it fails. What can't be moved is in [`Shifted::failed`].
pub async fn shift(shift: Shift) -> Result<Shifted, JoinError> {
    spawn_blocking(move || run(&shift)).await
}

fn run(shift: &Shift) -> Shifted {
    let mut done = Shifted::default();
    let mut made = Vec::new();
    for folder in &shift.make {
        match std::fs::create_dir(&folder.path) {
            Ok(()) => {
                if folder.attributes != attr::DIRECTORY {
                    // It is a folder that can be used without them, too.
                    let _ = set_attributes(&folder.path, folder.attributes);
                }
                made.push(folder.path.clone());
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists && folder.path.is_dir() => {}
            // Nothing could go where it is missing.
            Err(error) => {
                done.failed.push((folder.path.clone(), error));
                made.iter().rev().for_each(|made| drop(remove(made)));
                return done;
            }
        }
    }
    let mut moved = Vec::with_capacity(shift.moves.len());
    for (from, to) in &shift.moves {
        match move_no_replace(from, to) {
            Ok(()) => moved.push((from, to)),
            Err(error) => done.failed.push((from.clone(), error)),
        }
    }
    let pairs: Vec<(String, String)> = moved
        .iter()
        .map(|(from, to)| (into_text(from), into_text(to)))
        .collect();
    if !pairs.is_empty() {
        done.uncarried = carry(&pairs, Transfer::Move);
    }
    let mut removed: Vec<Folder> = shift.remove.iter().filter_map(|folder| remove(folder)).collect();
    removed.reverse();
    // With nothing moved, what was made for it goes again.
    if moved.is_empty() && !shift.moves.is_empty() {
        made.retain(|folder| remove(folder).is_none());
    }
    made.reverse();
    done.back = Shift {
        make: removed,
        moves: moved.into_iter().map(|(from, to)| (to.clone(), from.clone())).collect(),
        remove: made,
    };
    done
}

/// Removes the folder at `path` when nothing is in it. A link to a folder isn't one.
fn remove(path: &Path) -> Option<Folder> {
    // A folder of OneDrive has a reparse point as well, and is a folder all the same.
    if !std::fs::symlink_metadata(path).ok()?.is_dir() {
        return None;
    }
    let had = attributes(path).ok()?;
    // Windows removes no protected folder.
    let protected = had & attr::READONLY != 0;
    if protected && std::fs::read_dir(path).ok()?.next().is_none() {
        set_attributes(path, had & !attr::READONLY).ok()?;
    }
    if std::fs::remove_dir(path).is_ok() {
        return Some(Folder {
            path: path.to_path_buf(),
            attributes: had,
        });
    }
    if protected {
        // As it was, whether or not that was taken away.
        let _ = set_attributes(path, had);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A folder of the test's own, gone when it ends.
    struct Dir(PathBuf);

    impl Dir {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let next = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("glint-shift-{}-{next}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn at(&self, path: &str) -> PathBuf {
            self.0.join(path)
        }

        fn file(&self, path: &str) -> PathBuf {
            let path = self.at(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, path.to_str().unwrap()).unwrap();
            path
        }

        /// Everything in it, files with a mark of what they were called first.
        fn all(&self) -> Vec<String> {
            fn walk(at: &Path, root: &Path, all: &mut Vec<String>) {
                for entry in std::fs::read_dir(at).unwrap() {
                    let path = entry.unwrap().path();
                    let name = path.strip_prefix(root).unwrap().to_str().unwrap().replace('\\', "/");
                    if path.is_dir() {
                        all.push(format!("{name}/"));
                        walk(&path, root, all);
                    } else {
                        all.push(name);
                    }
                }
            }
            let mut all = Vec::new();
            walk(&self.0, &self.0, &mut all);
            all.sort();
            all
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    #[test]
    fn the_way_back_brings_folders_back_that_had_nothing_left_in_them() {
        let dir = Dir::new();
        // Windows' own engine takes the folder of a saved page along with the page.
        let from = ["sub/page.htm", "sub/page_files/img.png", "sub/deep/er/a.txt"].map(|path| dir.file(path));
        dir.file("sub/deep/stays.txt");
        set_attributes(
            &dir.at("sub/page_files"),
            attr::DIRECTORY | attr::HIDDEN | attr::READONLY,
        )
        .unwrap();
        let before = dir.all();
        let shift = Shift {
            moves: from
                .iter()
                .map(|from| (from.clone(), dir.0.join(from.file_name().unwrap())))
                .collect(),
            remove: ["sub/deep/er", "sub/deep", "sub/page_files", "sub"]
                .map(|path| dir.at(path))
                .into(),
            ..Shift::default()
        };
        let done = run(&shift);
        assert!(done.failed.is_empty(), "{:?}", done.failed);
        assert_eq!(
            dir.all(),
            [
                "a.txt",
                "img.png",
                "page.htm",
                "sub/",
                "sub/deep/",
                "sub/deep/stays.txt"
            ]
        );
        let back = run(&done.back);
        assert_eq!(dir.all(), before);
        let had = attributes(&dir.at("sub/page_files")).unwrap();
        assert_eq!(had & (attr::HIDDEN | attr::READONLY), attr::HIDDEN | attr::READONLY);
        // And once more the way it went first.
        assert_eq!(run(&back.back).back.moves.len(), 3);
        assert_eq!(dir.all().len(), 6);
        // Windows won't let a protected folder go when the test ends.
        run(&Shift {
            remove: vec![dir.at("sub/page_files")],
            ..Shift::default()
        });
    }

    #[test]
    fn nothing_is_replaced_and_what_moved_can_go_back() {
        let dir = Dir::new();
        let (a, b, gone) = (dir.file("a.txt"), dir.file("b.txt"), dir.at("gone.txt"));
        let new = dir.at("new");
        dir.file("new/b.txt");
        let shift = Shift {
            make: vec![Folder::new(new.clone())],
            moves: [&a, &b, &gone]
                .map(|from| (from.clone(), new.join(from.file_name().unwrap())))
                .into(),
            remove: Vec::new(),
        };
        let done = run(&shift);
        let failed: Vec<&PathBuf> = done.failed.iter().map(|(path, _)| path).collect();
        assert_eq!(failed, [&b, &gone]);
        assert_eq!(done.failed[0].1.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(
            std::fs::read_to_string(new.join("b.txt")).unwrap(),
            dir.at("new/b.txt").to_str().unwrap()
        );
        assert_eq!(done.back.moves, [(new.join("a.txt"), a)]);
        assert!(done.back.remove.is_empty(), "the folder was there before");
    }

    #[test]
    fn a_folder_made_for_what_doesnt_come_goes_again() {
        let dir = Dir::new();
        let shift = Shift {
            make: vec![Folder::new(dir.at("new"))],
            moves: vec![(dir.at("gone"), dir.at("new/gone"))],
            remove: Vec::new(),
        };
        let done = run(&shift);
        assert_eq!((done.back, done.failed.len()), (Shift::default(), 1));
        assert_eq!(dir.all(), [""; 0]);
        // Nor does anything move when it can't be made.
        let file = dir.file("a.txt");
        let shift = Shift {
            make: vec![Folder::new(dir.at("missing/new"))],
            moves: vec![(file, dir.at("missing/new/a.txt"))],
            remove: Vec::new(),
        };
        assert_eq!(run(&shift).failed.len(), 1);
        assert_eq!(dir.all(), ["a.txt"]);
    }
}
