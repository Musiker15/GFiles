//! What could lose a file: the same file by two paths, copies and drives that are gone, a job stopped at a bad moment,
//! and what is left once Windows has tried again.

use super::*;
use glint_win::files::make_junction;

const ALL: [Answer; 4] = [Answer::Replace, Answer::Newer, Answer::Skip, Answer::Both];

/// Another path to `folder`, through a junction beside it.
fn another_path(folder: &Path) -> PathBuf {
    let link = folder.with_file_name("another path");
    make_junction(&link, folder).unwrap();
    link
}

/// A file or folder put onto itself by another path: as it was, whatever the answer, and named by the job.
#[test]
fn an_item_put_onto_itself_by_another_path_stays() {
    for kind in [JobKind::Copy, JobKind::Move] {
        for answer in ALL {
            let (dir, home, _) = from_and_to("itself");
            std::fs::write(home.join("f"), "the only one").unwrap();
            std::fs::create_dir(home.join("album")).unwrap();
            std::fs::write(home.join(r"album\a"), "the only one").unwrap();
            let link = another_path(&home);
            let view = answered(kind, &[&link.join("f"), &link.join("album")], &home, answer);
            assert_eq!(names_in(&home), ["album", "f"], "{kind:?} {answer:?}");
            assert_eq!(names_in(&home.join("album")), ["a"], "{kind:?} {answer:?}");
            assert_eq!(std::fs::read(home.join("f")).unwrap(), b"the only one");
            assert_eq!((view.errors.len(), &view.made[..]), (2, &[][..]), "{:?}", view.errors);
            std::fs::remove_dir(&link).unwrap();
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

/// The same, with the other path only somewhere inside the folder that is there.
#[test]
fn a_file_put_onto_itself_deep_in_a_folder_stays() {
    for answer in ALL {
        let (dir, from, to) = from_and_to("itself-deep");
        std::fs::create_dir_all(from.join(r"album\sub")).unwrap();
        std::fs::write(from.join(r"album\sub\a"), "the only one").unwrap();
        std::fs::create_dir(to.join("album")).unwrap();
        let link = to.join(r"album\sub");
        make_junction(&link, &from.join(r"album\sub")).unwrap();
        let view = answered(JobKind::Move, &[&from.join("album")], &to, answer);
        assert_eq!(std::fs::read(from.join(r"album\sub\a")).unwrap(), b"the only one");
        assert_eq!(names_in(&link), ["a"], "{answer:?}");
        assert_eq!(view.errors.len(), 1, "{:?}", view.errors);
        std::fs::remove_dir(&link).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A job cancelled as it lists its items has Windows do nothing either.
#[test]
fn a_job_cancelled_as_it_lists_does_nothing() {
    let (dir, from, to) = from_and_to("cancelled-listing");
    std::fs::create_dir(from.join("a")).unwrap();
    make_junction(&from.join("link"), &from.join("a")).unwrap();
    let job = job_on(JobKind::Copy, &[&from], &to);
    job.view().taken_over = true;
    job.steer(|control| control.cancelled = true);
    assert!(plan(&job, &job.sources, &to, &mut Vec::new()).is_none());
    run(&job);
    assert_eq!(job.view().state, JobState::Cancelled);
    assert_eq!(names_in(&to), [""; 0]);
    std::fs::remove_dir(from.join("link")).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A paused job says so while it lists, and goes on listing.
#[test]
fn a_job_paused_as_it_lists_waits() {
    let (dir, from, to) = from_and_to("paused-listing");
    std::fs::write(from.join("a"), "a").unwrap();
    let job = Arc::new(job_on(JobKind::Copy, &[&from], &to));
    job.set(|view| view.state = JobState::Planning);
    job.steer(|control| control.paused = true);
    let listed = waiting(&job, |job| {
        plan(job, &job.sources, &job.dest, &mut Vec::new()).map(|plan| plan.steps.len())
    });
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(job.view().state, JobState::Paused);
    assert!(listed.try_recv().is_err());
    job.steer(|control| control.paused = false);
    assert_eq!(listed.recv_timeout(Duration::from_secs(5)), Ok(Some(1)));
    assert_eq!(job.view().state, JobState::Planning);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Nothing is made before every name is answered.
#[test]
fn a_job_cancelled_at_a_question_leaves_no_folders() {
    let (dir, from, to) = from_and_to("cancelled-asking");
    for folder in ["new", "there"] {
        std::fs::create_dir(from.join(folder)).unwrap();
        std::fs::write(from.join(folder).join("a"), "a").unwrap();
    }
    std::fs::create_dir(to.join("there")).unwrap();
    std::fs::write(to.join(r"there\a"), "old").unwrap();
    let job = Arc::new(job_on(JobKind::Copy, &[&from.join("new"), &from.join("there")], &to));
    let ended = waiting(&job, run);
    while job.view().state != JobState::Asking {
        std::thread::sleep(SETTLE);
    }
    job.steer(|control| control.cancelled = true);
    ended.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(names_in(&to), ["there"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Of two folders of one name, Undo takes back file by file: neither gets what came with the other.
#[test]
fn undo_keeps_two_folders_of_one_name_apart() {
    let (dir, from, to) = from_and_to("one-folder");
    for folder in ["first", "second"] {
        std::fs::create_dir_all(from.join(folder).join("dcim")).unwrap();
        std::fs::write(from.join(folder).join("dcim").join(folder), folder).unwrap();
    }
    let sources = ["first", "second"].map(|folder| from.join(folder).join("dcim"));
    let view = answered(
        JobKind::Copy,
        &sources.each_ref().map(PathBuf::as_path),
        &to,
        Answer::Skip,
    );
    let expected = ["first", "second"].map(|name| Made {
        from: into_text(from.join(name).join("dcim").join(name)),
        to: into_text(to.join("dcim").join(name)),
    });
    assert_eq!(view.made, expected);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A move whose folder couldn't be made leaves the folder where it was, though it is empty.
#[test]
fn an_empty_folder_that_couldnt_go_stays() {
    let (dir, from, to) = from_and_to("empty-stays");
    std::fs::create_dir_all(from.join(r"folder\empty")).unwrap();
    std::fs::create_dir(to.join("folder")).unwrap();
    // A file where the folder belongs.
    std::fs::write(to.join(r"folder\empty"), "in the way").unwrap();
    let view = answered(JobKind::Move, &[&from.join("folder")], &to, Answer::Replace);
    assert_eq!(view.errors.len(), 1);
    assert!(from.join(r"folder\empty").is_dir());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A move that is stopped has taken nothing away.
#[test]
fn a_move_stopped_halfway_leaves_every_original() {
    let (dir, from, to) = from_and_to("stopped-move");
    std::fs::create_dir(to.join("folder")).unwrap();
    let folder = from.join("folder");
    std::fs::create_dir(&folder).unwrap();
    for name in 0..200 {
        std::fs::write(folder.join(name.to_string()), "x").unwrap();
    }
    let job = Arc::new(job_on(JobKind::Move, &[&folder], &to));
    let ended = waiting(&job, run);
    while names_in(&to.join("folder")).is_empty() {
        std::thread::yield_now();
    }
    job.steer(|control| control.cancelled = true);
    ended.recv_timeout(Duration::from_secs(5)).unwrap();
    // It may have been done before it heard.
    if job.view().state == JobState::Cancelled {
        assert_eq!(names_in(&folder).len(), 200);
        assert_eq!(job.view().made, []);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A big file has its name only once it is whole, so that one cut off by a crash is never taken for a newer one.
#[test]
fn a_big_file_gets_its_name_once_it_is_whole() {
    let (dir, from, to) = from_and_to("whole");
    let big = from.join("big");
    std::fs::write(&big, vec![7; usize_from_u64(SMALL_FILE) * 64]).unwrap();
    let job = Arc::new(job_on(JobKind::Copy, &[&big], &to));
    let ended = waiting(&job, run);
    let mut seen = HashSet::new();
    while ended.try_recv().is_err() {
        for name in names_in(&to) {
            // The name itself comes with the whole file.
            if name == "big" {
                assert_eq!(std::fs::read(to.join("big")).unwrap().last(), Some(&7));
            }
            seen.insert(name);
        }
    }
    assert!(seen.iter().any(|name| name.ends_with(".copying")), "{seen:?}");
    assert_eq!(names_in(&to), ["big"]);
    assert_eq!(job.view().made.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a job leaves out needs no room, and a file replaced gives its own back.
#[test]
fn only_what_is_copied_needs_room() {
    let (dir, from, to) = from_and_to("room");
    // As big as no drive: a sparse file takes no room itself.
    let huge = from.join("huge");
    std::fs::File::create(&huge).unwrap();
    let sparse = std::process::Command::new("fsutil")
        .args(["sparse", "setflag"])
        .arg(&huge)
        .output()
        .is_ok_and(|out| out.status.success());
    assert!(sparse);
    std::fs::File::options()
        .write(true)
        .open(&huge)
        .unwrap()
        .set_len(15 << 40)
        .unwrap();
    std::fs::write(to.join("huge"), "there").unwrap();
    std::fs::write(from.join("small"), "small").unwrap();
    let sources = [huge, from.join("small")];
    let sources = sources.each_ref().map(PathBuf::as_path);
    let view = answered(JobKind::Copy, &sources, &to, Answer::Skip);
    assert_eq!((view.state, &view.errors[..]), (JobState::Done, &[][..]));
    assert_eq!(names_in(&to), ["huge", "small"]);
    let view = answered(JobKind::Copy, &sources, &to, Answer::Replace);
    assert_eq!((view.state, view.errors.len()), (JobState::Failed, 1));
    assert_eq!(std::fs::read(to.join("huge")).unwrap(), b"there");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A folder where a file is to go, and a file where a folder is: neither is written over.
#[test]
fn a_file_and_a_folder_of_one_name_stay() {
    let (dir, from, to) = from_and_to("kinds");
    std::fs::write(from.join("a"), "file").unwrap();
    std::fs::create_dir(to.join("a")).unwrap();
    std::fs::write(to.join(r"a\inside"), "inside").unwrap();
    std::fs::create_dir(from.join("b")).unwrap();
    std::fs::write(from.join(r"b\inside"), "inside").unwrap();
    std::fs::write(to.join("b"), "file").unwrap();
    let view = answered(JobKind::Move, &[&from.join("a"), &from.join("b")], &to, Answer::Replace);
    assert!(view.errors.len() >= 2, "{:?}", view.errors);
    assert_eq!(names_in(&from), ["a", "b"]);
    assert_eq!(std::fs::read(from.join(r"b\inside")).unwrap(), b"inside");
    assert_eq!(std::fs::read(to.join(r"a\inside")).unwrap(), b"inside");
    assert_eq!(std::fs::read(to.join("b")).unwrap(), b"file");
    assert_eq!(names_in(&to), ["a", "b"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Windows tries what can be tried: a folder that couldn't be made goes whole, and what can't be tried stays on the
/// list with what the retry isn't for.
#[test]
fn a_second_try_does_what_it_can_and_keeps_the_rest_on_the_list() {
    use std::os::windows::fs::OpenOptionsExt;
    for kind in [JobKind::Copy, JobKind::Move] {
        let (dir, from, to) = from_and_to("second-try");
        let folder = from.join("folder");
        std::fs::create_dir_all(folder.join(r"locked\deep")).unwrap();
        for name in [r"locked\a", r"locked\deep\b", "in use", "goes"] {
            std::fs::write(folder.join(name), name).unwrap();
        }
        std::fs::create_dir(to.join("folder")).unwrap();
        // No folder can be made there.
        icacls(&to.join("folder"), &["/deny", "*S-1-1-0:(AD)"]);
        let held = ["in use", "goes"].map(|name| {
            let open = std::fs::File::options()
                .read(true)
                .share_mode(0)
                .open(folder.join(name));
            open.unwrap()
        });
        let job = job_on(kind, &[&folder], &to);
        run(&job);
        drop(held);
        assert!(job.view().again >= 4, "{:?}", job.view().errors);
        icacls(&to.join("folder"), &["/remove:d", "*S-1-1-0"]);
        std::fs::remove_file(folder.join("goes")).unwrap();
        let kept = Failure::not_done("elsewhere".into(), "nothing to try".into());
        job.set(|view| view.errors.push(kept.clone()));
        by_windows::start_again(&job);
        assert_eq!(job.view().errors, std::slice::from_ref(&kept));
        run(&job);
        let view = job.view().clone();
        let left: Vec<&str> = view.errors.iter().map(|failure| failure.path.as_str()).collect();
        assert_eq!(
            left,
            ["elsewhere", &into_text(folder.join("goes"))],
            "{:?}",
            view.errors
        );
        assert_eq!((view.state, view.again), (JobState::Done, 1));
        for name in [r"locked\a", r"locked\deep\b", "in use"] {
            let there = std::fs::read_to_string(to.join("folder").join(name));
            assert_eq!(there.unwrap(), name, "{kind:?}");
        }
        assert_eq!(folder.join("locked").exists(), kind == JobKind::Copy);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// The copy is made under a name that fits, whatever the name it is for.
#[test]
fn a_copy_beside_a_file_of_a_long_or_strange_name_has_a_name_that_fits() {
    use std::os::windows::ffi::OsStringExt;
    let (dir, _, to) = from_and_to("long-name");
    let strange = std::ffi::OsString::from_wide(&[0xD800, u16::from(b'a')]);
    // Some file systems count bytes, and an umlaut has two.
    for name in ["x".repeat(255).into(), "\u{e4}".repeat(127).into(), strange] {
        let beside = place::Beside::of(&to.join(name));
        std::fs::write(beside.path(), "x").unwrap();
        assert!(into_text(beside.path().file_name().unwrap()).len() <= 255);
        drop(beside);
    }
    assert_eq!(names_in(&to), [""; 0]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Waits until the job is at `state`.
fn wait_for_state(job: &Job, state: JobState) {
    let start = Instant::now();
    while job.view().state != state {
        assert!(start.elapsed() < Duration::from_secs(10), "{:?}", job.view());
        std::thread::sleep(SETTLE);
    }
}

/// Three jobs on one drive, in the queue itself: the next starts once the one before has ended, and one cancelled as it
/// waits holds nobody up.
#[test]
fn a_job_starts_once_its_drive_is_free() {
    const DRIVE: &str = "a drive of this test";
    let (dir, from, to) = from_and_to("in-turn");
    std::fs::write(from.join("a"), "new").unwrap();
    std::fs::write(to.join("a"), "old").unwrap();
    let ids = [90_001, 90_002, 90_003];
    let jobs = ids.map(|id| {
        let into = to.join(id.to_string());
        std::fs::create_dir(&into).unwrap();
        let mut job = job_on(
            JobKind::Copy,
            &[&from.join("a")],
            if id == ids[0] { &to } else { &into },
        );
        job.view().id = id;
        job.view().taken_over = true;
        job.drives = vec![Drive {
            id: DRIVE.into(),
            at_once: 1,
        }];
        Arc::new(job)
    });
    {
        let mut queue = queue();
        queue.waiting.extend(ids);
        queue.jobs.extend(jobs.iter().cloned());
    }
    start_ready();
    let listed = |id: u64| queue_jobs().iter().any(|job| job.id == id);
    wait_for_state(&jobs[0], JobState::Asking);
    assert_eq!(jobs[1].view().state, JobState::Waiting);
    queue_cancel(ids[1]).unwrap();
    assert!(!listed(ids[1]), "nobody needs to see it any more");
    assert_eq!(jobs[2].view().state, JobState::Waiting);
    queue_answer(ids[0], "replace", false).unwrap();
    for job in [&jobs[0], &jobs[2]] {
        wait_for_state(job, JobState::Done);
    }
    assert_eq!(std::fs::read(to.join("a")).unwrap(), b"new");
    assert_eq!(names_in(&to.join(ids[1].to_string())), [""; 0]);
    assert_eq!(names_in(&to.join(ids[2].to_string())), ["a"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Cancelled while the last folder is listed, a job doesn't go on either.
#[test]
fn a_job_cancelled_in_its_last_folder_does_nothing() {
    let (dir, from, to) = from_and_to("cancelled-last");
    // The listing cancels the job when it comes to this name (plan.rs).
    std::fs::write(from.join("glint-test-cancel-on-purpose.bin"), "a").unwrap();
    make_junction(&from.join("link"), &to).unwrap();
    let job = job_on(JobKind::Copy, &[&from], &to);
    job.view().taken_over = true;
    run(&job);
    assert_eq!(job.view().state, JobState::Cancelled);
    assert_eq!(names_in(&to), [""; 0]);
    std::fs::remove_dir(from.join("link")).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A second try that is cancelled before it began leaves the list as it was.
#[test]
fn a_second_try_cancelled_as_it_waits_keeps_the_list() {
    let id = 90_010;
    let mut job = job_on(JobKind::Copy, &[], Path::new("X:\\to"));
    job.drives = vec![Drive {
        id: "a busy drive of this test".into(),
        at_once: 1,
    }];
    let job = Arc::new(job);
    let busy = {
        let mut busy = quiet();
        busy.drives.clone_from(&job.drives);
        Arc::new(busy)
    };
    job.failed(Path::new(r"X:\a"), Path::new(r"X:\to\a"), "in use".into());
    job.set(|view| {
        view.id = id;
        view.taken_over = true;
        view.state = JobState::Done;
    });
    let failed = job.view().errors.clone();
    {
        let mut queue = queue();
        queue.jobs.push(Arc::clone(&job));
        queue.running.push(Arc::clone(&busy));
    }
    for _ in 0..2 {
        queue_retry(id).unwrap();
        let view = job.view().clone();
        assert_eq!((view.state, view.errors.len()), (JobState::Waiting, 0));
        queue_cancel(id).unwrap();
        let view = job.view().clone();
        assert_eq!(
            (view.state, view.again, &view.errors),
            (JobState::Cancelled, 1, &failed)
        );
        assert!(queue_jobs().iter().any(|job| job.id == id));
    }
    // Nor is it lost when the cancel comes as the try begins.
    by_windows::start_again(&job);
    job.steer(|control| control.cancelled = true);
    run(&job);
    let view = job.view().clone();
    assert_eq!((view.again, &view.errors), (1, &failed));
    let mut queue = queue();
    queue.jobs.retain(|other| !Arc::ptr_eq(other, &job));
    queue.running.retain(|other| !Arc::ptr_eq(other, &busy));
    drop(queue);
}

/// Undo of a move puts a file back though its folder went with the move.
#[test]
fn undo_makes_the_folder_that_went_with_a_move() {
    let (dir, from, to) = from_and_to("undo-folder");
    std::fs::write(to.join("a"), "a").unwrap();
    let folder = from.join(r"dcim\2026");
    let back = crate::shell::Back {
        path: to.join("a"),
        folder: folder.clone(),
        name: "a".into(),
    };
    let op = crate::shell::FileOp::MoveBack { items: vec![back] };
    crate::shell::transfer(0, op, crate::shell::Mover::Windows).unwrap();
    assert_eq!(std::fs::read(folder.join("a")).unwrap(), b"a");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A program that looks at a new file for a moment, as virus scanners do, doesn't cost the copy.
#[test]
fn a_copy_waits_for_a_program_that_looks_at_it() {
    use std::os::windows::fs::OpenOptionsExt;
    let (dir, _, to) = from_and_to("looked-at");
    std::fs::write(to.join("old"), "old").unwrap();
    for name in ["new", "old", "given up"] {
        let beside = place::Beside::of(&to.join(name));
        std::fs::write(beside.path(), "x").unwrap();
        // Read and write may be shared, a rename not.
        let look = std::fs::File::options().read(true).share_mode(3).open(beside.path());
        let look = look.unwrap();
        let program = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(look);
        });
        match name {
            "new" => beside.settle(&to.join(name)).unwrap(),
            "old" => beside.replace(&to.join(name)).unwrap(),
            _ => drop(beside),
        }
        program.join().unwrap();
    }
    assert_eq!(names_in(&to), ["new", "old"]);
    assert_eq!(std::fs::read(to.join("old")).unwrap(), b"x");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The empty folders of an item that is its own copy stay.
#[test]
fn an_item_is_not_emptied_as_its_own_original() {
    let (dir, from, _) = from_and_to("own-original");
    std::fs::create_dir(from.join("empty")).unwrap();
    let link = another_path(&from);
    run::remove_empty(&link.join("empty"), &from.join("empty"));
    run::remove_empty(&from, &from);
    assert!(from.join("empty").is_dir());
    std::fs::remove_dir(link).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

/// What lies in a folder that is tried again goes with it, not once more by itself.
#[test]
fn a_second_try_takes_nothing_twice() {
    let (dir, from, to) = from_and_to("twice");
    std::fs::create_dir(from.join("sub")).unwrap();
    std::fs::write(from.join(r"sub\a"), "a").unwrap();
    // Made by hand since the first try.
    std::fs::create_dir(to.join("sub")).unwrap();
    let again = |name: &str| Again {
        from: from.join(name),
        to: to.join(name),
        failure: Failure::not_done(name.into(), "why".into()),
    };
    let (tries, lost) = by_windows::tries(vec![again(r"sub\a"), again("sub")], &to);
    assert_eq!((tries.len(), lost.len()), (1, 0));
    assert_eq!(tries[0].0.path, from.join("sub"));
    assert_eq!(tries[0].1.len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}
