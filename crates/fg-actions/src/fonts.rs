//! Installing fonts for the person who is signed in, which needs no administrator. Windows' own entry for it is in the
//! menu of a font without a name to call it by.

use crate::Failure;
use glint_win::registry;
use std::io;
use std::os::windows::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::AddFontResourceW;
use windows::Win32::System::Registry::REG_SZ;
use windows::Win32::UI::Shell::FOLDERID_LocalAppData;
use windows::Win32::UI::WindowsAndMessaging::{HWND_BROADCAST, PostMessageW, WM_FONTCHANGE};
use windows::core::HSTRING;

/// Where Windows lists the fonts of one person, under `HKEY_CURRENT_USER`.
const LISTED: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Fonts";

/// Installs `fonts` for the person who is signed in, and tells the programs that run.
///
/// # Errors
///
/// When one is no font, or can't be copied or listed. Those before it stay installed.
pub fn install_fonts(fonts: &[PathBuf]) -> Result<(), Failure> {
    let folder = glint_win::shell::known_folder(&FOLDERID_LocalAppData)
        .map_err(io::Error::other)?
        .join(r"Microsoft\Windows\Fonts");
    let done = fonts.iter().try_for_each(|font| install(font, &folder, LISTED, &load));
    // SAFETY: a message without pointers, which is posted and not waited for.
    let _ = unsafe { PostMessageW(Some(HWND_BROADCAST), WM_FONTCHANGE, WPARAM(0), LPARAM(0)) };
    Ok(done?)
}

/// Has Windows use the font at `path` until the next restart, when it goes by its list. `false` when it is no font.
fn load(path: &Path) -> bool {
    // SAFETY: a NUL-terminated `HSTRING` that outlives the call.
    unsafe { AddFontResourceW(&HSTRING::from(path)) != 0 }
}

/// Copies `font` into `folder` and lists it in the key `listed`, once `load` takes it.
///
/// # Errors
///
/// When it doesn't, or `font` can't be copied or listed.
fn install(font: &Path, folder: &Path, listed: &str, load: &dyn Fn(&Path) -> bool) -> io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let (copy, new) = place(font, folder)?;
    let taken_back = |error| {
        if new {
            // What stays behind would only be a file nobody uses.
            let _ = std::fs::remove_file(&copy);
        }
        Err(error)
    };
    if !load(&copy) {
        return taken_back(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{}: not a font Windows can use", font.display()),
        ));
    }
    let name = copy.file_name().unwrap_or_default().display().to_string();
    let mut data: Vec<u8> = copy.as_os_str().encode_wide().flat_map(u16::to_le_bytes).collect();
    data.extend([0, 0]);
    if is_listed(listed, &data) {
        return Ok(());
    }
    let value = registry::Value { kind: REG_SZ, data };
    registry::set(listed, &name, &value).or_else(taken_back)
}

/// Where `font` is in `folder`, copied there unless the same file is there already, and whether it was.
///
/// # Errors
///
/// When it can't be copied.
fn place(font: &Path, folder: &Path) -> io::Result<(PathBuf, bool)> {
    let name = font.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let there = folder.join(name);
    if same_content(font, &there) {
        return Ok((there, false));
    }
    // Another font of that name stays: Windows holds it open while programs use it.
    let mut extension = std::ffi::OsString::from(".");
    extension.push(font.extension().unwrap_or_default());
    let copy = crate::free_name(folder, font.file_stem().unwrap_or(name), extension);
    std::fs::copy(font, &copy)?;
    Ok((copy, true))
}

fn same_content(one: &Path, other: &Path) -> bool {
    let size = |path: &Path| std::fs::metadata(path).map(|data| data.len()).ok();
    size(one).is_some_and(|len| size(other) == Some(len))
        && matches!((std::fs::read(one), std::fs::read(other)), (Ok(one), Ok(other)) if one == other)
}

/// Whether the key `listed` has the font at `path` under some name. Windows itself goes by the font's own.
fn is_listed(listed: &str, value: &[u8]) -> bool {
    let Ok(key) = windows_registry::CURRENT_USER.open(listed) else {
        return false;
    };
    key.values()
        .is_ok_and(|mut values| values.any(|(name, _)| registry::get(listed, &name).is_some_and(|it| it.data == value)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcut::tests::Dir;

    /// A key of the test's own, gone when it ends. It is in no other key: one that several tests made theirs in went away
    /// with the first that ended.
    struct Key(String);

    impl Key {
        fn new(name: &str) -> Self {
            Self(format!(r"Software\GFiles tests fonts-{name}-{}", std::process::id()))
        }

        fn names(&self) -> Vec<String> {
            let key = windows_registry::CURRENT_USER.open(&self.0);
            let mut names: Vec<String> = key.map_or_else(
                |_| Vec::new(),
                |key| key.values().unwrap().map(|(name, _)| name).collect(),
            );
            names.sort();
            names
        }
    }

    impl Drop for Key {
        fn drop(&mut self) {
            registry::delete_tree(&self.0).unwrap();
        }
    }

    #[test]
    fn a_font_is_copied_and_listed_with_its_whole_path() {
        let (dir, key) = (Dir::new("font"), Key::new("listed"));
        let (font, folder) = (dir.file("Größe.ttf"), dir.join("fonts"));
        install(&font, &folder, &key.0, &|path| path.exists()).unwrap();
        let copy = folder.join("Größe.ttf");
        assert_eq!(std::fs::read(&copy).unwrap(), std::fs::read(&font).unwrap());
        assert_eq!(
            registry::get_string(&key.0, "Größe.ttf").as_deref(),
            Some(copy.display().to_string().as_str())
        );
        assert!(font.exists());
    }

    #[test]
    fn the_same_font_again_adds_nothing_even_when_windows_named_it() {
        let (dir, key) = (Dir::new("font"), Key::new("again"));
        let (font, folder) = (dir.file("a.ttf"), dir.join("fonts"));
        install(&font, &folder, &key.0, &|_| true).unwrap();
        let value = registry::get(&key.0, "a.ttf").unwrap();
        registry::delete_value(&key.0, "a.ttf").unwrap();
        registry::set(&key.0, "A Regular (TrueType)", &value).unwrap();
        install(&font, &folder, &key.0, &|_| true).unwrap();
        assert_eq!(key.names(), ["A Regular (TrueType)"]);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
    }

    #[test]
    fn another_font_of_the_same_name_stays_as_it_is() {
        let (dir, key) = (Dir::new("font"), Key::new("other"));
        let folder = dir.folder("fonts");
        std::fs::write(folder.join("a.ttf"), "another").unwrap();
        install(&dir.file("a.ttf"), &folder, &key.0, &|_| true).unwrap();
        assert_eq!(std::fs::read(folder.join("a.ttf")).unwrap(), b"another");
        assert_eq!(key.names(), ["a (2).ttf"]);
    }

    #[test]
    fn what_is_no_font_leaves_nothing_behind() {
        let (dir, key) = (Dir::new("font"), Key::new("none"));
        let (font, folder) = (dir.file("a.ttf"), dir.folder("fonts"));
        assert!(!load(&font));
        assert!(install(&font, &folder, &key.0, &load).is_err());
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
        assert_eq!(key.names(), [""; 0]);
        // One that was there before isn't ours to remove.
        std::fs::copy(&font, folder.join("a.ttf")).unwrap();
        assert!(install(&font, &folder, &key.0, &load).is_err());
        assert!(folder.join("a.ttf").exists());
    }
}
