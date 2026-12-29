//! Headless tests of changing what is in an archive: what is asked first, what glint-core is asked to do, and what is
//! shown then. They run on the fake disk.
use super::fake::*;
use super::*;
use crate::testing;
use glint_model::paths::into_text;
use gpui_kit::{Entity, TestAppContext};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// An archive with a name that is shown right to left.
const ZIP: &str = "C:\\a\\أرشيف.zip";
/// One that only opens.
const RAR: &str = "C:\\a\\old.rar";

struct Harness {
    explorer: Entity<Explorer>,
    disk: FakeDisk,
    events: Rc<RefCell<Vec<ExplorerEvent>>>,
}

impl ExplorerRig for Harness {
    fn explorer(&self) -> &Entity<Explorer> {
        &self.explorer
    }
}

impl GoSettles for Harness {}

impl EventRig for Harness {
    fn event_log(&self) -> &Rc<RefCell<Vec<ExplorerEvent>>> {
        &self.events
    }
}

fn harness(cx: &mut TestAppContext) -> Harness {
    let (explorer, disk, events) = explorer_on_disk(cx);
    disk.folder("C:\\", vec![folder("C:\\", "a"), folder("C:\\", "b")]);
    disk.folder(
        "C:\\a",
        vec![file("C:\\a", "أرشيف.zip", 5, 1), file("C:\\a", "old.rar", 5, 1)],
    );
    disk.folder(
        "C:\\b",
        vec![
            file("C:\\b", "new.txt", 1, 1),
            file("C:\\b", "inner.txt", 1, 1),
            folder("C:\\b", "sub"),
        ],
    );
    let docs = format!("{ZIP}\\docs");
    disk.archive_folder(
        ZIP,
        ZIP,
        vec![
            folder(ZIP, "docs"),
            file(ZIP, "inner.txt", 1, 1),
            file(ZIP, "other.txt", 1, 1),
        ],
    );
    disk.archive_folder(&docs, ZIP, vec![file(&docs, "deep.md", 7, 1)]);
    disk.archive_folder(RAR, RAR, vec![folder(RAR, "docs"), file(RAR, "inner.txt", 1, 1)]);
    Harness { explorer, disk, events }
}

fn paths(of: &[&str]) -> Vec<PathBuf> {
    of.iter().map(PathBuf::from).collect()
}

fn inside(path: &str) -> PathBuf {
    Path::new(ZIP).join(path)
}

impl Harness {
    fn requests(&self) -> Vec<Request> {
        let asked = |event| match event {
            ExplorerEvent::Request(request) => Some(request),
            _ => None,
        };
        self.events().into_iter().filter_map(asked).collect()
    }

    fn changes(&self) -> Vec<ArchiveChange> {
        self.disk
            .archive_changes()
            .into_iter()
            .map(|(_, change)| change)
            .collect()
    }

    fn selected(&self, cx: &TestAppContext) -> Vec<PathBuf> {
        let chosen = |tab: &Tab| tab.selection.iter().map(Path::to_path_buf).collect();
        self.read(cx, |e| e.active_tab().map(chosen).unwrap_or_default())
    }

    fn renaming(&self, cx: &TestAppContext) -> Option<PathBuf> {
        self.read(cx, |e| e.active_tab().and_then(|tab| tab.renaming.clone()))
    }

    fn put(folder: &str, of: &[&str], taken: TakenInArchive) -> ArchiveChange {
        ArchiveChange::Put {
            paths: paths(of),
            folder: folder.into(),
            taken,
        }
    }
}

