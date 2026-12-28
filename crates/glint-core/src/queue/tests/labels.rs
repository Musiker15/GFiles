//! The labels, tags and comments that are kept beside the items, as on a USB stick: each goes with its item and no other.

use super::super::log::Line;
use super::*;

/// Runs `job` as one between two drives, where a move can't rename: each file is copied, and then its original goes.
pub(super) fn copy_and_remove(job: &Job) {
    plan::NO_RENAMES.set(true);
    run(job);
    plan::NO_RENAMES.set(false);
}

/// Gives the items of these names in `folder` a `label` that is kept beside them, as on a stick.
fn label_beside(folder: &Path, names: &[&str], label: &str) {
    let marks = crate::marks::Marks {
        label: Some(label.into()),
        ..Default::default()
    };
    let changes: Vec<_> = names.iter().map(|&name| (name.to_owned(), marks.clone())).collect();
    crate::marks::beside::change(folder, &changes, 1).unwrap();
}

/// Makes files of these names in `folder`, each with a `label` beside it.
fn labeled_files(folder: &Path, names: &[&str], label: &str) {
    std::fs::create_dir_all(folder).unwrap();
    for file in names.iter().map(|name| folder.join(name)) {
        std::fs::write(&file, "text").unwrap();
        // A read-only file can't have its marks in itself.
        glint_win::files::set_attributes(&file, glint_model::entries::attr::READONLY).unwrap();
    }
    label_beside(folder, names, label);
}

/// The labels that are kept beside the items of `folder`, each behind the item's name.
fn labels_beside(folder: &Path) -> Vec<String> {
    let lines = crate::marks::beside::read(folder).map(|beside| beside.lines);
    let labels = lines.unwrap_or_default().into_iter();
    let mut labels: Vec<String> = labels
        .map(|line| format!("{} {}", line.name, line.marks.label.unwrap()))
        .collect();
    labels.sort_unstable();
    labels
}

/// Bug: the file that has the marks of those beside it, as on a stick, was copied like any other. Where one was there, it was
/// asked about, and "Replace" took the labels of what was there. What stayed behind lost its own.
#[test]
fn the_marks_beside_the_files_go_along_each_with_its_file() {
    // Where "b" and "d" are in the folder there, "b" is skipped.
    let moved = |way: fn(&Job), names: [&str; 2]| {
        let (dir, from, to) = from_and_to("marks-beside");
        let (album, there) = (from.join("album"), to.join("album"));
        labeled_files(&album, &names, "Red");
        labeled_files(&there, &["b", "d"], "Blue");
        let job = job_on(JobKind::Move, &[&album], &to);
        *job.always.lock().unwrap() = Some(Answer::Skip);
        way(&job);
        let found = (labels_beside(&album), labels_beside(&there), album.exists());
        let _ = std::fs::remove_dir_all(&dir);
        let view = job.view().clone();
        assert_eq!((view.files, view.errors.len()), (2, 0), "{:?}", view.errors);
        found
    };
    for way in [run as fn(&Job), copy_and_remove] {
        let [a, b, c, d] = ["a Red", "b Blue", "c Red", "d Blue"].map(String::from);
        let arrived = vec![a.clone(), b.clone(), d.clone()];
        assert_eq!(moved(way, ["a", "b"]), (vec!["b Red".into()], arrived, true));
        assert_eq!(moved(way, ["a", "c"]), (Vec::new(), vec![a, b, c, d], false));
    }
}

/// Bug: where marks are kept beside the files, one without any that replaced another had the label, the tags and the comment of
/// that one.
#[test]
fn a_file_that_replaces_another_doesnt_have_the_marks_of_that_one() {
    let (dir, from, to) = from_and_to("marks-replaced");
    std::fs::write(from.join("a"), "new").unwrap();
    labeled_files(&to, &["a", "b"], "Blue");
    let job = job_on(JobKind::Copy, &[&from.join("a")], &to);
    *job.always.lock().unwrap() = Some(Answer::Replace);
    run(&job);
    let found = (std::fs::read_to_string(to.join("a")).unwrap(), labels_beside(&to));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(found, ("new".into(), vec!["b Blue".into()]));
}

/// Bug: a change of marks in a folder drops the lines of what has gone from it. Those of files that a move had just taken away
/// were still to go along.
#[test]
fn a_label_that_is_set_while_files_leave_a_folder_doesnt_cost_theirs() {
    let (dir, from, to) = from_and_to("marks-meanwhile");
    labeled_files(&from, &["a", "b"], "Red");
    let there = from.clone();
    run::ONCE_COPIED.set(Some(Box::new(move || {
        std::fs::remove_file(there.join("a")).unwrap();
        label_beside(&there, &["b"], "Blue");
        assert_eq!(labels_beside(&there), ["a Red", "b Blue"]);
    })));
    copy_and_remove(&job_on(JobKind::Move, &[&from.join("a"), &from.join("b")], &to));
    let arrived = labels_beside(&to);
    // Once the job has ended, they are dropped as ever.
    labeled_files(&from, &["c"], "Green");
    let left = labels_beside(&from);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        (arrived, left),
        (vec!["a Red".into(), "b Blue".into()], vec!["c Green".into()])
    );
}

