//! Cloud files: their placeholders (OneDrive's, Dropbox's) and the placeholders' states, and the folders cloud
//! providers register as sync roots. Windows 10 1709 brought the two placeholder functions, so they are looked up when
//! first needed rather than linked.

use crate::error::{CallError, Named};
use crate::text::wide;
use glint_num::size_u32;
use std::marker::PhantomData;
use std::path::Path;
use std::sync::LazyLock;
use windows::Win32::Storage::CloudFilters::{
    CF_PROVIDER_STATUS_DISCONNECTED, CF_PROVIDER_STATUS_TERMINATED, CF_SYNC_ROOT_INFO_PROVIDER,
    CF_SYNC_ROOT_PROVIDER_INFO, CfGetSyncRootInfoByPath, CfUnregisterSyncRoot,
};
use windows::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{PCWSTR, s, w};

/// `RtlSetThreadPlaceholderCompatibilityMode` and `CfGetPlaceholderStateFromAttributeTag`.
struct Functions {
    set_mode: unsafe extern "system" fn(i8) -> i8,
    state: unsafe extern "system" fn(u32, u32) -> u32,
}

type Found = unsafe extern "system" fn() -> isize;

/// The functions, looked up once for the process: the DLLs that hold them stay loaded for its life.
static FUNCTIONS: LazyLock<Option<Functions>> = LazyLock::new(|| {
    // SAFETY: the two functions are looked up by their documented names in system DLLs that stay loaded for the life
    // of the process, and each is cast to its documented signature:
    // `CHAR RtlSetThreadPlaceholderCompatibilityMode(CHAR)` and
    // `CF_PLACEHOLDER_STATE CfGetPlaceholderStateFromAttributeTag(DWORD, DWORD)`.
    unsafe {
        let set_mode = GetProcAddress(
            GetModuleHandleW(w!("ntdll.dll")).ok()?,
            s!("RtlSetThreadPlaceholderCompatibilityMode"),
        )?;
        let state = GetProcAddress(
            LoadLibraryExW(w!("cldapi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?,
            s!("CfGetPlaceholderStateFromAttributeTag"),
        )?;
        Some(Functions {
            set_mode: std::mem::transmute::<Found, unsafe extern "system" fn(i8) -> i8>(set_mode),
            state: std::mem::transmute::<Found, unsafe extern "system" fn(u32, u32) -> u32>(state),
        })
    }
});

/// Placeholders shown as they are to the calling thread until this is dropped. Windows hides them from a program's
/// thread unless it asks, so that they look like plain files.
#[derive(Debug)]
pub struct ExposedPlaceholders {
    /// The thread's mode before, to put back. `None` when it wasn't changed.
    before: Option<i8>,
    /// The mode is the calling thread's, so this stays on it.
    thread: PhantomData<*const ()>,
}

impl ExposedPlaceholders {
    /// Shows placeholders to the calling thread, where Windows can.
    #[must_use]
    pub fn on_this_thread() -> Self {
        const PHCM_EXPOSE_PLACEHOLDERS: i8 = 2;
        let before = FUNCTIONS
            .as_ref()
            // SAFETY: the pointer is `RtlSetThreadPlaceholderCompatibilityMode`, found and typed in `FUNCTIONS`; it
            // takes the mode by value.
            .map(|functions| unsafe { (functions.set_mode)(PHCM_EXPOSE_PLACEHOLDERS) })
            .filter(|&before| before >= 0);
        Self {
            before,
            thread: PhantomData,
        }
    }
}

impl Drop for ExposedPlaceholders {
    fn drop(&mut self) {
        if let (Some(functions), Some(before)) = (FUNCTIONS.as_ref(), self.before) {
            // SAFETY: the pointer is `RtlSetThreadPlaceholderCompatibilityMode`, found and typed in `FUNCTIONS`; it
            // takes the mode by value.
            unsafe { (functions.set_mode)(before) };
        }
    }
}

/// A placeholder's state (`CF_PLACEHOLDER_STATE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaceholderState(u32);

impl PlaceholderState {
    /// Whether the file is in sync with its copy in the cloud.
    #[must_use]
    pub fn in_sync(self) -> bool {
        const CF_PLACEHOLDER_STATE_IN_SYNC: u32 = 0x8;
        self.0 & CF_PLACEHOLDER_STATE_IN_SYNC != 0
    }
}

/// The state of a listed item from its attributes and reparse tag. `None` when it isn't a cloud file's placeholder, or
/// this Windows can't tell.
#[must_use]
pub fn placeholder_state(attributes: u32, reparse_tag: u32) -> Option<PlaceholderState> {
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    // IO_REPARSE_TAG_CLOUD, and _1 to _F in its 0xF000 bits.
    const CLOUD_TAG: u32 = 0x9000_001A;
    if attributes & FILE_ATTRIBUTE_REPARSE_POINT == 0 || reparse_tag & 0xFFFF_0FFF != CLOUD_TAG {
        return None;
    }
    let functions = FUNCTIONS.as_ref()?;
    // SAFETY: the pointer is `CfGetPlaceholderStateFromAttributeTag`, found and typed in `FUNCTIONS`; it takes two
    // numbers and reads no memory of ours.
    Some(PlaceholderState(unsafe { (functions.state)(attributes, reparse_tag) }))
}

/// Whether the provider of the cloud folder at `path`, such as `OneDrive`, is connected to it: its program runs and takes
/// care of the folder. `None` for a folder that no provider registered. It has to be that folder itself: of one inside it
/// Windows says something else once the provider has gone.
///
/// It may wait for the disk.
#[must_use]
pub fn provider_is_connected(path: &Path) -> Option<bool> {
    let path = wide(path);
    let mut info = CF_SYNC_ROOT_PROVIDER_INFO::default();
    let room = size_u32::<CF_SYNC_ROOT_PROVIDER_INFO>();
    // SAFETY: `path` ends in a zero and outlives the call, which writes at most `room` bytes into `info`, a plain structure
    // of that size made for this class of information.
    unsafe {
        CfGetSyncRootInfoByPath(
            PCWSTR(path.as_ptr()),
            CF_SYNC_ROOT_INFO_PROVIDER,
            (&raw mut info).cast(),
            room,
            None,
        )
    }
    .ok()?;
    Some(![CF_PROVIDER_STATUS_DISCONNECTED, CF_PROVIDER_STATUS_TERMINATED].contains(&info.ProviderStatus))
}

/// Unregisters the folder at `path` as a cloud provider's sync root. The path goes as it is, without the `\\?\` prefix.
///
/// # Errors
///
/// When Windows won't unregister it, as when no provider registered that folder.
pub fn unregister_sync_root(path: &Path) -> Result<(), CallError> {
    let path = wide(path);
    // SAFETY: `path` ends in a zero and outlives the call.
    unsafe { CfUnregisterSyncRoot(PCWSTR(path.as_ptr())) }.named("CfUnregisterSyncRoot")
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Storage::CloudFilters::{
        CF_CALLBACK_REGISTRATION, CF_CALLBACK_TYPE_NONE, CF_CONNECT_FLAG_NONE, CF_REGISTER_FLAG_NONE, CF_SYNC_POLICIES,
        CF_SYNC_REGISTRATION, CfConnectSyncRoot, CfDisconnectSyncRoot, CfRegisterSyncRoot,
    };

    #[test]
    fn a_folder_no_provider_registered_isnt_unregistered() {
        let folder = std::env::temp_dir().join(format!("glint-win-not-a-sync-root-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a test folder");
        assert!(unregister_sync_root(&folder).is_err());
        let _ = std::fs::remove_dir(&folder);
    }

    /// A folder of the test's that is a sync root until it is dropped, or `None` where this account may not register one.
    struct Root(std::path::PathBuf);

    impl Root {
        fn new() -> Option<Self> {
            let folder = std::env::temp_dir().join(format!("glint-win-sync-root-{}", std::process::id()));
            std::fs::create_dir_all(&folder).expect("a test folder");
            let root = Self(folder);
            let registration = CF_SYNC_REGISTRATION {
                StructSize: size_u32::<CF_SYNC_REGISTRATION>(),
                ProviderName: w!("Glint test"),
                ProviderVersion: w!("1"),
                ..Default::default()
            };
            let policies = CF_SYNC_POLICIES {
                StructSize: size_u32::<CF_SYNC_POLICIES>(),
                ..Default::default()
            };
            let path = wide(&root.0);
            // SAFETY: the path ends in a zero, and it and both structures, whose sizes are set, outlive the call.
            let registered = unsafe {
                CfRegisterSyncRoot(
                    PCWSTR(path.as_ptr()),
                    &raw const registration,
                    &raw const policies,
                    CF_REGISTER_FLAG_NONE,
                )
            };
            match registered {
                Ok(()) => Some(root),
                Err(error) => {
                    eprintln!("this account can't register a cloud folder here: {error}");
                    None
                }
            }
        }
    }

    impl Drop for Root {
        fn drop(&mut self) {
            let _ = unregister_sync_root(&self.0);
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_provider_is_connected_as_long_as_it_takes_care_of_its_folder() {
        assert_eq!(provider_is_connected(&std::env::temp_dir()), None);
        let Some(root) = Root::new() else { return };
        assert_eq!(provider_is_connected(&root.0), Some(false));
        let path = wide(&root.0);
        let none = [CF_CALLBACK_REGISTRATION {
            Type: CF_CALLBACK_TYPE_NONE,
            Callback: None,
        }];
        // SAFETY: the path ends in a zero, and the list of callbacks ends in the entry that says so. Both outlive the call,
        // and nothing is called back.
        let key = unsafe { CfConnectSyncRoot(PCWSTR(path.as_ptr()), none.as_ptr(), None, CF_CONNECT_FLAG_NONE) }
            .expect("the provider connects");
        assert_eq!(provider_is_connected(&root.0), Some(true));
        // SAFETY: a key that the call above gave, used once more.
        unsafe { CfDisconnectSyncRoot(key) }.expect("it disconnects");
        assert_eq!(provider_is_connected(&root.0), Some(false));
    }

    #[test]
    fn this_windows_has_the_placeholder_functions() {
        // Every Windows this is built and tested on is 10 1709 or later.
        assert!(FUNCTIONS.is_some());
        drop(ExposedPlaceholders::on_this_thread());
    }

    #[test]
    fn only_a_cloud_reparse_point_is_a_placeholder() {
        const REPARSE_POINT: u32 = 0x400;
        assert_eq!(placeholder_state(0x20, 0x9000_001A), None, "no reparse point");
        assert_eq!(placeholder_state(REPARSE_POINT, 0xA000_000C), None, "a symbolic link");
        assert!(placeholder_state(REPARSE_POINT, 0x9000_001A).is_some());
        assert!(
            placeholder_state(REPARSE_POINT, 0x9000_F01A).is_some(),
            "IO_REPARSE_TAG_CLOUD_F"
        );
    }
}
