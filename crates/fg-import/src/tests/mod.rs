mod archive;
mod follow;
mod found;
mod layouts;
mod marks;
mod registry;
mod settings;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// A folder of a test's own in `%TEMP%`, gone when it is dropped.
pub(crate) struct Dir(PathBuf);

impl Dir {
    pub(crate) fn new(name: &str) -> Self {
        // Tests run at once, and two may choose one name.
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("fg-import-{name}-{}-{next}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // %TEMP% may be a short name (RUNNER~1), and Windows names a file it finds by its number in full.
        let whole = std::fs::canonicalize(&dir).unwrap();
        Self(PathBuf::from(whole.to_str().unwrap().trim_start_matches(r"\\?\")))
    }

    /// Writes `text` to `path` in it, with the folders above, and gives the whole path.
    pub(crate) fn file(&self, path: &str, text: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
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

/// What Files' `filetags.json` holds with two tags, one color with alpha and one without.
pub(crate) const TAGS: &str = r##"{"FileTagList":[
    {"TagName":"Garden","ColorString":"#FF0072BD","Uid":"11111111-aaaa-4aaa-8aaa-111111111111"},
    {"TagName":"Bills","ColorString":"#D95319","Uid":"22222222-bbbb-4bbb-8bbb-222222222222"}
]}"##;

/// Every command and every key can come along.
const ALL: crate::Takes<'_> = crate::Takes {
    command: &|_| true,
    key: &|_| true,
    first: &|_| Vec::new(),
};
