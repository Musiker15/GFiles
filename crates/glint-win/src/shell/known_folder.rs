//! Known folders: the folders Windows keeps by id, such as an account's Documents or Templates, wherever they are.

use crate::com::CoTaskString;
use crate::error::{CallError, Named};
use crate::text::wide;
use std::path::{Path, PathBuf};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::{
    FFFP_EXACTMATCH, FOLDERID_CommonTemplates, FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads,
    FOLDERID_LocalAppData, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Profile, FOLDERID_ProgramFiles,
    FOLDERID_Programs, FOLDERID_Recent, FOLDERID_RoamingAppData, FOLDERID_Startup, FOLDERID_Templates, FOLDERID_Videos,
    FOLDERID_Windows, IKnownFolderManager, KF_FLAG_DEFAULT, KnownFolderManager, SHGetKnownFolderPath,
};
use windows::core::{GUID, PCWSTR};

/// A folder Windows knows by an id rather than by its path. File Explorer's `shell:` names, such as `shell:Downloads`,
/// stand for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KnownFolder {
    /// The user's profile folder, such as `C:\Users\Name`.
    Profile,
    /// The user's desktop.
    Desktop,
    /// The user's documents.
    Documents,
    /// The user's downloads.
    Downloads,
    /// The user's pictures.
    Pictures,
    /// The user's music.
    Music,
    /// The user's videos.
    Videos,
    /// Shortcuts to the items the user opened lately.
    Recent,
    /// The data of apps that roams with the user (`%APPDATA%`).
    RoamingAppData,
    /// The data of apps that stays on this PC (`%LOCALAPPDATA%`).
    LocalAppData,
    /// The programs in the user's own Start menu.
    Programs,
    /// The programs that start when the user signs in.
    Startup,
    /// Where programs are installed (`Program Files`).
    ProgramFiles,
    /// The Windows folder.
    Windows,
    /// The templates the user's New menu makes files from.
    Templates,
    /// The templates every user's New menu makes files from.
    CommonTemplates,
}

impl KnownFolder {
    /// The id Windows knows the folder by.
    fn id(self) -> GUID {
        match self {
            Self::Profile => FOLDERID_Profile,
            Self::Desktop => FOLDERID_Desktop,
            Self::Documents => FOLDERID_Documents,
            Self::Downloads => FOLDERID_Downloads,
            Self::Pictures => FOLDERID_Pictures,
            Self::Music => FOLDERID_Music,
            Self::Videos => FOLDERID_Videos,
            Self::Recent => FOLDERID_Recent,
            Self::RoamingAppData => FOLDERID_RoamingAppData,
            Self::LocalAppData => FOLDERID_LocalAppData,
            Self::Programs => FOLDERID_Programs,
            Self::Startup => FOLDERID_Startup,
            Self::ProgramFiles => FOLDERID_ProgramFiles,
            Self::Windows => FOLDERID_Windows,
            Self::Templates => FOLDERID_Templates,
            Self::CommonTemplates => FOLDERID_CommonTemplates,
        }
    }

    /// Where the folder is, for the user this process runs as.
    ///
    /// # Errors
    ///
    /// When Windows can't say, as for a folder that was never made.
    pub fn path(self) -> Result<PathBuf, CallError> {
        known_folder(&self.id())
    }
}

/// Where the known folder `id`, such as `FOLDERID_Templates`, is for this account.
///
/// # Errors
///
/// When `id` names no known folder, or one with no path, such as This PC.
pub fn known_folder(id: &GUID) -> Result<PathBuf, CallError> {
    // SAFETY: `id` outlives the call, and without a token the call reads this account's folders.
    let path = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }.named("SHGetKnownFolderPath")?;
    // SAFETY: the call allocated the path with `CoTaskMemAlloc` for the caller to free, and nothing else frees it.
    let path = unsafe { CoTaskString::new(path) };
    Ok(PathBuf::from(path.to_os_string()))
}

/// Whether the folder at `path` is one that Windows knows by an id, whichever that is. One that is only called the same
/// isn't. COM should be initialized on the calling thread.
#[must_use]
pub fn is_known_folder(path: &Path) -> bool {
    let path = wide(path);
    // SAFETY: the manager is made in this process by its own id and called once with a text that ends in a zero and
    // outlives the call. What it gives is let go here.
    unsafe {
        CoCreateInstance::<_, IKnownFolderManager>(&KnownFolderManager, None, CLSCTX_INPROC_SERVER)
            .and_then(|folders| folders.FindFolderFromPath(PCWSTR(path.as_ptr()), FFFP_EXACTMATCH))
            .is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Shell::FOLDERID_ComputerFolder;

    #[test]
    fn a_known_folder_is_found_by_its_id_and_one_with_no_path_is_an_error() {
        let windows = std::env::var_os("SystemRoot").expect("SystemRoot is set");
        let found = known_folder(&FOLDERID_Windows).expect("the Windows folder");
        assert!(
            found.as_os_str().eq_ignore_ascii_case(&windows),
            "{found:?} isn't {windows:?}"
        );
        let virtual_folder = known_folder(&FOLDERID_ComputerFolder).expect_err("This PC has no path");
        assert_eq!(virtual_folder.call(), "SHGetKnownFolderPath");
        assert!(
            known_folder(&GUID::zeroed()).is_err(),
            "no known folder has the zero id"
        );
    }

    #[test]
    fn a_folder_that_is_only_called_like_a_known_one_is_none() {
        crate::com::mta();
        let windows = KnownFolder::Windows.path().expect("the Windows folder");
        assert!(is_known_folder(&windows));
        // Nor is a folder in one, though it has the name of one.
        assert!(!is_known_folder(&windows.join("System32").join("drivers")));
        let namesake = std::env::temp_dir()
            .join(format!("glint-known-{}", std::process::id()))
            .join("Windows");
        std::fs::create_dir_all(&namesake).expect("a folder of the test's");
        assert!(!is_known_folder(&namesake));
        std::fs::remove_dir_all(namesake.parent().expect("the folder it is in")).expect("the test's folder goes");
    }

    #[test]
    fn known_folders_are_folders_on_this_pc() {
        let windows = KnownFolder::Windows.path().expect("the Windows folder");
        assert!(windows.join("System32").is_dir());
        let profile = KnownFolder::Profile.path().expect("the profile folder");
        assert!(profile.is_absolute() && profile.is_dir());
    }
}