#[gpui_kit::test]
fn deleting_in_an_archive_asks_first_and_only_then_deletes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, ZIP));
    for how in [Deleting::ToRecycleBin, Deleting::ForGood] {
        h.task(cx, |e, cx| {
            e.delete_paths(vec![inside("inner.txt")], how, Some(inside("other.txt")), cx)
        });
    }
    let asked = h.requests();
    let [Request::DeleteInArchive { edit, what }, Request::DeleteInArchive { .. }] = &asked[..] else {
        panic!("{asked:?}");
    };
    assert_eq!(*what, Subject::One("inner.txt".into()));
    assert_eq!(h.changes(), [], "nothing goes before the answer");

    let edit = edit.clone();
    assert!(h.task(cx, |_, cx| Explorer::edit_archive(edit, cx)));
    assert_eq!(h.changes(), [ArchiveChange::Delete(vec!["inner.txt".into()])]);
    assert_eq!(h.names(cx), ["docs", "other.txt"]);
    assert_eq!(h.selected(cx), [inside("other.txt")]);
    assert!(h.next_undo(cx).is_none(), "nothing brings it back");
}

#[gpui_kit::test]
fn an_archive_that_only_opens_says_so_whatever_is_tried(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.set_clipboard(&["C:\\b\\new.txt"], ClipboardMode::Copy);
    assert!(h.go(cx, RAR));
    let inner = PathBuf::from("C:\\a\\old.rar\\inner.txt");
    h.task(cx, |e, cx| {
        e.delete_paths(vec![inner.clone()], Deleting::ToRecycleBin, None, cx)
    });
    h.run(cx, |e, cx| e.begin_rename(Some(&inner), cx));
    h.task(cx, |e, cx| e.new_item(NewItem::Folder, cx));
    h.task(cx, |e, cx| e.paste(None, cx));
    h.task(cx, |e, cx| e.paste_queued(None, cx));
    h.task(cx, |_, cx| {
        Explorer::drop_files(paths(&["C:\\b\\new.txt"]), Path::new(RAR), DropAction::Copy, cx)
    });
    assert_eq!(h.notices(), vec![Notice::ReadOnly; 6]);
    assert_eq!((h.changes(), h.requests()), (Vec::new(), Vec::new()));
}

#[gpui_kit::test]
fn what_is_pasted_into_an_archive_is_copied_even_when_it_was_cut(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    for (queued, mode) in [
        (false, ClipboardMode::Cut),
        (true, ClipboardMode::Cut),
        (false, ClipboardMode::Copy),
    ] {
        h.disk.set_clipboard(&["C:\\b\\new.txt", "C:\\b\\sub"], mode);
        assert!(h.go(cx, &format!("{ZIP}\\docs")));
        h.task(cx, |e, cx| {
            if queued {
                e.paste_queued(None, cx)
            } else {
                e.paste(None, cx)
            }
        });
        let docs = |name: &str| inside("docs").join(name);
        assert_eq!(h.selected(cx), [docs("new.txt"), docs("sub")]);
        assert!(h.disk.exists("C:\\b\\new.txt"), "the original stays");
        assert_eq!(
            h.disk.clipboard().map(|files| files.mode),
            Some(mode),
            "and what was cut stays cut"
        );
        // Its names are free again for the next round.
        h.disk.archive_folder(&format!("{ZIP}\\docs"), ZIP, Vec::new());
    }
    let put = Harness::put("docs", &["C:\\b\\new.txt", "C:\\b\\sub"], TakenInArchive::NotAsked);
    assert_eq!(h.changes(), [put.clone(), put.clone(), put]);
}

#[gpui_kit::test]
fn a_drop_into_an_archive_copies_whatever_the_drag_wanted(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, ZIP));
    for action in [DropAction::Move, DropAction::Link, DropAction::Copy] {
        h.task(cx, |_, cx| {
            Explorer::drop_files(paths(&["C:\\b\\new.txt"]), &inside("docs"), action, cx)
        });
        h.disk.archive_folder(&format!("{ZIP}\\docs"), ZIP, Vec::new());
    }
    let put = Harness::put("docs", &["C:\\b\\new.txt"], TakenInArchive::NotAsked);
    assert_eq!(h.changes(), [put.clone(), put.clone(), put]);
    assert!(h.disk.exists("C:\\b\\new.txt"));
    assert!(h.read(cx, |e| e.is_in_changeable_archive(&inside("docs"))));
    assert!(!h.read(cx, |e| e.is_in_changeable_archive(Path::new("C:\\b"))));
}

