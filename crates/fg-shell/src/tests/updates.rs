//! Updates: whose they are, what the window says of one, and what is asked before one ends the app.

use super::*;
use crate::updates;
use fg_views::closing;
use glint_explorer::state;
use glint_updater::tests::{Rig, SIG_GOOD, build_rig};
use glint_updater::{GLINT, Policy};
use glint_views::components::settings::{ABOUT, open_at};
use std::cell::Cell;
use std::time::Duration;

/// The window with an updater of the fakes', as a start gives it one.
fn with_updater(cx: &mut TestAppContext, policy: Policy) -> (VisualTestContext, Rig) {
    let mut visual = open(cx, &disk(), "C:\\x");
    let rig = visual.update(|_, cx| {
        let rig = build_rig(cx, policy, "0.9.5", false);
        glint_updater::set_shared(cx, rig.updater.clone());
        updates::follow(&rig.updater, cx);
        rig
    });
    (visual, rig)
}

/// Waits until the updater found something.
fn found(visual: &mut VisualTestContext, rig: &Rig) {
    visual.update(|_, cx| rig.updater.update(cx, |updater, cx| updater.check(false, cx)));
    for _ in 0..400 {
        visual.run_until_parked();
        if visual.update(|_, cx| rig.updater.read(cx).available().is_some()) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("nothing was found");
}

#[test]
fn updates_are_our_own() {
    let ours = updates::GFILES;
    for address in [ours.manifest, ours.latest_release, ours.releases] {
        assert!(address.contains("/Musiker15/GFiles/"), "{address}");
    }
    assert!(ours.releases.starts_with(crate::REPOSITORY));
    assert!(!ours.public_key.is_empty(), "without a key nothing is looked for");
    assert_ne!(ours.public_key, GLINT.public_key);
    assert_ne!(ours.scoop, GLINT.scoop);
    assert_eq!(ours.version, env!("CARGO_PKG_VERSION"));
}

#[test]
fn only_a_copy_with_the_uninstaller_updates_itself() {
    let folder = std::env::temp_dir().join(format!("gfiles-updates-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let exe = folder.join("GFiles.exe");
    // What scripts/install.ps1 leaves.
    std::fs::write(folder.join(crate::INSTALL_MARK), "{}").unwrap();
    assert!(!updates::has_uninstaller(&exe));
    std::fs::write(folder.join("uninstall.exe"), "MZ").unwrap();
    assert!(updates::has_uninstaller(&exe));
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_window_of_another_process_is_known_while_it_runs() {
    // Ids are multiples of four, so this is nobody's.
    let process = u32::MAX - std::process::id();
    assert!(!updates::has_window(process));
    let open = updates::window_name(process);
    assert!((updates::GFILES.is_window)(process));
    assert!(!(updates::GFILES.in_background)(process));
    drop(open);
    assert!(!updates::has_window(process));
}

#[gpui_kit::test]
fn an_app_that_starts_again_leaves_the_update_for_later(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    assert!(visual.update(|_, cx| updates::may_install_on_quit(cx)));
    visual.update(|window, cx| crate::again::end_and(|| Err(std::io::ErrorKind::NotFound.into()), window, cx));
    assert!(visual.update(|_, cx| updates::may_install_on_quit(cx)), "it goes on");
    visual.update(|window, cx| crate::again::end_and(|| Ok(()), window, cx));
    assert!(!visual.update(|_, cx| updates::may_install_on_quit(cx)));
}

#[gpui_kit::test]
fn a_newer_version_is_said_in_the_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.executor().allow_parking();
    let (mut visual, rig) = with_updater(cx, Policy::SelfUpdating);
    rig.fake.serve("0.99.0", SIG_GOOD);
    found(&mut visual, &rig);
    frame(&mut visual);
    assert!(testing::has_id(&mut visual, "update-found-install"));
    // It goes by itself.
    for _ in 0..24 {
        visual.executor().advance_clock(Duration::from_millis(500));
        visual.run_until_parked();
    }
    frame(&mut visual);
    assert!(!testing::has_id(&mut visual, "update-found-install"));
}

#[gpui_kit::test]
fn the_info_page_has_the_updates_and_their_switch(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.executor().allow_parking();
    let (mut visual, rig) = with_updater(cx, Policy::SelfUpdating);
    visual.update(|window, cx| {
        open_at(window, cx, Some(ABOUT));
    });
    frame(&mut visual);
    assert!(testing::has_id(&mut visual, "settings-button-about-update"));
    let auto = |visual: &mut VisualTestContext| visual.update(|_, cx| rig.updater.read(cx).is_auto());
    for on in [true, false] {
        visual.update(|_, cx| state::update(cx, |settings| settings.app.auto_update = on));
        visual.run_until_parked();
        assert_eq!(auto(&mut visual), on);
    }
}

#[gpui_kit::test]
fn the_info_page_of_a_second_window_has_no_updates(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    visual.update(|window, cx| {
        open_at(window, cx, Some(ABOUT));
    });
    frame(&mut visual);
    assert!(testing::has_id(&mut visual, "settings-button-about-github"));
    assert!(!testing::has_id(&mut visual, "settings-button-about-update"));
}

/// Asks to end the app for an update: how often it went ahead.
fn confirm(visual: &mut VisualTestContext, others: bool) -> Rc<Cell<usize>> {
    let went = Rc::new(Cell::new(0));
    let counted = went.clone();
    visual
        .cx
        .update(|cx| updates::confirm(others, Box::new(move |_| counted.set(counted.get() + 1)), cx));
    visual.run_until_parked();
    frame(visual);
    went
}

#[gpui_kit::test]
fn an_update_ends_the_app_at_once_where_nothing_is_lost(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let went = confirm(&mut visual, false);
    assert!(!asked(&mut visual));
    assert_eq!(went.get(), 1);
}

#[gpui_kit::test]
fn an_update_asks_while_something_is_copied_or_another_window_is_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let mut visual = open(cx, &disk, "C:\\x");
    let went = confirm(&mut visual, true);
    assert!(asked(&mut visual));
    press(&mut visual, "escape");
    assert!(!asked(&mut visual));
    assert_eq!(went.get(), 0, "no is no");

    let copying = background::copy(&mut visual, &disk);
    assert!(visual.update(|_, cx| closing::working(cx)));
    let went = confirm(&mut visual, false);
    assert!(asked(&mut visual));
    assert_eq!(went.get(), 0);
    visual.update(|window, cx| window.click("confirm-ok", cx));
    visual.run_until_parked();
    assert_eq!(went.get(), 1);
    drop(copying);
}
