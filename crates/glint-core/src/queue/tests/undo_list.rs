//! What a job lists for Undo: the folders it made there, whole, and any other file by itself. Of a move it is only what left.

use super::*;
use std::os::windows::fs::OpenOptionsExt;

/// Makes each of the files `names` in `folder`, with its own name as text.
fn put(folder: &Path, names: &[&str]) {
    for name in names {
        let file = folder.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, name).unwrap();
    }
}

/// Holds the file at `path` open so that it can be copied, and not deleted.
fn hold(path: &Path) -> std::fs::File {
    std::fs::File::options().read(true).share_mode(1).open(path).unwrap()
}

/// Puts each of `made` back where it came from, the last one first, as the explorer does.
fn take_back(made: &[Made]) {
    for made in made.iter().rev() {
        std::fs::create_dir_all(Path::new(&made.from).parent().unwrap()).unwrap();
        glint_win::files::move_no_replace(Path::new(&made.to), Path::new(&made.from)).unwrap();
    }
}

/// Bug: with a copy whose original never left among them, Undo asked whether it should replace that.
#[test]
fn a_move_lists_for_undo_what_left_and_a_folder_whole_when_nothing_stayed_in_it() {
    let (dir, from, to) = from_and_to("undo-left");
    put(
        &from,
        &[r"album\2025\a", r"album\2025\sides\b", r"album\c", r"album\open"],
    );
    // It is there already, so nothing is renamed.
    std::fs::create_dir(to.join("album")).unwrap();
    let open = hold(&from.join(r"album\open"));
    let view = answered(JobKind::Move, &[&from.join("album")], &to, Answer::Skip);
    drop(open);
    let pair = |name: &str| Made {
        from: into_text(from.join(name)),
        to: into_text(to.join(name)),
    };
    assert_eq!(view.made, [pair(r"album\2025"), pair(r"album\c")]);
    assert!(!view.stayed);
    take_back(&view.made);
    assert_eq!(walk_count(&from), 4);
    assert_eq!(names_in(&to.join("album")), ["open"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bug: the first of two folders of one name was renamed there and the second went into it, so Undo gave the first what was
/// in both.
#[test]
fn undo_of_a_move_of_two_folders_of_one_name_gives_each_its_own() {
    let (dir, from, to) = from_and_to("undo-one-name");
    let files = [r"a\photos\1", r"b\photos\2", r"b\photos\more\3"];
    put(&from, &files);
    let sources = [from.join(r"a\photos"), from.join(r"b\photos")];
    let view = answered(JobKind::Move, &[&sources[0], &sources[1]], &to, Answer::Skip);
    assert_eq!(names_in(&to.join("photos")), ["1", "2", "more"]);
    assert_eq!(
        (names_in(&from.join("a")).len(), names_in(&from.join("b")).len()),
        (0, 0)
    );
    take_back(&view.made);
    for file in files {
        assert_eq!(
            std::fs::read_to_string(from.join(file)).unwrap(),
            file,
            "{:?}",
            view.made
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bug: the first of two files of one name was renamed there and the second copied over it. After a cancel nothing was where
/// the first had been.
#[test]
fn a_stopped_move_of_files_of_one_name_takes_none_away() {
    let (dir, from, to) = from_and_to("undo-stopped");
    let names = [r"a\x", r"b\x", r"c\glint-test-cancel-on-purpose.bin"];
    put(&from, &names);
    std::fs::create_dir(to.join("c")).unwrap();
    let sources = [from.join(r"a\x"), from.join(r"b\x"), from.join("c")];
    let view = answered(
        JobKind::Move,
        &sources.each_ref().map(PathBuf::as_path),
        &to,
        Answer::Replace,
    );
    for name in names {
        assert_eq!(std::fs::read_to_string(from.join(name)).unwrap(), name);
    }
    assert_eq!((view.state, view.made), (JobState::Cancelled, vec![]));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The copies of a move that could take nothing away are Undo's to recycle, and not to put over their originals.
#[test]
fn a_move_that_took_nothing_away_has_copied() {
    let (dir, from, to) = from_and_to("undo-stayed");
    put(&from, &[r"album\open"]);
    std::fs::create_dir(from.join(r"album\empty")).unwrap();
    std::fs::create_dir(to.join("album")).unwrap();
    let open = hold(&from.join(r"album\open"));
    let view = answered(JobKind::Move, &[&from.join("album")], &to, Answer::Skip);
    drop(open);
    // The empty folder is no more gone than the file is.
    assert_eq!(names_in(&from.join("album")), ["empty", "open"]);
    let made: Vec<&str> = view.made.iter().map(|made| made.to.as_str()).collect();
    let there = [r"album\empty", r"album\open"].map(|name| into_text(to.join(name)));
    assert_eq!(made, there);
    assert!(view.stayed);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bug: a folder that somebody made while the job asked about another name was taken for one the job made, and Undo took it
/// back with what they had put there.
#[test]
fn a_folder_made_while_the_job_asks_is_not_undos() {
    let (dir, from, to) = from_and_to("undo-meanwhile");
    put(&from, &[r"album\mine", "taken"]);
    put(&to, &["taken"]);
    let job = Arc::new(job_on(JobKind::Copy, &[&from.join("album"), &from.join("taken")], &to));
    let ended = waiting(&job, run);
    while job.view().state != JobState::Asking {
        std::thread::sleep(SETTLE);
    }
    put(&to, &[r"album\theirs"]);
    job.steer(|control| control.answer = Some(Answer::Skip));
    ended.recv_timeout(Duration::from_secs(5)).unwrap();
    let view = job.view().clone();
    assert_eq!(names_in(&to.join("album")), ["mine", "theirs"]);
    let made: Vec<&str> = view.made.iter().map(|made| made.to.as_str()).collect();
    assert_eq!(made, [into_text(to.join(r"album\mine"))]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bug: a move of which no original was left to take away had Undo recycle all its copies, also the one of a file whose
/// original somebody had deleted meanwhile. That copy was the only one.
#[test]
fn the_only_copy_left_by_a_move_is_not_undos_to_recycle() {
    let (dir, from, to) = from_and_to("undo-only-copy");
    put(&from, &[r"album\gone", r"album\changed", r"more\changed", "gone"]);
    let there = from.clone();
    run::ONCE_COPIED.set(Some(Box::new(move || {
        for name in [r"album\gone", "gone"] {
            std::fs::remove_file(there.join(name)).unwrap();
        }
        for name in [r"album\changed", r"more\changed"] {
            std::fs::write(there.join(name), "changed meanwhile").unwrap();
        }
    })));
    let items = ["album", "more", "gone"].map(|name| from.join(name));
    let job = job_on(JobKind::Move, &items.each_ref().map(PathBuf::as_path), &to);
    labels::copy_and_remove(&job);
    let view = job.view().clone();
    let _ = std::fs::remove_dir_all(&dir);
    let made: Vec<&str> = view.made.iter().map(|made| made.to.as_str()).collect();
    assert!(view.stayed);
    assert_eq!(made, ["more", r"album\changed"].map(|name| into_text(to.join(name))));
    let lost = view
        .errors
        .iter()
        .filter(|e| e.path.ends_with("gone"))
        .map(|e| e.error.as_str());
    let why = "The original isn't there any more, so only its copy is left";
    assert_eq!(lost.collect::<Vec<_>>(), [why, why]);
}

/// Bug: a move of nothing but an empty folder into one of its name had copied, as it seemed, though the folder had gone.
#[test]
fn a_move_whose_folders_went_has_moved() {
    let (dir, from, to) = from_and_to("undo-empty");
    std::fs::create_dir(from.join("album")).unwrap();
    std::fs::create_dir(to.join("album")).unwrap();
    let view = answered(JobKind::Move, &[&from.join("album")], &to, Answer::Skip);
    let is_left = from.join("album").exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!((is_left, view.stayed, view.made), (false, false, vec![]));
}