#[gpui_kit::test]
fn names_that_are_taken_are_asked_about_before_anything_goes_in(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, ZIP));
    let of = ["C:\\b\\inner.txt", "C:\\b\\new.txt"];
    h.task(cx, |_, cx| {
        Explorer::drop_files(paths(&of), Path::new(ZIP), DropAction::Copy, cx)
    });
    let asked = h.requests();
    let [Request::TakenInArchive { edit, names }] = &asked[..] else {
        panic!("{asked:?}");
    };
    assert_eq!(names, &["inner.txt"]);
    assert_eq!(h.changes(), []);

    let edit = edit.clone();
    h.task(cx, |_, cx| {
        Explorer::put_in_archive(edit, TakenInArchive::ReplaceOlder, cx)
    });
    assert_eq!(h.changes(), [Harness::put("", &of, TakenInArchive::ReplaceOlder)]);
    assert_eq!(h.requests().len(), 1, "asked once");
}

#[gpui_kit::test]
fn an_archive_goes_neither_into_itself_nor_with_the_folder_it_is_in(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, ZIP));
    for around in [ZIP, "C:\\a"] {
        h.disk.set_clipboard(&[around], ClipboardMode::Copy);
        h.task(cx, |e, cx| e.paste(None, cx));
    }
    assert_eq!(h.changes(), []);
    let failed = |event: &ExplorerEvent| matches!(event, ExplorerEvent::Archive(ArchiveNotice::Failed { .. }));
    assert_eq!(h.events().iter().filter(|event| failed(event)).count(), 2);
}

#[gpui_kit::test]
fn a_rename_in_an_archive_shows_the_new_name_and_several_are_refused(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, ZIP));
    h.run(cx, |e, cx| e.begin_rename(Some(&inside("inner.txt")), cx));
    assert_eq!(h.renaming(cx), Some(inside("inner.txt")));
    h.task(cx, |e, cx| e.commit_rename("ملف.txt", cx));
    let rename = ArchiveChange::Rename {
        path: "inner.txt".into(),
        name: "ملف.txt".into(),
    };
    assert_eq!(h.changes(), [rename]);
    assert_eq!(h.selected(cx), [inside("ملف.txt")]);
    assert_eq!(h.renaming(cx), None);

    h.run(cx, |e, cx| {
        let rows = e.active_tab().unwrap().rows.clone();
        e.select_all(&rows, cx);
    });
    h.run(cx, |e, cx| e.begin_rename(None, cx));
    assert_eq!(h.notices(), [Notice::NotInArchive]);
}

#[gpui_kit::test]
fn nothing_is_duplicated_in_an_archive(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, ZIP));
    h.run(cx, |e, cx| e.set_selection(&[inside("inner.txt")], None, None, cx));
    h.task(cx, Explorer::duplicate);
    assert_eq!(h.notices(), [Notice::NotInArchive]);
    assert_eq!((h.changes(), h.disk.ops()), (Vec::new(), Vec::new()));
}

#[gpui_kit::test]
fn a_new_folder_in_an_archive_gets_its_name_typed_and_a_new_file_is_refused(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, &format!("{ZIP}\\docs")));
    h.task(cx, |e, cx| e.new_item(NewItem::Folder, cx));
    let made = inside("docs").join("New folder");
    let folder = ArchiveChange::NewFolder {
        folder: "docs".into(),
        name: "New folder".into(),
    };
    assert_eq!(h.changes(), [folder]);
    assert_eq!((h.selected(cx), h.renaming(cx)), (vec![made.clone()], Some(made)));
    assert!(h.next_undo(cx).is_none());

    h.task(cx, |e, cx| e.new_item(NewItem::File, cx));
    h.task(cx, |e, cx| e.paste_as_links(None, cx));
    assert_eq!(h.notices(), [Notice::NotInArchive, Notice::NotInArchive]);
    assert_eq!(h.changes().len(), 1);
}

