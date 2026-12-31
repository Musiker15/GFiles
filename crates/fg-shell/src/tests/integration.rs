//! What `--remove-integration` deletes besides File Explorer's entries, whose tests are glint-core's. On keys of the
//! tests' own.

use crate::integration::forget;
use crate::{IDENTIFIER, NAME, on_path};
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
    forget(&run, &senders, Path::new(r"D:\Trial\GFiles.exe"), None).unwrap();
    assert!(registry::get_string(&run, NAME).is_some());
    forget(&run, &senders, Path::new(r"C:\apps\GFiles\GFiles.exe"), None).unwrap();
    assert_eq!(registry::get_string(&run, NAME), None);
    assert!(registry::get_string(&run, "Glint").is_some());
    assert!(!registry::exists(&name));
    assert!(registry::exists(&glints), "Glint keeps the name over its notifications");
    // Nothing left to take out.
    forget(&run, &senders, Path::new(r"C:\Apps\GFiles\GFiles.exe"), None).unwrap();
}

#[test]
fn the_name_over_the_notifications_stays_for_a_copy_that_is_left() {
    let scratch = Scratch::new("senders");
    let (run, senders) = (format!(r"{}\Run", scratch.0), format!(r"{}\Senders", scratch.0));
    let name = format!(r"{senders}\{IDENTIFIER}");
    let this = Path::new(r"D:\Trial\GFiles.exe");
    // Any file that is there stands for the other copy.
    let other = std::env::current_exe().unwrap();
    let is_kept = |in_start_menu: Option<&Path>| {
        registry::set_string(&name, "DisplayName", NAME).unwrap();
        forget(&run, &senders, this, in_start_menu).unwrap();
        registry::exists(&name)
    };
    assert!(is_kept(Some(&other)));
    assert!(
        !is_kept(Some(Path::new(r"d:\trial\gfiles.exe"))),
        "the last copy's own entry"
    );
    assert!(
        !is_kept(Some(Path::new(r"D:\Gone\GFiles.exe"))),
        "an entry for a copy that is gone"
    );
    assert!(!is_kept(None));
}

/// Under Glint's name the taskbar would show the window as a Glint, with its icon, where that is pinned.
#[gpui_kit::test]
fn windows_knows_the_app_by_its_own_name(cx: &mut TestAppContext) {
    cx.update(|cx| crate::introduce(cx));
    let known = cx.app_identity().unwrap();
    assert_eq!((known.0.as_ref(), known.1.as_ref()), ("dev.musiker15.gfiles", "GFiles"));
    assert_ne!(known.0.as_ref(), glint_core::host::IDENTIFIER);
}

/// The `PATH` under `key` as it is stored.
fn stored(key: &str) -> (registry::Value, String) {
    let value = registry::get(key, "Path").expect("a PATH");
    let text = registry::get_string(key, "Path").expect("text");
    (value, text)
}

#[test]
fn the_command_is_put_on_the_path_and_taken_out_again() {
    let key = Scratch::new("path");
    let bin = Path::new(r"C:\Users\Zoë\GFiles\bin");
    assert!(!on_path::has(&key.0, bin));
    // As Windows makes it: with a variable that has to stay one, and entries this has no say in.
    let before = r#"%USERPROFILE%\AppData\Local\Microsoft\WindowsApps;;"C:\a;b";C:\Users\Zoë\GFiles\bin2"#;
    let units = before.encode_utf16().chain([0]).flat_map(u16::to_le_bytes);
    let value = registry::Value {
        kind: registry::REG_EXPAND_SZ,
        data: units.collect(),
    };
    registry::set(&key.0, "Path", &value).expect("written");

    assert!(on_path::keep(&key.0, bin, true).expect("put there"));
    let (now, text) = stored(&key.0);
    assert_eq!(
        (now.kind, text),
        (registry::REG_EXPAND_SZ, format!("{before};{}", bin.display()))
    );
    assert!(on_path::has(&key.0, bin));
    assert!(
        !on_path::keep(&key.0, bin, true).expect("it is there"),
        "once is enough"
    );

    assert!(on_path::keep(&key.0, bin, false).expect("taken out"));
    assert_eq!(stored(&key.0).0, value);
    assert!(!on_path::keep(&key.0, bin, false).expect("it is gone"));
}

#[test]
fn an_entry_is_known_however_it_is_written() {
    let key = Scratch::new("path-written");
    let bin = Path::new(r"C:\GFiles\bin");
    for written in [r"c:\gfiles\BIN\", r#""C:\GFiles\bin""#, r" C:\GFiles\bin "] {
        registry::set_string(&key.0, "Path", &format!(r"C:\a;{written};C:\b;")).expect("written");
        assert!(on_path::has(&key.0, bin), "{written}");
        assert!(on_path::keep(&key.0, bin, false).expect("taken out"));
        let (now, text) = stored(&key.0);
        assert_eq!((now.kind, text.as_str()), (registry::REG_SZ, r"C:\a;C:\b;"));
    }
    // At the end of one that ends with a semicolon.
    assert!(on_path::keep(&key.0, bin, true).expect("put there"));
    assert_eq!(stored(&key.0).1, r"C:\a;C:\b;C:\GFiles\bin");
}

#[test]
fn a_path_that_is_missing_is_made_and_one_that_is_no_text_stays() {
    let key = Scratch::new("path-odd");
    let bin = Path::new(r"C:\GFiles\bin");
    assert!(on_path::keep(&key.0, bin, true).expect("made"));
    assert_eq!(stored(&key.0).1, r"C:\GFiles\bin");
    let odd = registry::Value {
        kind: registry::REG_BINARY,
        data: vec![1, 2, 3],
    };
    registry::set(&key.0, "Path", &odd).expect("written");
    assert!(!on_path::has(&key.0, bin));
    assert!(on_path::keep(&key.0, bin, true).is_err());
    assert_eq!(registry::get(&key.0, "Path"), Some(odd));
}
