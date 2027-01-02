//! Whose a named pipe is that another program serves.

use crate::error::{CallError, Named};
use std::os::windows::io::{AsHandle, AsRawHandle};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Pipes::GetNamedPipeServerProcessId;

/// The number of the process that serves `pipe`, which this process has opened as a client.
///
/// # Errors
///
/// When it isn't an open pipe.
pub fn server_of(pipe: impl AsHandle) -> Result<u32, CallError> {
    let mut process = 0;
    // SAFETY: the pipe is open as long as `pipe`, and `process` is a live local that the call fills in.
    unsafe { GetNamedPipeServerProcessId(HANDLE(pipe.as_handle().as_raw_handle()), &raw mut process) }
        .named("GetNamedPipeServerProcessId")?;
    Ok(process)
}

/// Pipes for the tests, with whatever security they want.
#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use crate::text::wide;
    use glint_num::size_u32;
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows::Win32::Foundation::HLOCAL;
    use windows::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
    use windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
    use windows::Win32::System::Pipes::{CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE};
    use windows::core::{Owned, PCWSTR};

    /// A pipe called `name` with the `security` given, as Windows writes that. It is there until this is dropped.
    ///
    /// # Panics
    ///
    /// When Windows doesn't make it.
    #[must_use]
    pub fn serve(name: &str, security: &str) -> OwnedHandle {
        let (name, security) = (wide(name), wide(security));
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `security` ends in a zero, and `descriptor` is a live local that the call fills in.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(security.as_ptr()),
                SDDL_REVISION_1,
                &raw mut descriptor,
                None,
            )
        }
        .expect("the security is written as Windows writes it");
        // SAFETY: the call allocated the descriptor with `LocalAlloc`, and nothing else frees it.
        let _memory = unsafe { Owned::new(HLOCAL(descriptor.0)) };
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_u32::<SECURITY_ATTRIBUTES>(),
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        // SAFETY: `name` ends in a zero, and it, `attributes` and the descriptor outlive the call.
        let pipe = unsafe {
            CreateNamedPipeW(
                PCWSTR(name.as_ptr()),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                64,
                64,
                0,
                Some(&raw const attributes),
            )
        };
        assert!(!pipe.is_invalid(), "{}", std::io::Error::last_os_error());
        // SAFETY: a handle just made, which nothing else owns or closes.
        unsafe { OwnedHandle::from_raw_handle(pipe.0) }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::serve;
    use super::*;
    use crate::security::{has_medium_integrity, owner_of, user_sid};
    use std::fs::{File, OpenOptions};

    fn open(name: &str) -> File {
        OpenOptions::new().read(true).write(true).open(name).unwrap()
    }

    #[test]
    fn a_pipe_says_who_serves_it_whose_it_is_and_how_far_windows_trusts_it() {
        let user = user_sid().unwrap();
        let cases = [
            ("unlabeled", "", true),
            ("low", "S:(ML;;NW;;;LW)", false),
            ("medium", "S:(ML;;NW;;;ME)", true),
        ];
        for (of, label, is_medium) in cases {
            let name = format!(r"\\.\pipe\glint-win-{of}-{}", std::process::id());
            let _pipe = serve(&name, &format!("O:{user}D:P(A;;FA;;;{user}){label}"));
            let opened = open(&name);
            assert_eq!(server_of(&opened).unwrap(), std::process::id(), "{of}");
            assert_eq!(owner_of(&opened).unwrap(), user, "{of}");
            assert_eq!(has_medium_integrity(&opened).unwrap(), is_medium, "{of}");
        }
    }
}