#[gpui_kit::test]
fn a_password_is_asked_for_and_the_change_goes_on_once_it_is_given(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, ZIP));
    h.disk.lock_archive(ZIP, Some(&format!("{ZIP}\\inner.txt")));
    h.task(cx, |_, cx| {
        Explorer::drop_files(paths(&["C:\\b\\new.txt"]), Path::new(ZIP), DropAction::Copy, cx)
    });
    let asked = h.requests();
    let [Request::ArchivePassword { inside: wants, edit }] = &asked[..] else {
        panic!("{asked:?}");
    };
    assert_eq!(*wants, inside("inner.txt"));
    let failed = |event: &ExplorerEvent| matches!(event, ExplorerEvent::Archive(ArchiveNotice::Failed { .. }));
    assert!(!h.events().iter().any(failed), "it is asked, not told as a failure");

    h.disk.lock_archive(ZIP, None);
    let edit = edit.clone();
    assert!(h.task(cx, |_, cx| Explorer::edit_archive(edit, cx)));
    assert_eq!(
        h.changes(),
        [Harness::put("", &["C:\\b\\new.txt"], TakenInArchive::NotAsked)]
    );
}

#[gpui_kit::test]
fn a_change_that_fails_says_why_and_leaves_what_is_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, ZIP));
    let before = h.names(cx);
    h.disk.fail_archive_next("There is not enough space on the disk");
    h.task(cx, |e, cx| e.new_item(NewItem::Folder, cx));
    let failure = ArchiveNotice::Failed {
        what: ArchiveFailure::ChangeArchive("أرشيف.zip".into()),
        message: "There is not enough space on the disk".into(),
    };
    assert!(h.events().contains(&ExplorerEvent::Archive(failure)));
    assert_eq!(h.names(cx), before);
    assert_eq!(h.renaming(cx), None);
}

#[gpui_kit::test]
fn the_other_pane_takes_copies_into_its_archive_and_no_moves(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\b"));
    h.task(cx, |e, cx| {
        e.open_in_other_pane(glint_model::location::Location::parse(ZIP), None, cx)
    });
    h.run(cx, |e, cx| e.focus_pane(0, cx));
    assert!(h.read(cx, |e| e.other_pane_folder().is_none()
        && e.other_pane_archive().is_some()));
    let of = paths(&["C:\\b\\new.txt"]);
    h.task(cx, |e, cx| e.copy_to_other_pane(JobKind::Move, Some(of.clone()), cx));
    assert_eq!((h.changes(), h.notices()), (Vec::new(), vec![Notice::NotInArchive]));
    h.task(cx, |e, cx| e.copy_to_other_pane(JobKind::Copy, Some(of), cx));
    assert_eq!(
        h.changes(),
        [Harness::put("", &["C:\\b\\new.txt"], TakenInArchive::NotAsked)]
    );
}

/// The archive is open, but at another folder than the files went into.
#[gpui_kit::test]
fn what_goes_where_no_tab_shows_it_is_told(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, ZIP));
    let of = paths(&["C:\\b\\new.txt"]);
    h.task(cx, |_, cx| {
        Explorer::drop_files(of, &inside("docs"), DropAction::Copy, cx)
    });
    let added = ArchiveNotice::Added {
        what: Subject::One("new.txt".into()),
        archive: ZIP.into(),
    };
    assert!(h.events().contains(&ExplorerEvent::Archive(added)), "{:?}", h.events());
    assert_eq!(h.names(cx), ["docs", "inner.txt", "other.txt"]);
}

