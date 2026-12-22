mod archive;
mod follow;
mod found;
mod marks;
mod registry;

use std::path::{Path, PathBuf};

/// A folder of a test's own in `%TEMP%`, gone when it is dropped.
pub(crate) struct Dir(PathBuf);

impl Dir {
    pub(crate) fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("fg-import-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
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
