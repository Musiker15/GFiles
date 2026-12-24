//! Pictures on the lock screen and as a slideshow behind the windows.

use glint_win::com::Sta;
use std::io;
use std::path::{Path, PathBuf};
use windows::Storage::StorageFile;
use windows::System::UserProfile::LockScreen;
use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    DWPOS_FILL, DesktopWallpaper, IDesktopWallpaper, ILCreateFromPathW, ILFree, SHCreateShellItemArrayFromIDLists,
};
use windows::core::HSTRING;

/// Shows the picture at `path` on the lock screen.
///
/// # Errors
///
/// When Windows can't, or a rule of the PC's owner forbids it.
pub fn lock_screen(path: &Path) -> io::Result<()> {
    let _apartment = Sta::enter().map_err(io::Error::other)?;
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
    LockScreen::SetImageFileAsync(&file)?.join()?;
    Ok(())
}

/// Has the pictures at `paths` take turns behind the windows, each filling the screen.
///
/// # Errors
///
/// When one isn't there, or Windows can't.
pub fn slideshow(paths: &[PathBuf]) -> io::Result<()> {
    /// Each is ours to free, once.
    struct Items(Vec<*const ITEMIDLIST>);
    impl Drop for Items {
        fn drop(&mut self) {
            for item in &self.0 {
                // SAFETY: `ILCreateFromPathW` made it, and it is freed this one time.
                unsafe { ILFree(Some(*item)) };
            }
        }
    }
    let _apartment = Sta::enter().map_err(io::Error::other)?;
    let mut items = Items(Vec::with_capacity(paths.len()));
    for path in paths {
        // SAFETY: the path is a NUL-terminated `HSTRING` that lives until the call returns.
        let item = unsafe { ILCreateFromPathW(&HSTRING::from(path.as_path())) };
        if item.is_null() {
            return Err(io::ErrorKind::NotFound.into());
        }
        items.0.push(item.cast_const());
    }
    // SAFETY: the list and its items live until the call returns, which keeps copies.
    let array = unsafe { SHCreateShellItemArrayFromIDLists(&items.0) }?;
    // SAFETY: a class of Windows' own, and methods of a live object with a live argument.
    unsafe {
        let wallpaper: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_LOCAL_SERVER)?;
        wallpaper.SetSlideshow(&array)?;
        wallpaper.SetPosition(DWPOS_FILL)?;
    }
    Ok(())
}
