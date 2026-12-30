//! What was run on each database, kept between runs in a file of its own.

use glint_explorer::persistence::write_atomic;
use glint_model::paths::into_text;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::Path;

/// The file, in the folder with the settings.
pub(super) const FILE: &str = "database-history.json";
/// So many databases have one, those used last.
const MOST: usize = 30;

/// What was run on a database, the last first.
#[derive(Clone, Deserialize, Serialize)]
struct Of {
    path: String,
    sql: Vec<String>,
}

/// Whether both are the same file. Windows takes a path in any case for it.
fn is_same(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

/// What is kept in `file`. One that can't be read counts as empty.
fn read(file: &Path) -> Vec<Of> {
    let bytes = fs::read(file).unwrap_or_default();
    serde_json::from_slice(&bytes).unwrap_or_default()
}

/// What was run on the database at `path`, the last first, as `file` has it.
pub(super) fn of(file: &Path, path: &Path) -> Vec<String> {
    let path = into_text(path.to_path_buf());
    let mut all = read(file).into_iter();
    all.find(|of| is_same(&of.path, &path))
        .map_or_else(Vec::new, |of| of.sql)
}

/// Keeps `sql` in `file` as what was run on the database at `path`, or nothing of it if there is none.
///
/// # Errors
///
/// When the file can't be written.
pub(super) fn keep(file: &Path, path: &Path, sql: Vec<String>) -> io::Result<()> {
    let path = into_text(path.to_path_buf());
    let mut all = read(file);
    all.retain(|of| !is_same(&of.path, &path));
    if !sql.is_empty() {
        all.insert(0, Of { path, sql });
    }
    all.truncate(MOST);
    let text = serde_json::to_vec(&all).map_err(io::Error::other)?;
    write_atomic(file, &text).map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A folder that is there for as long as it is used.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("fg-database-history-{}-{name}", std::process::id()));
            fs::create_dir_all(&folder).expect("a folder");
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).ok();
        }
    }

    #[test]
    fn each_database_has_its_own_and_the_oldest_go() {
        let folder = Folder::new("each");
        let file = folder.0.join(FILE);
        let (shop, other) = (Path::new("C:\\Shop.db"), Path::new("C:\\other.db"));
        assert_eq!(of(&file, shop), [""; 0]);
        keep(&file, shop, vec!["b".into(), "a".into()]).expect("kept");
        keep(&file, other, vec!["c".into()]).expect("kept");
        assert_eq!(of(&file, Path::new("c:\\shop.DB")), ["b", "a"]);
        keep(&file, shop, Vec::new()).expect("kept");
        assert_eq!(of(&file, shop), [""; 0]);
        assert!(!fs::read_to_string(&file).expect("text").contains("hop"));
        for n in 0..MOST {
            keep(&file, Path::new(&format!("C:\\{n}.db")), vec!["d".into()]).expect("kept");
        }
        assert_eq!(of(&file, other), [""; 0]);
        assert_eq!(of(&file, Path::new("C:\\0.db")), ["d"]);
    }

    #[test]
    fn a_file_that_is_broken_begins_anew() {
        let folder = Folder::new("broken");
        let file = folder.0.join(FILE);
        fs::write(&file, "[{").expect("written");
        let path = Path::new("C:\\a.db");
        assert_eq!(of(&file, path), [""; 0]);
        keep(&file, path, vec!["a".into()]).expect("kept");
        assert_eq!(of(&file, path), ["a"]);
    }
}
