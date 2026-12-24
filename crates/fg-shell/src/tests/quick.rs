//! The key of quick search, and where it shows what was found.

use super::*;
use crate::quick;
use fg_views::quick_keys::Taken;
use glint_explorer::platform::tray::HotkeyError;
use glint_explorer::state;

type Said = Arc<Mutex<Vec<Option<String>>>>;

/// Follows the key with a Windows that hands over all but "Ctrl+Alt+F".
fn follow(visual: &VisualTestContext, portable: bool) -> Said {
    let said = Said::default();
    let hears = said.clone();
    TestAppContext::update(visual, |cx| {
        quick::follow_key(cx, portable, move |keys| {
            hears.lock().unwrap().push(keys.map(String::from));
            match keys {
                Some("Ctrl+Alt+F") => Err(HotkeyError::Taken {
                    shortcut: "Ctrl+Alt+F".into(),
                    source: None,
                }),
                _ => Ok(()),
            }
        });
    });
    visual.run_until_parked();
    said
}

fn choose(visual: &VisualTestContext, keys: Option<&str>) {
    TestAppContext::update(visual, |cx| {
        state::update(cx, |s| s.quick_shortcut = keys.map(String::from));
    });
    visual.run_until_parked();
}

fn taken(visual: &VisualTestContext) -> Option<String> {
    TestAppContext::update(visual, |cx| cx.global::<Taken>().0.clone())
}

#[gpui_kit::test]
fn the_key_is_asked_for_when_it_changes_and_a_taken_one_is_said(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    choose(&visual, None);
    let said = follow(&visual, false);
    assert!(
        said.lock().unwrap().is_empty(),
        "without a key nothing is asked of Windows"
    );
    choose(&visual, Some("Ctrl+Alt+F"));
    assert_eq!(testing::notices(&mut visual), 1);
    assert_eq!(taken(&visual).as_deref(), Some("Ctrl+Alt+F"));
    // Another setting changes nothing about it.
    TestAppContext::update(&visual, |cx| state::update(cx, |s| s.show_hidden = !s.show_hidden));
    visual.run_until_parked();
    choose(&visual, Some("Ctrl+Alt+Space"));
    assert_eq!(taken(&visual), None);
    choose(&visual, None);
    let words = |keys: &str| Some(keys.to_string());
    assert_eq!(
        *said.lock().unwrap(),
        [words("Ctrl+Alt+F"), words("Ctrl+Alt+Space"), None]
    );
}

#[gpui_kit::test]
fn a_portable_copy_says_nothing_of_a_taken_key_as_it_starts(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    choose(&visual, Some("Ctrl+Alt+F"));
    follow(&visual, true);
    assert_eq!(testing::notices(&mut visual), 0);
    assert_eq!(taken(&visual).as_deref(), Some("Ctrl+Alt+F"), "the settings say so");
    choose(&visual, None);
    choose(&visual, Some("Ctrl+Alt+F"));
    assert_eq!(testing::notices(&mut visual), 1, "now someone chose it");
}

#[test]
fn a_file_is_shown_in_its_folder_and_a_folder_opens() {
    let file = quick::target_of(Path::new("C:\\x\\alpha.txt"), false);
    assert_eq!(file.path.text(), "C:\\x");
    assert_eq!(file.select.as_deref(), Some(Path::new("C:\\x\\alpha.txt")));
    let folder = quick::target_of(Path::new("C:\\x\\docs"), true);
    assert_eq!((folder.path.text().as_ref(), folder.select), ("C:\\x\\docs", None));
}