#[gpui_kit::test]
fn a_new_folder_leaves_someone_who_moved_on_where_they_are(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, ZIP));
    let gate = h.disk.hold_stages();
    let making = h.explorer.update(cx, |e, cx| e.new_item(NewItem::Folder, cx));
    cx.run_until_parked();
    assert!(h.go(cx, "C:\\b"));
    drop(gate);
    cx.run_until_parked();
    drop(making);
    assert_eq!(h.changes().len(), 1);
    assert_eq!(h.names(cx), ["sub", "inner.txt", "new.txt"]);
    assert_eq!(h.renaming(cx), None);
}

#[gpui_kit::test]
fn another_pane_with_the_same_archive_shows_the_change_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, ZIP));
    h.task(cx, |e, cx| {
        e.open_in_other_pane(glint_model::location::Location::parse(ZIP), None, cx)
    });
    h.run(cx, |e, cx| e.focus_pane(0, cx));
    h.task(cx, |e, cx| e.new_item(NewItem::Folder, cx));
    let other = h.read(cx, |e| {
        let tab = e.pane_tab(1).unwrap();
        tab.rows.iter().map(|entry| entry.name.clone()).collect::<Vec<_>>()
    });
    assert!(other.contains(&"New folder".to_string()), "{other:?}");
}

/// They are extracted first, and then go in as files from the disk do.
#[gpui_kit::test]
fn what_is_in_one_archive_goes_into_the_one_in_the_other_pane(cx: &mut TestAppContext) {
    const TWO: &str = "C:\\b\\two.zip";
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.archive_folder(TWO, TWO, vec![file(TWO, "from.txt", 1, 1)]);
    assert!(h.go(cx, TWO));
    h.task(cx, |e, cx| {
        e.open_in_other_pane(glint_model::location::Location::parse(ZIP), None, cx)
    });
    h.run(cx, |e, cx| e.focus_pane(0, cx));
    let of = vec![Path::new(TWO).join("from.txt")];
    h.task(cx, |e, cx| e.copy_to_other_pane(JobKind::Copy, Some(of), cx));
    let jobs: Vec<_> = h
        .events()
        .into_iter()
        .filter_map(|event| match event {
            ExplorerEvent::FromArchive(job) => Some(job),
            _ => None,
        })
        .collect();
    let [job] = &jobs[..] else { panic!("{jobs:?}") };
    let job = job.clone();
    h.task(cx, |_, cx| Explorer::run_archive_job(job, cx));
    let changes = h.changes();
    let [ArchiveChange::Put { paths, folder, .. }] = &changes[..] else {
        panic!("{changes:?}");
    };
    assert!(
        paths[0].ends_with("from.txt") && !paths[0].starts_with(TWO),
        "{paths:?}"
    );
    assert_eq!(folder, "");

    // What is in the Recycle Bin is brought back first.
    assert!(h.go(cx, glint_model::paths::RECYCLE_BIN));
    let of = self::paths(&["C:\\$Recycle.Bin\\S-1\\$R1.txt"]);
    h.task(cx, |e, cx| e.copy_to_other_pane(JobKind::Copy, Some(of), cx));
    assert_eq!(h.changes().len(), 1);
}

/// What was typed is still there to be put right.
#[gpui_kit::test]
fn a_rename_by_tab_that_fails_leaves_its_box_open_and_usable(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, ZIP));
    h.run(cx, |e, cx| e.begin_rename(Some(&inside("inner.txt")), cx));
    h.disk.fail_archive_next("“other.txt” is in the archive already");
    h.task(cx, |e, cx| {
        e.step_rename_in(e.active_tab_id(), "other.txt", RenameStep::Next, cx)
    });
    assert_eq!(h.renaming(cx), Some(inside("inner.txt")));
    assert!(!h.read(cx, |e| e.rename_busy(e.active_tab_id())));
}

