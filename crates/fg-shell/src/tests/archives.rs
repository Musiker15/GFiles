//! An archive that can be changed, in the window: what is asked before something changes, and what the keys do in one.

use super::pairs::act;
use super::*;
use glint_explorer::explorer::{ArchiveChange, ClipboardMode, TakenInArchive};
use glint_kit::testing::{by_id, click, has_id};
use std::path::PathBuf;

const ZIP: &str = "C:\\x\\pack.zip";

/// `C:\x\pack.zip`, open, with a folder and two files in it.
fn in_a_zip(cx: &mut TestAppContext) -> (VisualTestContext, FakeDisk) {
    let disk = disk();
    disk.archive_folder(
        ZIP,
        ZIP,
        vec![
            folder(ZIP, "docs"),
            file(ZIP, "alpha.txt", 1, 0),
            file(ZIP, "other.txt", 1, 0),
        ],
    );
    let visual = open(cx, &disk, ZIP);
    (visual, disk)
}

fn select(visual: &mut VisualTestContext, name: &str) {
    let path = PathBuf::from(ZIP).join(name);
    act(visual, |e, cx| e.select_only(Some(&path), cx));
}

fn changes(disk: &FakeDisk) -> Vec<ArchiveChange> {
    disk.archive_changes().into_iter().map(|(_, change)| change).collect()
}

#[gpui_kit::test]
fn delete_in_an_archive_asks_and_cancel_leaves_it_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, disk) = in_a_zip(cx);
    select(&mut visual, "alpha.txt");
    press(&mut visual, "delete");
    assert_eq!(
        by_id(&mut visual, "confirm").description(),
        Some("Delete “alpha.txt” from “pack.zip”? An archive has no Recycle Bin, so this can't be undone.")
    );
    // Enter does nothing to a question about something that can't be taken back.
    press(&mut visual, "enter");
    assert!(has_id(&mut visual, "confirm"));
    click(&mut visual, "confirm-cancel");
    frame(&mut visual);
    assert_eq!(changes(&disk), []);

    press(&mut visual, "shift-delete");
    click(&mut visual, "confirm-ok");
    frame(&mut visual);
    assert_eq!(changes(&disk), [ArchiveChange::Delete(vec!["alpha.txt".into()])]);
    assert!(disk.ops().is_empty(), "Windows isn't asked to delete anything");
}

#[gpui_kit::test]
fn a_paste_that_meets_a_name_asks_what_becomes_of_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for (answer, taken) in [
        ("in-archive-cancel", None),
        ("in-archive-skip", Some(TakenInArchive::Skip)),
        ("in-archive-both", Some(TakenInArchive::KeepBoth)),
        ("in-archive-newer", Some(TakenInArchive::ReplaceOlder)),
        ("in-archive-replace", Some(TakenInArchive::Replace)),
    ] {
        let (mut visual, disk) = in_a_zip(cx);
        disk.set_clipboard(&["C:\\x\\alpha.txt"], ClipboardMode::Copy);
        press(&mut visual, "ctrl-v");
        assert_eq!(
            by_id(&mut visual, "confirm").description(),
            Some("“alpha.txt” is in “pack.zip” already. If you replace it, the one there is gone for good.")
        );
        click(&mut visual, answer);
        frame(&mut visual);
        let put = |taken| ArchiveChange::Put {
            paths: vec!["C:\\x\\alpha.txt".into()],
            folder: String::new(),
            taken,
        };
        assert_eq!(
            changes(&disk),
            taken.map(put).into_iter().collect::<Vec<_>>(),
            "{answer}"
        );
        visual.update(|window, _| window.remove_window());
        visual.run_until_parked();
    }
}

#[gpui_kit::test]
fn the_password_is_asked_for_when_an_archive_wants_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, disk) = in_a_zip(cx);
    disk.lock_archive(ZIP, Some(&format!("{ZIP}\\alpha.txt")));
    press(&mut visual, "ctrl-shift-n");
    assert!(visual.update(glint_kit::kit::WindowExt::has_active_dialog));
    assert_eq!(changes(&disk), []);
}
