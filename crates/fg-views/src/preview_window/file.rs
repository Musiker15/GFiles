//! The file a preview window stays with: whether it was written since, went somewhere else, or is gone.

use fg_import::by_number::{Identity, identity_of, path_of};
use glint_explorer::core_bridge::entry_at;
use glint_model::entries::{FileEntry, is_online_only};
use std::path::{Component, Path, PathBuf};

/// What became of the file.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum News {
    /// It is there, as this: written since, or with another name or in another folder.
    Now(FileEntry),
    /// It is there again after it was not, as this.
    Back(FileEntry),
    /// It isn't there, or its drive can't be reached.
    Gone,
}

/// The file, as it was seen last.
#[derive(Clone, Debug)]
pub(super) struct File {
    path: PathBuf,
    /// Its drive, and its number there, once they were read. It keeps them when it is moved on its drive or renamed.
    identity: Option<Identity>,
    seen: Option<FileEntry>,
    /// It wasn't there at the last look. A program that saves a file may put a new one in its place: only at the second
    /// look in a row it is gone.
    missed: bool,
}

/// What of two looks at a file has to be the same for it not to have changed.
fn is_as_before(before: &FileEntry, now: &FileEntry) -> bool {
    before.path == now.path
        && before.modified == now.modified
        && before.size == now.size
        && is_online_only(before) == is_online_only(now)
}

/// The top of the drive or share that `path` is on.
fn root_of(path: &Path) -> Option<PathBuf> {
    let mut parts = path.components();
    let (Some(prefix @ Component::Prefix(_)), Some(root @ Component::RootDir)) = (parts.next(), parts.next()) else {
        return None;
    };
    Some([prefix, root].iter().collect())
}

/// Whether `path` is in the Recycle Bin of its drive.
fn is_deleted(path: &Path) -> bool {
    path.components()
        .any(|part| part.as_os_str().eq_ignore_ascii_case("$Recycle.Bin"))
}

impl File {
    pub(super) fn new(entry: &FileEntry) -> Self {
        File {
            path: entry.path.clone(),
            identity: None,
            seen: Some(entry.clone()),
            missed: false,
        }
    }

    /// Looks at the disk, which isn't work for the UI thread: what became of the file since the last look, if anything.
    pub(super) fn look(&mut self) -> Option<News> {
        if let Some(now) = entry_at(&self.path).filter(|now| !now.dir) {
            return self.saw(now);
        }
        if !self.missed {
            self.missed = true;
            return None;
        }
        let elsewhere = self
            .identity
            .zip(root_of(&self.path))
            .and_then(|(file, root)| path_of(&root, file.number).filter(|path| identity_of(path) == Some(file)))
            .filter(|path| !is_deleted(path))
            .and_then(|path| entry_at(&path))
            .filter(|now| !now.dir);
        if let Some(now) = elsewhere {
            return self.saw(now);
        }
        self.seen.take().map(|_| News::Gone)
    }