/// Bug: with marks that are kept beside the items, as on a stick, a folder that went into one of its name gave that one its own
/// label, tags and comment, and left them behind for the next folder of its name.
#[test]
fn items_that_meet_ones_of_their_names_take_their_own_marks_along_and_no_more() {
    for way in [run as fn(&Job), copy_and_remove] {
        let (dir, from, to) = from_and_to("marks-of-their-own");
        for (folder, label) in [(&from, "Red"), (&to, "Blue")] {
            std::fs::create_dir(folder.join("album")).unwrap();
            labeled_files(folder, &["a", "b"], label);
            label_beside(folder, &["album"], label);
        }
        let [a, album, b] = ["a", "album", "b"].map(|name| from.join(name));
        let job = job_on(JobKind::Move, &[&a, &album, &b], &to);
        *job.always.lock().unwrap() = Some(Answer::Both);
        way(&job);
        let album = crate::marks::read(&into_text(to.join("album"))).label;
        let found = (labels_beside(&from), labels_beside(&to), names_in(&from));
        let _ = std::fs::remove_dir_all(&dir);
        let there = ["a (2) Red", "a Blue", "album Blue", "b (2) Red", "b Blue"].map(String::from);
        assert_eq!(found, (Vec::new(), there.to_vec(), Vec::new()));
        assert_eq!((album.as_deref(), job.view().errors.len()), (Some("Blue"), 0));
    }
}

/// Bug: a folder that had gone but for the marks of what had been in it stayed without a word when those of another item of
/// the job couldn't be read.
#[test]
fn marks_that_stay_keep_only_the_folder_they_are_in() {
    let (dir, from, to) = from_and_to("marks-that-stay");
    let (closed, trip) = (from.join("closed"), from.join("trip"));
    labeled_files(&closed, &["a"], "Red");
    labeled_files(&trip.join("day"), &["b"], "Red");
    label_beside(&trip, &["day"], "Red");
    let marks = closed.join(".glint-marks");
    icacls(&marks, &["/deny", "*S-1-1-0:(RD)"]);
    let job = job_on(JobKind::Move, &[&closed, &trip], &to);
    copy_and_remove(&job);
    icacls(&marks, &["/remove:d", "*S-1-1-0"]);
    let day = crate::marks::read(&into_text(to.join("trip").join("day"))).label;
    let found = (labels_beside(&closed), trip.exists(), day.as_deref() == Some("Red"));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(found, (vec!["a Red".into()], false, true));
    assert_eq!(job.view().failures(FailureKind::MarksLeft), 1);
}

/// The labels of many go along at once. Those of files that had been renamed when the power went were still to go.
#[test]
fn a_move_that_goes_on_takes_the_marks_of_what_it_had_renamed() {
    let (dir, from, to) = from_and_to("marks-cut-off");
    labeled_files(&from, &["a", "b", "c"], "Red");
    let items = ["a", "b", "c"].map(|name| from.join(name));
    let job = resumed::logged(&dir, JobKind::Move, &items.each_ref().map(PathBuf::as_path), &to);
    for name in ["a", "b"] {
        job.say(&[Line::Rename {
            from: (&from.join(name)).into(),
            to: (&to.join(name)).into(),
        }]);
        std::fs::rename(from.join(name), to.join(name)).unwrap();
    }
    drop(job);
    let view = resumed::go_on(&dir);
    let found = (labels_beside(&from), labels_beside(&to));
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(view.errors, []);
    assert_eq!(
        found,
        (Vec::new(), ["a Red", "b Red", "c Red"].map(String::from).to_vec())
    );
}

/// Bug: the marks beside what was in a folder whose name ends in a dot were looked for in the one that Windows makes of that
/// name. They were left there without a word, or taken from a neighbor.
#[test]
fn labels_beside_come_along_from_a_folder_that_ends_in_a_dot() {
    for has_neighbor in [false, true] {
        let (dir, from, to) = from_and_to("marks-dot");
        let album = exact_path(&from.join("album.")).into_owned();
        labeled_files(&album, &["a"], "Red");
        if has_neighbor {
            labeled_files(&from.join("album"), &["a"], "Blue");
        }
        let job = job_on(JobKind::Move, &[&from.join("album.")], &to);
        copy_and_remove(&job);
        let there = exact_path(&to.join("album.")).into_owned();
        let found = (
            labels_beside(&there),
            album.exists(),
            labels_beside(&from.join("album")),
        );
        let errors = job.view().errors.clone();
        let _ = std::fs::remove_dir_all(exact_path(&album));
        let _ = std::fs::remove_dir_all(there);
        let _ = std::fs::remove_dir_all(&dir);
        let of_neighbor = if has_neighbor {
            vec!["a Blue".into()]
        } else {
            Vec::new()
        };
        assert_eq!(found, (vec!["a Red".into()], false, of_neighbor), "{errors:?}");
        assert_eq!(errors, []);
    }
}

/// A folder in which a line stays that nobody can read stays as it is, its write protection too.
#[test]
fn a_folder_that_keeps_a_line_nobody_can_read_stays_write_protected() {
    let (dir, from, to) = from_and_to("marks-unread-line");
    let album = from.join("album");
    labeled_files(&album, &["a"], "Red");
    let marks = album.join(".glint-marks");
    let mut lines = std::fs::read_to_string(&marks).unwrap();
    lines.push_str("not a line of ours\n");
    glint_win::files::set_attributes(&marks, glint_model::entries::attr::HIDDEN).unwrap();
    std::fs::write(&marks, lines).unwrap();
    glint_win::files::set_attributes(&album, glint_model::entries::attr::READONLY).unwrap();
    copy_and_remove(&job_on(JobKind::Move, &[&album], &to));
    let kept = std::fs::metadata(&album).map(|m| m.permissions().readonly());
    let text = std::fs::read_to_string(&marks).unwrap_or_default();
    let _ = glint_win::files::set_attributes(&album, glint_model::entries::attr::DIRECTORY);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(text.contains("not a line of ours"), "{text}");
    assert!(kept.unwrap());
}