/// Its results lie in many folders, so nothing says where the copies would go.
#[gpui_kit::test]
fn the_other_pane_takes_nothing_into_an_archive_that_is_searched(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\b"));
    h.task(cx, |e, cx| {
        e.open_in_other_pane(glint_model::location::Location::parse(ZIP), None, cx)
    });
    h.run(cx, |e, cx| e.focus_pane(1, cx));
    assert_eq!(h.names(cx), ["docs", "inner.txt", "other.txt"]);
    let searching = h
        .explorer
        .update(cx, |e, cx| e.run_find("inner", &Wider::default(), cx));
    cx.run_until_parked();
    h.run(cx, |e, cx| e.focus_pane(0, cx));
    assert!(h.read(cx, |e| e.other_pane_archive().is_none()));
    let of = paths(&["C:\\b\\new.txt"]);
    h.task(cx, |e, cx| e.copy_to_other_pane(JobKind::Copy, Some(of), cx));
    assert_eq!(h.changes(), []);
    drop(searching);
}

/// Attachments of a mail: a copy of them is made first, which goes into the archive and then away.
#[gpui_kit::test]
fn files_without_a_path_go_into_an_archive_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, ZIP));
    h.disk.promise_files(&["letter.pdf"]);
    let named = paths(&["letter.pdf"]);
    h.task(cx, |_, cx| {
        Explorer::drop_files(named, Path::new(ZIP), DropAction::Fetch, cx)
    });
    h.task(cx, |e, cx| e.paste(Some(&inside("docs")), cx));

    let changes = h.changes();
    let [
        ArchiveChange::Put {
            paths: dropped,
            folder: top,
            ..
        },
        ArchiveChange::Put {
            paths: pasted,
            folder: docs,
            ..
        },
    ] = &changes[..]
    else {
        panic!("{changes:?}");
    };
    assert_eq!((top.as_str(), docs.as_str()), ("", "docs"));
    let staged = h.disk.unstaged();
    assert_eq!(staged.len(), 2, "nothing is left of the way they took");
    assert_eq!(dropped, &[staged[0].join("letter.pdf")]);
    assert_eq!(pasted, &[staged[1].join("letter.pdf")]);
}

/// The answer comes later, and the copy has to be there for it.
#[gpui_kit::test]
fn files_without_a_path_are_kept_while_an_archive_asks_about_their_names(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, ZIP));
    h.disk.promise_files(&["inner.txt"]);
    let named = paths(&["inner.txt"]);
    h.task(cx, |_, cx| {
        Explorer::drop_files(named, Path::new(ZIP), DropAction::Fetch, cx)
    });
    let asked = h.requests();
    let [Request::TakenInArchive { edit, names }] = &asked[..] else {
        panic!("{asked:?}");
    };
    assert_eq!(
        (names.as_slice(), h.changes().len()),
        (&["inner.txt".to_owned()][..], 0)
    );
    assert_eq!(h.disk.unstaged(), [] as [PathBuf; 0]);

    let edit = edit.clone();
    assert!(h.task(cx, |_, cx| Explorer::put_in_archive(
        edit,
        TakenInArchive::ReplaceOlder,
        cx
    )));
    let changes = h.changes();
    assert!(
        matches!(&changes[..], [ArchiveChange::Put { paths, .. }] if h.disk.exists(&into_text(paths[0].clone()))),
        "{changes:?}"
    );
}

#[gpui_kit::test]
fn files_without_a_path_are_not_asked_for_where_they_cannot_go(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, RAR));
    h.disk.promise_files(&["letter.pdf"]);
    for dest in [RAR, "shell:RecycleBinFolder"] {
        let named = paths(&["letter.pdf"]);
        h.task(cx, |_, cx| {
            Explorer::drop_files(named, Path::new(dest), DropAction::Fetch, cx)
        });
    }
    assert_eq!((h.changes(), h.disk.ops().len()), (Vec::new(), 0));
    assert_eq!(h.disk.unstaged(), [] as [PathBuf; 0]);
}
