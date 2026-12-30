//! Having File Explorer start a program, as if someone had pressed it on the desktop.

use crate::com::Sta;
use crate::error::{CallError, Named};
use crate::window::allow_to_front;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt as _;
use std::path::Path;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, IDispatch, IServiceProvider};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{
    CSIDL_DESKTOP, IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellWindows, SID_STopLevelBrowser,
    SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellWindows,
};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, SHOW_WINDOW_CMD, SW_SHOWNORMAL};
use windows::core::{BSTR, Interface as _};

/// Has File Explorer, which runs the desktop, start `program` with the command line `given`. It runs as a program that was
/// started there: with the rights of the person who is signed in, though this process may be an administrator's, and
/// outside of this app's package, if it has one.
///
/// # Errors
///
/// When no File Explorer runs the desktop, or it doesn't take it. Whether the program starts isn't said.
pub fn start_by_explorer(program: &Path, given: &OsStr) -> Result<(), CallError> {
    // It isn't started by the app in front, and would come up behind it. Whichever process this names, it is over with
    // the next press of a key.
    allow_to_front(ASFW_ANY);
    start(program, given, SW_SHOWNORMAL)
}

/// See [`start_by_explorer`]; its first window is shown as `shown` says.
///
/// # Errors
///
/// See there.
fn start(program: &Path, given: &OsStr, shown: SHOW_WINDOW_CMD) -> Result<(), CallError> {
    let text = |text: &OsStr| BSTR::from_wide(&text.encode_wide().collect::<Vec<u16>>());
    // Left once everything COM made here is released.
    Sta::run(|| {
        let (desktop, nothing) = (VARIANT::from(CSIDL_DESKTOP.cast_signed()), VARIANT::default());
        let mut window = 0;
        // SAFETY: the class id lives until the call returns, and this thread is in an apartment. The variants and the local
        // for the window's handle outlive the call they go to.
        let found: IDispatch = unsafe {
            let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).named("CoCreateInstance")?;
            windows
                .FindWindowSW(
                    &raw const desktop,
                    &raw const nothing,
                    SWC_DESKTOP,
                    &raw mut window,
                    SWFO_NEEDDISPATCH,
                )
                .named("IShellWindows::FindWindowSW")?
        };
        let provider: IServiceProvider = found.cast().named("IServiceProvider")?;
        // SAFETY: methods of live interfaces, each giving another, which is released when it is dropped.
        let shell: IShellDispatch2 = unsafe {
            let browser: IShellBrowser = provider
                .QueryService(&SID_STopLevelBrowser)
                .named("IServiceProvider::QueryService")?;
            let view = browser
                .QueryActiveShellView()
                .named("IShellBrowser::QueryActiveShellView")?;
            let folder: IShellFolderViewDual = view
                .GetItemObject::<IDispatch>(SVGIO_BACKGROUND)
                .and_then(|folder| folder.cast())
                .named("IShellView::GetItemObject")?;
            folder
                .Application()
                .and_then(|shell| shell.cast())
                .named("IShellFolderViewDual::Application")?
        };
        // SAFETY: the texts and the variants outlive the call.
        unsafe {
            shell.ShellExecute(
                &text(program.as_os_str()),
                &VARIANT::from(text(given)),
                &VARIANT::default(),
                &VARIANT::default(),
                &VARIANT::from(shown.0),
            )
        }
        .named("IShellDispatch2::ShellExecute")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

    #[test]
    fn explorer_starts_a_program_with_its_command_line() {
        let folder = std::env::temp_dir().join(format!("glint-win by explorer {}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a test folder");
        let made = folder.join("made by it");
        let windows = std::env::var_os("SystemRoot").expect("Windows' folder");
        let mut given = std::ffi::OsString::from("/d /c mkdir \"");
        given.push(&made);
        given.push("\"");
        let program = Path::new(&windows).join(r"System32\cmd.exe");
        match start(&program, &given, SW_HIDE) {
            Ok(()) => {
                let since = Instant::now();
                while !made.exists() && since.elapsed() < Duration::from_secs(20) {
                    std::thread::sleep(Duration::from_millis(20));
                }
                assert!(made.is_dir(), "the program ran");
            }
            // As where a service runs the tests.
            Err(error) => eprintln!("no File Explorer has the desktop here: {error}"),
        }
        let _ = std::fs::remove_dir_all(&folder);
    }
}
