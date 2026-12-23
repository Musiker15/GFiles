mod accounts;
mod change;
mod combined;
mod compatibility;
mod count;
mod cover;
mod cover_kept;
mod details;
mod drive;
mod elevated;
mod hashes;
mod icons;
mod library;
mod link;
mod overview;
mod rights;
mod signatures;
mod subject;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// A folder of a test's own in `%TEMP%`, gone when it is dropped.
pub(crate) struct Dir(PathBuf);

impl Dir {
    pub(crate) fn new(name: &str) -> Self {
        // Tests run at once, and two may choose one name.
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("fg-properties-{name}-{}-{next}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Windows tells long names back, and a temp folder may be given by its short one (`RUNNER~1`).
        let long = std::fs::canonicalize(&dir).unwrap();
        Self(long.to_str().unwrap().strip_prefix(r"\\?\").unwrap().into())
    }

    /// Writes `contents` to `path` in it, with the folders above, and gives the whole path.
    pub(crate) fn file(&self, path: &str, contents: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, contents).unwrap();
        path
    }

    /// Makes the folder `path` in it.
    pub(crate) fn folder(&self, path: &str) -> PathBuf {
        let path = self.0.join(path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }
}

impl std::ops::Deref for Dir {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