    fn saw(&mut self, now: FileEntry) -> Option<News> {
        let changed = !self.seen.as_ref().is_some_and(|before| is_as_before(before, &now));
        // Deleted and put back between two looks it is as it was, but its preview has let go of it.
        let is_back = self.seen.is_none() || (self.missed && !changed);
        self.missed = false;
        if changed || self.identity.is_none() {
            // A new file may have taken its place, with a number of its own.
            self.identity = identity_of(&now.path);
        }
        self.path.clone_from(&now.path);
        self.seen = Some(now.clone());
        if is_back {
            Some(News::Back(now))
        } else {
            changed.then_some(News::Now(now))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            // Followed, a file has its long path, which that of the user's folder may not be.
            let long = fs::canonicalize(std::env::temp_dir()).unwrap();
            let temp = PathBuf::from(long.to_str().unwrap().trim_start_matches(r"\\?\"));
            let top = temp.join(format!("gfiles-preview-window-{name}-{}", std::process::id()));
            fs::remove_dir_all(&top).ok();
            fs::create_dir_all(top.join("deeper")).unwrap();
            fs::write(top.join("a.txt"), "one").unwrap();
            Folder(top)
        }

        fn file(&self) -> File {
            let mut file = File::new(&entry_at(&self.0.join("a.txt")).unwrap());
            assert_eq!(file.look(), None, "nothing happened yet");
            file
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).ok();
        }
    }

    fn path(news: Option<News>) -> PathBuf {
        match news {
            Some(News::Now(entry)) => entry.path,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_file_written_since_is_told_once() {
        let folder = Folder::new("written");
        let mut file = folder.file();
        fs::write(folder.0.join("a.txt"), "one and two").unwrap();
        assert_eq!(path(file.look()), folder.0.join("a.txt"));
        assert_eq!(file.look(), None);
    }

    #[test]
    fn it_is_followed_to_its_new_name_and_folder() {
        let folder = Folder::new("moved");
        let mut file = folder.file();
        fs::rename(folder.0.join("a.txt"), folder.0.join("b.txt")).unwrap();
        assert_eq!(file.look(), None, "another may come in its place");
        assert_eq!(path(file.look()), folder.0.join("b.txt"));
        fs::rename(folder.0.join("b.txt"), folder.0.join("deeper/b.txt")).unwrap();
        file.look();
        assert_eq!(path(file.look()), folder.0.join("deeper/b.txt"));
        assert_eq!(file.look(), None);
    }

    /// Many programs save so: the file gets the name of a copy, and a new one is written under its own.
    #[test]
    fn a_new_file_in_its_place_is_the_file() {
        let folder = Folder::new("replaced");
        let (mut file, own) = (folder.file(), folder.0.join("a.txt"));
        fs::rename(&own, folder.0.join("a.bak")).unwrap();
        assert_eq!(file.look(), None);
        fs::write(&own, "another one").unwrap();
        assert_eq!(path(file.look()), own);
        // It is the new one that is followed from then on.
        fs::rename(&own, folder.0.join("c.txt")).unwrap();
        file.look();
        assert_eq!(path(file.look()), folder.0.join("c.txt"));
    }

    #[test]
    fn a_deleted_one_is_gone_until_it_is_there_again() {
        let folder = Folder::new("deleted");
        let (mut file, own) = (folder.file(), folder.0.join("a.txt"));
        fs::remove_file(&own).unwrap();
        assert_eq!(file.look(), None);
        assert_eq!(file.look(), Some(News::Gone));
        assert_eq!(file.look(), None, "told once");
        fs::write(&own, "one").unwrap();
        assert!(matches!(file.look(), Some(News::Back(entry)) if entry.path == own));
        assert_eq!(file.look(), None);
        // Taken back before it is told that it is gone.
        let aside = folder.0.join("aside.txt");
        fs::rename(&own, &aside).unwrap();
        assert_eq!(file.look(), None);
        fs::rename(&aside, &own).unwrap();
        assert!(matches!(file.look(), Some(News::Back(_))));
        // A folder of that name is another thing.
        fs::remove_file(&own).unwrap();
        fs::create_dir(&own).unwrap();
        file.look();
        assert_eq!(file.look(), Some(News::Gone));
    }

    /// The folder may be another drive's, where the same number is another file's.
    #[test]
    fn a_number_of_another_drive_is_not_followed() {
        let folder = Folder::new("drive");
        let mut file = folder.file();
        fs::rename(folder.0.join("a.txt"), folder.0.join("b.txt")).unwrap();
        file.identity.as_mut().unwrap().volume ^= 1;
        assert_eq!(file.look(), None);
        assert_eq!(file.look(), Some(News::Gone));
    }

    #[test]
    fn what_is_in_the_bin_is_deleted() {
        assert!(is_deleted(Path::new(r"C:\$RECYCLE.BIN\S-1-5-21\$RABC.txt")));
        assert!(!is_deleted(Path::new(r"C:\Recycle.Bin\a.txt")));
        assert_eq!(root_of(Path::new(r"C:\x\a.txt")), Some(r"C:\".into()));
        assert_eq!(root_of(Path::new(r"\\nas\share\a.txt")), Some(r"\\nas\share\".into()));
        assert_eq!(root_of(Path::new("a.txt")), None);
    }
}
