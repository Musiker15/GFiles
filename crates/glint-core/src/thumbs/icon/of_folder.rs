//! The icon that one folder was given: what its `desktop.ini` says of it, and how it gets another one.

mod drawn;
pub mod giving;

use super::{icon_in_settings as icon_in, of_the_look};

/// Whether a `desktop.ini` with this `text` has its folder's name from Windows, in the person's language: `@`, a library and
/// where it is there. Windows' own folders do.
fn is_named_by_windows(text: &str) -> bool {
    of_the_look(text).any(|(key, name)| key.eq_ignore_ascii_case("LocalizedResourceName") && name.starts_with('@'))
}

/// Folders with a `desktop.ini`, for the tests.
#[cfg(test)]
mod testing {
    use glint_model::entries::attr::{DIRECTORY, READONLY};
    use glint_win::files::set_attributes;
    use std::path::Path;

    /// Makes the folder at `path`, with a `desktop.ini` that says `lines` of it, if any, and marks it as Windows does.
    pub(super) fn folder(path: &Path, lines: Option<&str>) {
        std::fs::create_dir_all(path).expect("it is made");
        if let Some(lines) = lines {
            write(path, format!("[.ShellClassInfo]\r\n{lines}\r\n").as_bytes());
        }
        mark(path, READONLY);
    }

    /// Writes the `desktop.ini` of the folder at `path`.
    pub(super) fn write(path: &Path, ini: &[u8]) {
        std::fs::write(path.join("desktop.ini"), ini).expect("it is written");
    }

    /// Gives the folder at `path` the `marks` among its attributes.
    pub(super) fn mark(path: &Path, marks: u32) {
        set_attributes(path, DIRECTORY | marks).expect("it is marked");
    }
}
