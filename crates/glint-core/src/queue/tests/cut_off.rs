//! Jobs that go on and find something else than they left: a copy that isn't whole, a file somebody changed or put there,
//! another drive. And jobs that are cut off more than once.

use super::super::log::{ENDING, Line, Log};
use super::super::resume::{give_up, log_in, wait_on};
use super::resumed::{across_drives, album, all_copied, cut_off, done_line, go_on, logged, logs, tree};
use super::*;

/// Waits until `job` is at `state`.
fn wait_for(job: &Job, state: JobState) {
    let until = Instant::now() + IN_TIME;
    while job.view().state != state {
        assert!(Instant::now() < until, "{:?}", job.view());
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Runs `job` until it asks about a name, and cuts it off there: with the log of that moment.
fn cut_off_asking(dir: &Path, job: Job, answers: &[Answer]) {
    let job = Arc::new(job);
    let running = Arc::clone(&job);
    let end = std::thread::spawn(move || run(&running));
    for answer in answers {
        wait_for(&job, JobState::Asking);
        job.set(|v| v.state = JobState::Copying);
        job.steer(|control| control.answer = Some(*answer));
    }
    wait_for(&job, JobState::Asking);
    let said = std::fs::read(&logs(dir)[0]).unwrap();
    job.steer(|control| control.cancelled = true);
    end.join().unwrap();
    drop(job);
    assert_eq!(logs(dir).len(), 0);
    std::fs::write(dir.join("logs").join(format!("2.{ENDING}")), said).unwrap();
}

/// The date of the file at `path`, kept through what `change` does to it.
fn with_its_date(path: &Path, change: impl FnOnce()) {
    let when = std::fs::metadata(path).unwrap().modified().unwrap();
    change();
    std::fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(when)
        .unwrap();
}

/// Has the file at `path` hold zeros, as after a power cut, with its size and date.
fn zero(path: &Path) {
    let size = usize_from_u64(std::fs::metadata(path).unwrap().len());
    with_its_date(path, || std::fs::write(path, vec![0; size]).unwrap());
}

/// The line that `from` is being copied to `to`.
fn begin(from: &Path, to: &Path) -> Line {
    Line::Begin {
        from: from.into(),
        to: to.into(),
        beside: None,
        at: now_ms(),
    }
}

/// A job on the file `f`, which holds "the original", cut off after `lines` were said: its folder, the file, and where it
/// goes.
fn one_file(test: &str, kind: JobKind, lines: impl FnOnce(&Path, &Path) -> Vec<Line>) -> (PathBuf, PathBuf, PathBuf) {
    let (dir, from, to) = from_and_to(test);
    let (source, there) = (from.join("f"), to.join("f"));
    std::fs::write(&source, "the original").unwrap();
    let job = logged(&dir, kind, &[&source], &to);
    job.say(&[Line::Settled { files: 1, bytes: 12 }]);
    job.say(&lines(&source, &there));
    (dir, source, there)
}

const SKIP_ALL: &str = "skip";

/// A move whose copy Windows lost some of deletes no original for it: not when Windows ran on (the drive may have been
/// pulled out), and not when it is cut off again before the copy is made anew.
#[test]
fn a_move_compares_each_time_it_goes_on() {
    let (dir, source, to) = all_copied("doubt-stays", JobKind::Move, &[]);
    zero(&to.join("a"));
    // Something to ask about holds it up.
    std::fs::write(source.join("new"), "came later").unwrap();
    std::fs::write(to.join("new"), "somebody's").unwrap();
    for _ in 0..2 {
        cut_off_asking(&dir, cut_off(&dir), &[]);
        assert_eq!(std::fs::read(source.join("a")).unwrap(), b"this is a");
    }
    std::fs::remove_file(to.join("new")).unwrap();
    let view = go_on(&dir);
    assert_eq!((view.state, &view.errors[..]), (JobState::Done, &[][..]));
    assert_eq!(std::fs::read(to.join("a")).unwrap(), b"this is a");
    assert!(!source.exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A copy that can't be read isn't believed the next time either.
#[test]
fn a_copy_that_couldnt_be_compared_is_doubted_still() {
    let (dir, source, to) = all_copied("doubt-unread", JobKind::Move, &[]);
    zero(&to.join("a"));
    std::fs::write(source.join("new"), "came later").unwrap();
    std::fs::write(to.join("new"), "somebody's").unwrap();
    {
        use std::os::windows::fs::OpenOptionsExt;
        let _held = std::fs::File::options()
            .read(true)
            .share_mode(0)
            .open(to.join("a"))
            .unwrap();
        cut_off_asking(&dir, cut_off(&dir), &[]);
    }
    std::fs::remove_file(to.join("new")).unwrap();
    let view = go_on(&dir);
    assert_eq!(view.errors, []);
    assert_eq!(std::fs::read(to.join("a")).unwrap(), b"this is a");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A copy that took the place of a file may have been that file itself, seen through another share. A move that couldn't
/// say what the original was then keeps it, however often it is cut off.
#[test]
fn an_original_whose_copy_took_a_place_stays_when_nobody_can_tell_them_apart() {
    let (dir, from, to) = from_and_to("found-whole");
    let sources = ["a", "b"].map(|name| from.join(name));
    for source in &sources {
        std::fs::write(source, "the original").unwrap();
    }
    let job = logged(&dir, JobKind::Move, &sources.each_ref().map(PathBuf::as_path), &to);
    job.say(&[
        Line::Named {
            from: (&sources[0]).into(),
            to: Some((&to.join("a")).into()),
            replaces: Some((3, 5)),
        },
        Line::Settled { files: 2, bytes: 24 },
        begin(&sources[0], &to.join("a")),
    ]);
    drop(job);
    std::fs::copy(&sources[0], to.join("a")).unwrap();
    std::fs::write(to.join("b"), "somebody's").unwrap();
    cut_off_asking(&dir, cut_off(&dir), &[]);
    // What it found whole is written down now.
    let (log, before) = Log::take(&logs(&dir)[0]).unwrap();
    let copied = &before.done[&sources[0]];
    assert!(copied.replaced && copied.number.is_none());
    drop(log);
    std::fs::remove_file(to.join("b")).unwrap();
    let view = go_on(&dir);
    assert_eq!(view.errors.len(), 1, "{:?}", view.errors);
    assert_eq!(names_in(&from), ["a"]);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// What was half-copied is made anew without a question and whatever was answered before, also when the log had no time to
/// name it.
#[test]
fn half_a_file_is_never_taken_for_somebodys() {
    for (number, half) in [&b"the ori"[..], b"the ori\0\0\0\0\0", b"\0\0\0\0\0\0\0\0\0\0\0\0", b""]
        .into_iter()
        .enumerate()
    {
        for named in [true, false] {
            for kind in [JobKind::Copy, JobKind::Move] {
                let (dir, source, there) = one_file(&format!("half-{number}"), kind, |from, to| {
                    let mut lines = vec![Line::Always {
                        answer: SKIP_ALL.into(),
                    }];
                    lines.extend(named.then(|| begin(from, to)));
                    lines
                });
                std::fs::write(&there, half).unwrap();
                let view = go_on(&dir);
                assert_eq!((view.state, &view.errors[..]), (JobState::Done, &[][..]));
                assert_eq!(std::fs::read(&there).unwrap(), b"the original");
                assert_eq!(source.exists(), kind == JobKind::Copy);
                std::fs::remove_dir_all(&dir).unwrap();
            }
        }
    }
}

/// A file that isn't the job's own is asked about, also when the answer for the rest was to replace all.
#[test]
fn a_file_there_that_isnt_the_jobs_is_asked_about() {
    for named in [true, false] {
        let (dir, source, there) = one_file("asked", JobKind::Move, |from, to| {
            let mut lines = vec![Line::Always {
                answer: "replace".into(),
            }];
            lines.extend(named.then(|| begin(from, to)));
            lines
        });
        // Somebody went on with the copy.
        std::fs::write(&there, "the original, and more").unwrap();
        cut_off_asking(&dir, cut_off(&dir), &[]);
        assert_eq!(std::fs::read(&there).unwrap(), b"the original, and more");
        assert!(source.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// The answer to replace a file is for the file that was there, not for one that somebody changed since.
#[test]
fn a_file_changed_since_the_answer_is_asked_about_again() {
    for changed in [false, true] {
        let (dir, from, to) = from_and_to("answer-old");
        let (source, there) = (from.join("f"), to.join("f"));
        std::fs::write(&source, "the original").unwrap();
        std::fs::write(&there, "old").unwrap();
        let job = logged(&dir, JobKind::Copy, &[&source], &to);
        job.say(&[
            Line::Named {
                from: (&source).into(),
                to: Some((&there).into()),
                replaces: run::version(&there),
            },
            Line::Settled { files: 1, bytes: 12 },
        ]);
        drop(job);
        if changed {
            std::fs::write(&there, "old, but better").unwrap();
            cut_off_asking(&dir, cut_off(&dir), &[]);
            assert_eq!(std::fs::read(&there).unwrap(), b"old, but better");
        } else {
            assert_eq!(go_on(&dir).errors, []);
            assert_eq!(std::fs::read(&there).unwrap(), b"the original");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// Each answer is written down as it is given.
#[test]
fn an_answer_is_known_though_the_job_was_cut_off_at_the_next_question() {
    let (dir, from, to) = from_and_to("answered");
    let sources = ["a", "b", "c", "d"].map(|name| from.join(name));
    for source in &sources {
        std::fs::write(source, "new").unwrap();
        std::fs::write(to.join(source.file_name().unwrap()), "old").unwrap();
    }
    let job = logged(&dir, JobKind::Copy, &sources.each_ref().map(PathBuf::as_path), &to);
    cut_off_asking(&dir, job, &[Answer::Replace, Answer::Skip, Answer::Both]);
    std::fs::remove_file(to.join("d")).unwrap();
    assert_eq!(go_on(&dir).errors, []);
    let there: Vec<(String, Vec<u8>)> = tree(&to).into_iter().collect();
    let expected = [("a", "new"), ("b", "old"), ("c", "old"), ("c (2)", "new"), ("d", "new")];
    assert_eq!(
        there,
        expected.map(|(name, text)| (name.to_string(), text.as_bytes().to_vec()))
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// After a power cut a copy may have another size or date than it was given. It isn't somebody's then.
#[test]
fn a_copy_cut_short_by_a_power_cut_is_made_anew() {
    let restarted = [Line::Runs { boot: 5, at: now_ms() }];
    let (dir, _source, to) = all_copied("cut-short", JobKind::Copy, &restarted);
    std::fs::write(to.join("a"), "").unwrap();
    std::fs::write(to.join("b"), "this").unwrap();
    // This one somebody did change.
    std::fs::write(to.join("c"), "mine now").unwrap();
    let view = go_on(&dir);
    assert_eq!(view.errors.len(), 1, "{:?}", view.errors);
    let there = tree(&to);
    assert_eq!(
        (&there["a"][..], &there["b"][..]),
        (&b"this is a"[..], &b"this is b"[..])
    );
    assert_eq!(there["c"], b"mine now");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Giving a job up deletes only what its originals still have, and only where the job copied to.
#[test]
fn giving_a_job_up_deletes_nothing_that_is_nowhere_else() {
    let start = |test: &str| one_file(test, JobKind::Copy, |from, to| vec![begin(from, to)]);
    // Somebody went on with it.
    let (dir, _, there) = start("discard-edited");
    std::fs::write(&there, "the orig, edited").unwrap();
    give_up(&cut_off(&dir));
    assert!(there.exists());
    std::fs::remove_dir_all(&dir).unwrap();

    // It is whole, and with or without its original it stays.
    for original_goes in [false, true] {
        let (dir, source, there) = start("discard-whole");
        std::fs::copy(&source, &there).unwrap();
        if original_goes {
            std::fs::remove_file(&source).unwrap();
        }
        give_up(&cut_off(&dir));
        assert!(there.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // Under another name only what is named so, is in the folder, and has an original.
    let beside = |dir: &Path, source: &Path, there: &Path, name: &Path| {
        let (log, _) = Log::take(&logs(dir)[0]).unwrap();
        log.say(&[Line::Begin {
            from: source.into(),
            to: there.into(),
            beside: Some(name.into()),
            at: now_ms(),
        }]);
        drop(log);
        std::fs::write(name, "the").unwrap();
        give_up(&cut_off(dir));
        name.exists()
    };
    for (stays, name, original_goes) in [
        (false, r"to\f.1-1.copying", false),
        (true, r"to\f.1-1.copying", true),
        (true, r"to\f.txt", false),
        (true, r"from\f.1-1.copying", false),
    ] {
        let (dir, source, there) = start("discard-beside");
        if original_goes {
            std::fs::remove_file(&source).unwrap();
        }
        assert_eq!(beside(&dir, &source, &there, &dir.join(name)), stays, "{name}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// Has the log in `dir` say that its first place is on another volume: as if another drive had that letter.
fn on_another_volume(dir: &Path) -> (PathBuf, String) {
    let log = logs(dir)[0].clone();
    let text = std::fs::read_to_string(&log).unwrap();
    let serial = resume::volume_at(dir).unwrap().serial;
    let other = text.replacen(&format!(",{serial}]"), ",12345]", 1);
    assert_ne!(other, text);
    std::fs::write(&log, other).unwrap();
    (log, text)
}

/// Where another drive has the letter, nothing is copied and nothing is deleted. The job waits, and goes on once its own is
/// there.
#[test]
fn a_job_waits_for_its_own_drive() {
    let (dir, source, there) = one_file("other-drive", JobKind::Move, |from, to| vec![begin(from, to)]);
    std::fs::write(&there, "the").unwrap();
    let (log, text) = on_another_volume(&dir);
    let job = cut_off(&dir);
    run(&job);
    let view = job.view().clone();
    assert_eq!(view.state, JobState::Interrupted);
    assert!(view.trouble.is_some() && view.errors.is_empty() && !view.state.finished());
    assert!(job.before.lock().unwrap().is_some());
    drop(job);
    assert_eq!(std::fs::read(&there).unwrap(), b"the");
    std::fs::write(&log, text).unwrap();
    assert_eq!(go_on(&dir).errors, []);
    assert!(!source.exists());

    let (dir, _, there) = one_file("other-drive", JobKind::Copy, |from, to| vec![begin(from, to)]);
    std::fs::write(&there, "the").unwrap();
    on_another_volume(&dir);
    give_up(&cut_off(&dir));
    assert!(there.exists() && logs(&dir).is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A drive that is pulled out during a copy ends the copy no more than the end of GFiles does. What couldn't be copied for
/// another reason does.
#[test]
fn a_job_whose_drive_goes_as_it_runs_waits_for_it() {
    use std::os::windows::fs::OpenOptionsExt;
    for gone in [true, false] {
        let (dir, from, to) = from_and_to("drive-goes");
        let source = album(&from);
        let whole = tree(&source);
        let held = std::fs::File::options()
            .read(true)
            .share_mode(0)
            .open(source.join("b"))
            .unwrap();
        let mut job = logged(&dir, JobKind::Copy, &[&source], &to);
        let mut kept = None;
        if gone {
            job.log = None;
            kept = Some(on_another_volume(&dir));
            job.log = Some(Log::take(&logs(&dir)[0]).unwrap().0);
        }
        run(&job);
        let view = job.view().clone();
        drop((job, held));
        let Some((log, _)) = kept else {
            assert_eq!((view.state, view.errors.len()), (JobState::Done, 1));
            assert_eq!(logs(&dir).len(), 0);
            std::fs::remove_dir_all(&dir).unwrap();
            continue;
        };
        assert_eq!((view.state, view.errors.len()), (JobState::Interrupted, 0));
        assert!(view.trouble.is_some() && view.made.is_empty() && view.files_done < view.files);
        // The drive is back.
        let text = std::fs::read_to_string(&log).unwrap();
        // Nobody can say what is left there of the file that failed.
        assert!(
            text.contains(r#""is":"lost""#) && !text.contains(r#""is":"not""#),
            "{text}"
        );
        let serial = resume::volume_at(&from).unwrap().serial;
        std::fs::write(&log, text.replacen("12345", &serial.to_string(), 1)).unwrap();
        assert_eq!(go_on(&dir).errors, []);
        assert_eq!(tree(&to.join("album")), whole);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// What a drive kept of a file as it was pulled out is cleared once it is back, whether the job goes on or is given up.
#[test]
fn what_a_pulled_drive_kept_of_a_file_is_cleared() {
    use std::os::windows::fs::OpenOptionsExt;
    for goes_on in [true, false] {
        let (dir, from, to) = from_and_to("pulled");
        let source = from.join("big");
        std::fs::write(&source, vec![7; usize_from_u64(SMALL_FILE)]).unwrap();
        let held = std::fs::File::options().read(true).share_mode(0).open(&source).unwrap();
        let mut job = logged(&dir, JobKind::Copy, &[&source], &to);
        job.log = None;
        let (log, _) = on_another_volume(&dir);
        job.log = Some(Log::take(&log).unwrap().0);
        run(&job);
        assert_eq!(job.view().state, JobState::Interrupted);
        let begun = job.before.lock().unwrap().as_ref().unwrap().begun[&source].clone();
        drop((job, held));
        let rest = begun.beside.unwrap();
        std::fs::write(&rest, "777").unwrap();
        let serial = resume::volume_at(&from).unwrap().serial.to_string();
        let text = std::fs::read_to_string(&log).unwrap();
        std::fs::write(&log, text.replacen("12345", &serial, 1)).unwrap();
        if goes_on {
            assert_eq!(go_on(&dir).errors, []);
        } else {
            give_up(&cut_off(&dir));
        }
        assert!(!rest.exists());
        assert_eq!(to.join("big").exists(), goes_on);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// A cancel or a pause that comes as the job stops to wait isn't kept for the time it goes on.
#[test]
fn a_job_told_to_end_as_it_begins_to_wait_ends() {
    let (dir, _, there) = one_file("told-late", JobKind::Copy, |from, to| {
        vec![
            Line::Always {
                answer: SKIP_ALL.into(),
            },
            begin(from, to),
        ]
    });
    let job = cut_off(&dir);
    *job.always.lock().unwrap() = None;
    job.failed(&there, &there, "it failed".into());
    job.steer(|control| control.paused = true);
    assert!(wait_on(&job, "why".into()));
    assert_eq!(job.view().state, JobState::Interrupted);
    assert_eq!(*job.always.lock().unwrap(), Some(Answer::Skip));
    assert!(job.again().is_empty() && job.view().errors.is_empty());
    // It is told to go on, and does.
    let id = 90_020;
    job.view().id = id;
    let job = Arc::new(job);
    queue().jobs.push(Arc::clone(&job));
    crate::host::async_runtime::block_on(queue_continue(id)).unwrap();
    wait_for(&job, JobState::Done);
    queue().jobs.retain(|other| !Arc::ptr_eq(other, &job));
    assert!(there.exists());
    std::fs::remove_dir_all(&dir).unwrap();

    let (dir, _, _) = one_file("told-late", JobKind::Copy, |from, to| vec![begin(from, to)]);
    let job = cut_off(&dir);
    job.steer(|control| control.cancelled = true);
    assert!(wait_on(&job, "why".into()));
    assert_eq!(job.view().state, JobState::Cancelled);
    assert_eq!(logs(&dir).len(), 0);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Two folders of one name go into one. When a file of the second takes the place of a copy of the first, that made before
/// the job was cut off, the first one's original is all there is of it.
#[test]
fn an_original_stays_whose_copy_another_file_of_the_job_replaces() {
    let (dir, from, to) = from_and_to("displaced");
    let sources = ["1", "2"].map(|name| from.join(name).join("album"));
    for source in &sources {
        std::fs::create_dir_all(source).unwrap();
    }
    std::fs::write(sources[0].join("x"), "one").unwrap();
    across_drives(&to);
    let there = to.join("album").join("x");
    std::fs::copy(sources[0].join("x"), &there).unwrap();
    let job = logged(&dir, JobKind::Move, &sources.each_ref().map(PathBuf::as_path), &to);
    job.say(&[
        Line::Settled { files: 1, bytes: 3 },
        done_line(&sources[0].join("x"), &there),
    ]);
    drop(job);
    // It came since.
    std::fs::write(sources[1].join("x"), "two").unwrap();
    std::fs::write(sources[1].join("y"), "why").unwrap();
    std::fs::write(to.join("album").join("y"), "somebody's").unwrap();
    // Cut off once more after the answer.
    cut_off_asking(&dir, cut_off(&dir), &[Answer::Replace]);
    std::fs::remove_file(to.join("album").join("y")).unwrap();
    let job = Arc::new(cut_off(&dir));
    let running = Arc::clone(&job);
    let end = std::thread::spawn(move || run(&running));
    let until = Instant::now() + IN_TIME;
    while !end.is_finished() {
        assert!(Instant::now() < until);
        if job.view().state == JobState::Asking {
            job.set(|v| v.state = JobState::Copying);
            job.steer(|control| control.answer = Some(Answer::Replace));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    end.join().unwrap();
    assert_eq!(std::fs::read(&there).unwrap(), b"two");
    assert_eq!(std::fs::read(sources[0].join("x")).unwrap(), b"one");
    assert!(!sources[1].exists());
    assert_eq!(job.view().made.len(), 2, "{:?}", job.view().made);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Between a question and its copy a file may be changed. It stays then.
#[test]
fn a_file_changed_while_the_job_asks_isnt_replaced() {
    let (dir, from, to) = from_and_to("while-asking");
    let sources = ["a", "b"].map(|name| from.join(name));
    for source in &sources {
        std::fs::write(source, "the original").unwrap();
    }
    let job = logged(&dir, JobKind::Move, &sources.each_ref().map(PathBuf::as_path), &to);
    job.say(&[Line::Settled { files: 2, bytes: 24 }, begin(&sources[0], &to.join("a"))]);
    drop(job);
    std::fs::write(to.join("a"), "the").unwrap();
    std::fs::write(to.join("b"), "somebody's").unwrap();
    let job = Arc::new(cut_off(&dir));
    let running = Arc::clone(&job);
    let end = std::thread::spawn(move || run(&running));
    wait_for(&job, JobState::Asking);
    std::fs::write(to.join("a"), "the work of an hour").unwrap();
    job.steer(|control| control.answer = Some(Answer::Skip));
    end.join().unwrap();
    assert_eq!(std::fs::read(to.join("a")).unwrap(), b"the work of an hour");
    assert_eq!(job.view().errors.len(), 1);
    assert_eq!(names_in(&from), ["a", "b"]);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A file that is whole where the job never said that it copied anything may have been there before. Undo leaves it.
#[test]
fn undo_takes_back_only_what_the_job_says_it_made() {
    for begun in [true, false] {
        let (dir, source, there) = one_file("whose", JobKind::Copy, |from, to| {
            Vec::from_iter(begun.then(|| begin(from, to)))
        });
        std::fs::copy(&source, &there).unwrap();
        let view = go_on(&dir);
        assert_eq!((&view.errors[..], view.made.len()), (&[][..], usize::from(begun)));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// A copy that is whole but has no date yet isn't finished: it was cut off just before.
#[test]
fn a_copy_without_its_date_is_made_anew() {
    let (dir, source, there) = one_file("undated", JobKind::Copy, |from, to| vec![begin(from, to)]);
    change_date(&source, 1_000_000);
    std::fs::write(&there, "the original").unwrap();
    assert_eq!(go_on(&dir).errors, []);
    let date = |path: &Path| std::fs::metadata(path).unwrap().modified().unwrap();
    assert_eq!(date(&there), date(&source));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// In doubt the bytes decide, not size and date. Without a doubt what differs from how it was made is somebody's.
#[test]
fn what_a_copy_is_compared_for() {
    let restarted = [Line::Runs { boot: 5, at: now_ms() }];
    let (dir, _source, to) = all_copied("bytes", JobKind::Copy, &restarted);
    let copy = to.join("a");
    with_its_date(&copy, || std::fs::write(&copy, "that is a").unwrap());
    assert_eq!(go_on(&dir).errors, []);
    assert_eq!(std::fs::read(&copy).unwrap(), b"this is a");
    std::fs::remove_dir_all(&dir).unwrap();

    let (dir, _source, to) = all_copied("shortened", JobKind::Copy, &[]);
    std::fs::write(to.join("a"), "this").unwrap();
    assert_eq!(go_on(&dir).errors.len(), 1);
    assert_eq!(std::fs::read(to.join("a")).unwrap(), b"this");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// What was copied before is Undo's also when the job is cancelled as it lists its files.
#[test]
fn a_job_cancelled_while_it_lists_tells_what_it_had_copied() {
    // A move has its originals still, and nothing to take back.
    for (kind, made) in [(JobKind::Copy, 6), (JobKind::Move, 0)] {
        let (dir, source, _) = all_copied("cancel-list", kind, &[]);
        std::fs::write(source.join("glint-test-cancel-on-purpose.bin"), "").unwrap();
        let view = go_on(&dir);
        assert_eq!((view.state, view.made.len()), (JobState::Cancelled, made));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// A job that goes on and finds no room keeps what it knows. A new one fails, as nothing is lost with it.
#[test]
fn a_job_that_goes_on_waits_for_room() {
    let (dir, source, there) = one_file("no-room", JobKind::Copy, |_, _| Vec::new());
    let full = there.with_file_name("glint-test-full-on-purpose.bin");
    std::fs::write(&full, "").unwrap();
    let job = cut_off(&dir);
    run(&job);
    let view = job.view().clone();
    assert_eq!((view.state, view.errors.len()), (JobState::Interrupted, 0));
    assert!(view.trouble.is_some_and(|why| why.starts_with("Not enough space")));
    drop(job);
    let new = logged(&dir.join("new"), JobKind::Copy, &[&source], there.parent().unwrap());
    run(&new);
    assert_eq!(new.view().state, JobState::Failed);
    assert!(!there.exists() && logs(&dir.join("new")).is_empty());
    std::fs::remove_file(&full).unwrap();
    assert_eq!(go_on(&dir).errors, []);
    assert!(there.exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A job without a log can't wait.
#[test]
fn a_job_that_wrote_nothing_down_cant_go_on_later() {
    let job = quiet();
    assert!(!wait_on(&job, "why".into()));
    assert_eq!(job.view().state, JobState::Waiting);
}

#[test]
fn a_job_can_be_paused_and_cancelled_while_it_compares() {
    for cancels in [false, true] {
        let (dir, from, to) = from_and_to("pause");
        let source = album(&from);
        std::fs::write(source.join("glint-test-pause-on-purpose.bin"), "x").unwrap();
        across_drives(&to);
        let job = logged(&dir, JobKind::Copy, &[&source], &to);
        let copy = to.join("album").join("a");
        std::fs::copy(source.join("a"), &copy).unwrap();
        job.say(&[
            Line::Settled { files: 7, bytes: 9 },
            done_line(&source.join("a"), &copy),
        ]);
        drop(job);
        let job = Arc::new(cut_off(&dir));
        let running = Arc::clone(&job);
        let end = std::thread::spawn(move || run(&running));
        wait_for(&job, JobState::Paused);
        job.steer(|control| (control.paused, control.cancelled) = (false, cancels));
        end.join().unwrap();
        let view = job.view().clone();
        if cancels {
            // What it had copied before is Undo's all the same.
            assert_eq!((view.state, view.made.len()), (JobState::Cancelled, 1));
        } else {
            assert_eq!((view.state, view.made.len()), (JobState::Done, 7));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// A log tells files apart by where they come from, so none is there twice. And nothing is written down that is shown from
/// another computer or from a folder with a password.
#[test]
fn some_jobs_have_no_log() {
    let (dir, from, to) = from_and_to("no-log");
    let source = album(&from);
    let logs_in = |sources: &[&Path], dest: &Path| {
        let sources: Vec<PathBuf> = sources.iter().map(|source| source.to_path_buf()).collect();
        log_in(&dir.join("logs"), JobKind::Copy, (false, false), &sources, dest)
    };
    assert!(logs_in(&[&source, &from.join("album 2")], &to).is_some());
    let upper = PathBuf::from(into_text(&source).to_uppercase());
    assert!(logs_in(&[&source, &source.join(r"sub\d")], &to).is_none());
    assert!(logs_in(&[&source.join("a"), &source], &to).is_none());
    assert!(logs_in(&[&source, &upper], &to).is_none());

    let _alone = crate::fsx::SET_BY_TESTS.lock().unwrap_or_else(PoisonError::into_inner);
    let folder = [into_text(&source)];
    for set in [crate::fsx::set_locked_folders, crate::fsx::set_remote_folders] {
        set(&folder);
        assert!(logs_in(&[&source], &to).is_none());
        assert!(logs_in(&[&from.join("other")], &source.join("sub")).is_none());
        assert!(logs_in(&[&from.join("other")], &to).is_some());
        set(&[]);
        assert!(logs_in(&[&source], &to).is_some());
    }

    // A junction goes with a move, so it is no place that the job could be asked for later.
    let link = from.join("link");
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .args([&link, &to])
        .output()
        .unwrap();
    assert!(made.status.success());
    let log = logs_in(&[&link], &dir).unwrap();
    assert!(log.places().iter().all(|(place, _)| *place != link));
    drop(log);
    std::fs::remove_dir(&link).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The whole way, as the app goes it: found at the start, told to go on or given up, asked, and cancelled as it waits.
#[test]
fn the_queue_takes_up_what_was_cut_off() {
    use crate::host::async_runtime::block_on;
    let ask = |test: &str| {
        let (dir, source, there) = one_file(test, JobKind::Copy, |from, to| vec![begin(from, to)]);
        std::fs::write(&there, "somebody's").unwrap();
        (dir, source, there)
    };
    let restored = |dir: &Path| {
        let app = AppHandle::new(|_| {}, |task| task(), |_| {});
        block_on(queue_restore(app, dir.join("logs")));
        let to = into_text(dir.join("to"));
        let found: Vec<JobView> = queue_jobs().into_iter().filter(|job| job.dest == to).collect();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].state, JobState::Interrupted);
        job(found[0].id).unwrap()
    };
    let (dir, _, there) = ask("restored");
    let taken = restored(&dir);
    let id = taken.view().id;
    block_on(queue_continue(id)).unwrap();
    wait_for(&taken, JobState::Asking);
    // Once more does nothing, and what goes on can't be given up.
    block_on(queue_continue(id)).unwrap();
    block_on(queue_discard(id)).unwrap();
    assert_eq!(taken.view().state, JobState::Asking);
    queue_answer(id, SKIP_ALL, true).unwrap();
    wait_for(&taken, JobState::Done);
    assert_eq!(std::fs::read(&there).unwrap(), b"somebody's");
    assert_eq!(logs(&dir).len(), 0);
    std::fs::remove_dir_all(&dir).unwrap();

    let (dir, _, there) = ask("restored-discard");
    std::fs::write(&there, "the").unwrap();
    let given_up = restored(&dir).view().id;
    block_on(queue_discard(given_up)).unwrap();
    assert!(matches!(job(given_up), Err(Error::NoJob)));
    assert!(!there.exists() && logs(&dir).is_empty());
    std::fs::remove_dir_all(&dir).unwrap();

    // One that waits for its turn is cancelled with its log.
    let (dir, _, _) = ask("restored-cancel");
    let waits = restored(&dir);
    let id = waits.view().id;
    *waits.drives() = vec![Drive {
        id: "the drive of the restored job".into(),
        at_once: 1,
    }];
    waits.view().state = JobState::Waiting;
    // Something runs there, or the queue would start it for another test.
    let busy = Arc::new(quiet());
    busy.drives().clone_from(&waits.drives());
    {
        let mut queue = queue();
        queue.running.push(Arc::clone(&busy));
        queue.waiting.push_back(id);
    }
    queue_answer(id, "newer", true).unwrap();
    let said = std::fs::read_to_string(&logs(&dir)[0]).unwrap();
    assert!(said.contains(r#"{"is":"always","answer":"newer"}"#), "{said}");
    queue_cancel(id).unwrap();
    assert_eq!(waits.view().state, JobState::Cancelled);
    assert_eq!(logs(&dir).len(), 0);
    let mut queue = queue();
    queue.jobs.retain(|other| !Arc::ptr_eq(other, &waits));
    queue.running.retain(|other| !Arc::ptr_eq(other, &busy));
    drop(queue);
    std::fs::remove_dir_all(&dir).unwrap();
}
