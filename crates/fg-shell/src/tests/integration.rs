//! What `--remove-integration` deletes besides File Explorer's entries, whose tests are glint-core's. On keys of the
//! tests' own.

use crate::integration::forget;
use crate::{IDENTIFIER, NAME};
use glint_win::registry;
use gpui_kit::TestAppContext;
use std::path::Path;

/// A key under Software\GlintTests, removed afterwards.
struct Scratch(String);

impl Scratch {
    fn new(test: &str) -> Self {
        Self(format!(r"Software\GlintTests\{}-fg-{test}", std::process::id()))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = registry::delete_tree(&self.0);
    }
}

#[test]
fn it_stops_starting_with_windows() {
    let scratch = Scratch::new("run");
    let (run, senders) = (format!(r"{}\Run", scratch.0), format!(r"{}\Senders", scratch.0));
    let name = format!(r"{senders}\{IDENTIFIER}");
    let glints = format!(r"{senders}\{}", glint_core::host::IDENTIFIER);
    registry::set_string(&run, NAME, r#""C:\Apps\GFiles\GFiles.exe" --tray"#).unwrap();
    registry::set_string(&run, "Glint", r#""C:\Apps\Glint\Glint.exe" --tray"#).unwrap();
    registry::set_string(&name, "DisplayName", NAME).unwrap();
    registry::set_string(&glints, "DisplayName", "Glint").unwrap();
    // Another copy than the one that starts.
    forget(&run, &senders, Path::new(r"D:\Trial\GFiles.exe")).unwrap();
    assert!(registry::get_string(&run, NAME).is_some());
    forget(&run, &senders, Path::new(r"C:\apps\GFiles\GFiles.exe")).unwrap();
    assert_eq!(registry::get_string(&run, NAME), None);
    assert!(registry::get_string(&run, "Glint").is_some());
    assert!(!registry::exists(&name));
    assert!(registry::exists(&glints), "Glint keeps the name over its notifications");
    // Nothing left to take out.
    forget(&run, &senders, Path::new(r"C:\Apps\GFiles\GFiles.exe")).unwrap();
}

/// Under Glint's name the taskbar would show the window as a Glint, with its icon, where that is pinned.
#[gpui_kit::test]
fn windows_knows_the_app_by_its_own_name(cx: &mut TestAppContext) {
    cx.update(|cx| crate::introduce(cx));
    let known = cx.app_identity().unwrap();
    assert_eq!((known.0.as_ref(), known.1.as_ref()), ("dev.musiker15.gfiles", "GFiles"));
    assert_ne!(known.0.as_ref(), glint_core::host::IDENTIFIER);
}
