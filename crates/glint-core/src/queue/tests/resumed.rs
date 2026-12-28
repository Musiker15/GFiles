//! Jobs that go on after they were cut off: at every point of their log, by a process that is killed, and after somebody
//! changed something meanwhile.

use super::super::log::{Before, ENDING, Line, Log};
use super::super::resume::{interrupted, log_in, same_places};
use super::*;
use std::collections::BTreeMap;

/// A job with a log in `dir`.
pub(super) fn logged(dir: &Path, kind: JobKind, sources: &[&Path], dest: &Path) -> Job {
    let mut job = job_on(kind, sources, dest);
    job.log = log_in(&dir.join("logs"), kind, (false, false), &job.sources, dest);
    assert!(job.log.is_some());
    job
}

/// The logs in `dir`.
pub(super) fn logs(dir: &Path) -> Vec<PathBuf> {
    let Ok(found) = std::fs::read_dir(dir.join("logs")) else {
        return Vec::new();
    };
    found
        .map(|found| found.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ending| ending == ENDING))
        .collect()
}

/// The job that was cut off with the one log in `dir`.
pub(super) fn cut_off(dir: &Path) -> Job {
    let (log, before) = Log::take(&logs(dir)[0]).unwrap();
    interrupted(log, before)
}

/// Goes on with the job in `dir`: how it ended. A question about a name that is taken fails the test.
pub(super) fn go_on(dir: &Path) -> JobView {
    let job = Arc::new(cut_off(dir));
    let running = Arc::clone(&job);
    let end = std::thread::spawn(move || run(&running));
    while !end.is_finished() {
        let view = job.view().clone();
        assert_ne!(view.state, JobState::Asking, "{:?}", view.conflict);
        std::thread::sleep(Duration::from_millis(1));
    }
    end.join().unwrap();
    assert!(logs(dir).is_empty(), "the job has ended, and so has its log");
    job.view().clone()
}

/// The files below `folder` with what is in them, by their paths there.
pub(super) fn tree(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut all = BTreeMap::new();
    let mut left = vec![folder.to_path_buf()];
    while let Some(dir) = left.pop() {
        for found in std::fs::read_dir(&dir).unwrap() {
            let path = found.unwrap().path();
            if path.is_dir() {
                left.push(path);
            } else {
                all.insert(
                    into_text(path.strip_prefix(folder).unwrap()),
                    std::fs::read(&path).unwrap(),
                );
            }
        }
    }
    all
}

/// A folder `album` in `from` with some small files and a big one.
pub(super) fn album(from: &Path) -> PathBuf {
    let album = from.join("album");
    std::fs::create_dir_all(album.join("sub")).unwrap();
    for name in ["a", "b", "c", r"sub\d"] {
        std::fs::write(album.join(name), format!("this is {name}")).unwrap();
    }
    let big = usize_from_u64(SMALL_FILE);
    std::fs::write(album.join("big"), vec![7; big]).unwrap();
    std::fs::write(album.join("bigger"), vec![8; big + 5]).unwrap();
    album
}

/// Has a move treat the items of one drive as if they were on two: a file is copied, and its original deleted.
pub(super) fn across_drives(to: &Path) {
    // A name that is taken isn't renamed over, so the folder there makes the job copy.
    std::fs::create_dir_all(to.join("album")).unwrap();
}

/// What there is of a job at each line of its log: a copy that runs to its end is made to stop at each of them by going
/// back to it.
fn lines_of(dir: &Path, job: &Job) -> Vec<u8> {
    let kept = dir.join("kept");
    let log = logs(dir)[0].clone();
    // The log is deleted when the job ends, but a second name of the file stays.
    std::fs::hard_link(&log, &kept).unwrap();
    run(job);
    std::fs::read(&kept).unwrap()
}

/// However few lines of its log are there, a job that goes on makes everything there is to make, loses nothing, and asks
/// nothing that it knows.
#[test]
fn a_job_goes_on_from_every_line_of_its_log() {
    for kind in [JobKind::Copy, JobKind::Move] {
        let (dir, from, to) = from_and_to("every-line");
        let source = album(&from);
        across_drives(&to);
        let whole = tree(&source);
        let job = logged(&dir, kind, &[&source], &to);
        let bytes = lines_of(&dir, &job);
        assert_eq!(tree(&to.join("album")), whole);
        let lines: Vec<&[u8]> = bytes.split_inclusive(|&byte| byte == b'\n').collect();
        let settled = lines
            .iter()
            .position(|line| line.starts_with(b"{\"is\":\"settled\""))
            .unwrap();
        assert!(lines.len() > settled + 8, "{}", lines.len());
        let removes = lines.iter().any(|line| line.starts_with(b"{\"is\":\"removing\""));
        assert_eq!(removes, kind == JobKind::Move);
        for count in settled + 1..=lines.len() {
            // As it was then: what the log calls done is there, and what it calls begun is half there.
            let _ = std::fs::remove_dir_all(&from);
            let _ = std::fs::remove_dir_all(&to);
            let source = album(&from);
            across_drives(&to);
            let log = dir.join("logs").join(format!("1.{ENDING}"));
            std::fs::write(&log, lines[..count].concat()).unwrap();
            let (taken, before) = Log::take(&log).unwrap();
            for (from, copied) in &before.done {
                std::fs::create_dir_all(copied.to.parent().unwrap()).unwrap();
                std::fs::copy(from, &copied.to).unwrap();
            }
            let mut again: Vec<Line> = Vec::new();
            for (from, begun) in &before.begun {
                let at = begun.beside.as_ref().unwrap_or(&begun.to);
                std::fs::create_dir_all(at.parent().unwrap()).unwrap();
                // As much as was written, and sometimes the room for the rest.
                let mut half = std::fs::read(from).unwrap();
                if count % 2 == 0 {
                    half.truncate(5);
                } else {
                    half[5..].fill(0);
                }
                std::fs::write(at, half).unwrap();
                again.push(Line::Begin {
                    from: from.into(),
                    to: (&begun.to).into(),
                    beside: begun.beside.as_ref().map(Into::into),
                    at: now_ms(),
                });
            }
            // The files were made anew, so the log is told of them as they are now.
            again.extend(
                before
                    .done
                    .iter()
                    .map(|(from, copied)| done_line(from, copied.to.as_path())),
            );
            taken.say(&again);
            drop(taken);
            let view = go_on(&dir);
            assert_eq!(view.state, JobState::Done, "{kind:?} from line {count}");
            assert_eq!(view.errors, [], "{kind:?} from line {count}");
            assert_eq!(tree(&to.join("album")), whole, "{kind:?} from line {count}");
            assert_eq!(view.made.len(), whole.len(), "{:?}", view.made);
            assert_eq!(source.exists(), kind == JobKind::Copy, "{kind:?} from line {count}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// The line of a file that was copied from `from` to `to` as it is.
pub(super) fn done_line(from: &Path, to: &Path) -> Line {
    let (size, modified) = run::version(from).unwrap();
    Line::Done(log::DoneLine {
        from: from.into(),
        to: to.into(),
        size,
        modified,
        replaced: false,
        number: None,
        at: now_ms(),
    })
}

/// A job on `album` whose files are all copied, cut off as the last of them was. `more` is said after that.
pub(super) fn all_copied(test: &str, kind: JobKind, more: &[Line]) -> (PathBuf, PathBuf, PathBuf) {
    let (dir, from, to) = from_and_to(test);
    let source = album(&from);
    across_drives(&to);
    let job = logged(&dir, kind, &[&source], &to);
    let mut lines = vec![Line::Settled { files: 6, bytes: 9 }];
    for name in tree(&source).keys() {
        let (a, b) = (source.join(name), to.join("album").join(name));
        std::fs::create_dir_all(b.parent().unwrap()).unwrap();
        std::fs::copy(&a, &b).unwrap();
        lines.push(done_line(&a, &b));
    }
    lines.extend_from_slice(more);
    job.say(&lines);
    (dir, source, to.join("album"))
}

/// No original goes whose copy isn't whole, and nothing that somebody changed meanwhile is written over.
#[test]
fn a_move_that_goes_on_takes_no_original_away_whose_copy_isnt_the_same() {
    // Windows was started again: the copies are compared, and what it lost of them is copied anew.
    let restarted = [Line::Runs { boot: 5, at: now_ms() }];
    let (dir, source, to) = all_copied("move-doubt", JobKind::Move, &restarted);
    let lost = to.join("a");
    let when = std::fs::metadata(&lost).unwrap().modified().unwrap();
    std::fs::write(&lost, vec![0; "this is a".len()]).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&lost)
        .unwrap()
        .set_modified(when)
        .unwrap();
    let view = go_on(&dir);
    assert_eq!((view.state, &view.errors[..]), (JobState::Done, &[][..]));
    assert_eq!(std::fs::read(&lost).unwrap(), b"this is a");
    assert!(!source.exists());
    std::fs::remove_dir_all(&dir).unwrap();

    // The copy was changed, the original, or both; one copy is gone.
    let (dir, source, to) = all_copied("move-changed", JobKind::Move, &[]);
    std::fs::write(to.join("a"), "mine now").unwrap();
    std::fs::write(source.join("b"), "newer than its copy").unwrap();
    std::fs::write(source.join("c"), "newer too").unwrap();
    std::fs::write(to.join("c"), "and mine").unwrap();
    std::fs::remove_file(to.join(r"sub\d")).unwrap();
    let view = go_on(&dir);
    let left: Vec<String> = tree(&source).into_keys().collect();
    assert_eq!(left, ["a", "c"], "{:?}", view.errors);
    assert_eq!(view.errors.len(), 2);
    let there = tree(&to);
    assert_eq!(there["a"], b"mine now");
    assert_eq!(there["b"], b"newer than its copy");
    assert_eq!(there["c"], b"and mine");
    assert_eq!(there[r"sub\d"], br"this is sub\d");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A move cut off as it took its originals away goes on with that, and tells of all it moved.
#[test]
fn a_move_cut_off_as_its_originals_go_ends_well() {
    for whole in [false, true] {
        let (dir, source, to) = all_copied("move-removing", JobKind::Move, &[Line::Removing]);
        let files = tree(&source);
        if whole {
            std::fs::remove_dir_all(&source).unwrap();
        } else {
            std::fs::remove_file(source.join("a")).unwrap();
            std::fs::remove_file(source.join("big")).unwrap();
        }
        let view = go_on(&dir);
        assert_eq!((view.state, &view.errors[..]), (JobState::Done, &[][..]));
        assert_eq!(view.made.len(), files.len());
        assert_eq!(tree(&to), files);
        assert!(!source.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// Within a drive a move renames: an item that has gone there already isn't missed.
#[test]
fn a_move_within_a_drive_goes_on_with_the_items_left() {
    let (dir, from, to) = from_and_to("renamed");
    let items = ["a", "b", "c"].map(|name| from.join(name));
    for item in &items {
        std::fs::write(item, "x").unwrap();
    }
    let job = logged(&dir, JobKind::Move, &items.each_ref().map(PathBuf::as_path), &to);
    let rename = |name: &str| Line::Rename {
        from: (&from.join(name)).into(),
        to: (&to.join(name)).into(),
    };
    job.say(&[rename("a"), rename("b"), rename("c")]);
    for name in ["a", "b"] {
        std::fs::rename(from.join(name), to.join(name)).unwrap();
    }
    drop(job);
    let view = go_on(&dir);
    assert_eq!((view.state, &view.errors[..]), (JobState::Done, &[][..]));
    assert_eq!(names_in(&to), ["a", "b", "c"]);
    assert_eq!((names_in(&from).len(), view.made.len()), (0, 3));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The answers given before hold on: nothing is asked again.
#[test]
fn a_job_that_goes_on_knows_the_answers() {
    let (dir, from, to) = from_and_to("answers");
    let items = ["replace", "skip", "both", "plain"].map(|name| from.join(name));
    for item in &items {
        std::fs::write(item, "new").unwrap();
    }
    let old = || {
        for name in ["replace", "skip", "both"] {
            std::fs::write(to.join(name), "old").unwrap();
            change_date(&to.join(name), 1_000_000);
        }
    };
    old();
    let job = Arc::new(logged(
        &dir,
        JobKind::Copy,
        &items.each_ref().map(PathBuf::as_path),
        &to,
    ));
    // It is stopped the hard way once it has written down what it was told: with the log of that moment.
    let asked = Arc::clone(&job);
    let kept = dir.join("kept");
    std::fs::hard_link(&logs(&dir)[0], &kept).unwrap();
    let end = std::thread::spawn(move || run(&asked));
    for answer in [Answer::Replace, Answer::Skip, Answer::Both] {
        let until = Instant::now() + IN_TIME;
        while job.view().state != JobState::Asking {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(1));
        }
        job.set(|v| v.state = JobState::Copying);
        job.steer(|control| control.answer = Some(answer));
    }
    end.join().unwrap();
    let said = std::fs::read(&kept).unwrap();
    let lines: Vec<&[u8]> = said.split_inclusive(|&byte| byte == b'\n').collect();
    let settled = lines
        .iter()
        .position(|line| line.starts_with(b"{\"is\":\"settled\""))
        .unwrap();
    std::fs::write(dir.join("logs").join(format!("1.{ENDING}")), lines[..=settled].concat()).unwrap();
    for name in names_in(&to) {
        std::fs::remove_file(to.join(name)).unwrap();
    }
    old();
    let view = go_on(&dir);
    assert_eq!(view.errors, []);
    let there: Vec<(String, Vec<u8>)> = tree(&to).into_iter().collect();
    let expected = [
        ("both", "old"),
        ("both (2)", "new"),
        ("plain", "new"),
        ("replace", "new"),
        ("skip", "old"),
    ];
    assert_eq!(
        there,
        expected.map(|(name, text)| (name.to_string(), text.as_bytes().to_vec()))
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Only what the copy itself left is cleared away: not a file that somebody put there since.
#[test]
fn a_file_somebody_put_where_a_copy_began_stays() {
    let (dir, from, to) = from_and_to("not-mine");
    let source = from.join("f");
    std::fs::write(&source, "the original").unwrap();
    let job = logged(&dir, JobKind::Copy, &[&source], &to);
    job.say(&[
        Line::Settled { files: 1, bytes: 12 },
        Line::Begin {
            from: (&source).into(),
            to: (&to.join("f")).into(),
            beside: None,
            at: now_ms() - 60_000,
        },
    ]);
    drop(job);
    std::fs::write(to.join("f"), "somebody's").unwrap();
    let job = cut_off(&dir);
    resume::give_up(&job);
    assert_eq!(std::fs::read(to.join("f")).unwrap(), b"somebody's");
    assert_eq!(logs(&dir).len(), 0);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn giving_a_job_up_leaves_its_copies_and_clears_the_rest() {
    let (dir, source, to) = all_copied("give-up", JobKind::Move, &[]);
    let (small, big) = (to.join("half"), to.join(format!("big.1-1.{}", "copying")));
    let (log, _) = Log::take(&logs(&dir)[0]).unwrap();
    let begin = |name: &str, beside: Option<&PathBuf>| Line::Begin {
        from: (&source.join(name)).into(),
        to: (&to.join("half")).into(),
        beside: beside.map(Into::into),
        at: now_ms(),
    };
    log.say(&[begin("a", None), begin("big", Some(&big))]);
    drop(log);
    std::fs::write(&small, "this").unwrap();
    std::fs::write(&big, "ha").unwrap();
    let files = tree(&source);
    resume::give_up(&cut_off(&dir));
    assert_eq!(tree(&to), files);
    assert_eq!(tree(&source), files);
    assert_eq!(logs(&dir).len(), 0);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_job_goes_on_only_on_the_drives_it_was_on() {
    let (dir, from, to) = from_and_to("drives");
    let source = album(&from);
    drop(logged(&dir, JobKind::Copy, &[&source], &to));
    assert!(same_places(&cut_off(&dir)).is_ok());
    let log = logs(&dir)[0].clone();
    let text = std::fs::read_to_string(&log).unwrap();
    let serial = text.split("\"places\":").nth(1).unwrap();
    let serial: String = serial
        .chars()
        .skip_while(|c| *c != ',')
        .skip(1)
        .take_while(char::is_ascii_digit)
        .collect();
    std::fs::write(&log, text.replacen(&serial, "12345", 1)).unwrap();
    assert!(matches!(same_places(&cut_off(&dir)), Err(Error::OtherDrive(_))));
    let free = glint_win::volumes::DriveLetters::now();
    let letter = ('D'..='Z').rev().find(|&letter| !free.contains(letter)).unwrap();
    let there = serde_json::to_string(&into_text(&from)).unwrap();
    let gone = serde_json::to_string(&format!(r"{letter}:\from")).unwrap();
    std::fs::write(&log, text.replace(&there, &gone)).unwrap();
    assert!(matches!(same_places(&cut_off(&dir)), Err(Error::DriveGone(_))));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Where the process that is killed copies, for the test that kills it.
const KILLED_IN: &str = "GLINT_TEST_COPY_AND_BE_KILLED";

/// Not a test of its own: what the process does that `a_copy_whose_process_was_killed_goes_on` kills.
#[test]
fn copy_until_killed() {
    let Some(dir) = std::env::var_os(KILLED_IN).map(PathBuf::from) else {
        return;
    };
    let kind = if dir.join("moves").exists() {
        JobKind::Move
    } else {
        JobKind::Copy
    };
    let job = logged(&dir, kind, &[&dir.join("from").join("album")], &dir.join("to"));
    run(&job);
}

#[test]
fn a_copy_whose_process_was_killed_goes_on() {
    for (kind, after) in [
        (JobKind::Copy, 40),
        (JobKind::Move, 40),
        (JobKind::Copy, 700),
        (JobKind::Move, 700),
    ] {
        let (dir, from, to) = from_and_to("killed");
        let source = album(&from);
        across_drives(&to);
        for number in 0..800 {
            std::fs::write(source.join(format!("file {number}")), format!("{number}").repeat(900)).unwrap();
        }
        if kind == JobKind::Move {
            std::fs::write(dir.join("moves"), "").unwrap();
        }
        let whole = tree(&source);
        let mut copying = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "queue::tests::resumed::copy_until_killed",
                "--test-threads=1",
            ])
            .env(KILLED_IN, &dir)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        // Once so many files are done, it is ended as if the power went.
        let until = Instant::now() + IN_TIME;
        while names_in(&to.join("album")).len() < after && copying.try_wait().unwrap().is_none() {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(1));
        }
        copying.kill().unwrap();
        copying.wait().unwrap();
        if logs(&dir).is_empty() {
            // It was faster.
            assert_eq!(tree(&to.join("album")), whole);
        } else {
            let view = go_on(&dir);
            assert_eq!((view.state, &view.errors[..]), (JobState::Done, &[][..]), "{kind:?}");
            assert_eq!(tree(&to.join("album")), whole, "{kind:?}");
            assert_eq!(source.exists(), kind == JobKind::Copy);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// What has to do with a folder with a password isn't written down.
#[test]
fn a_volume_whose_names_are_secret_or_that_changes_its_number_has_no_log() {
    use super::super::resume::can_be_logged;
    let volume = |name: &str| glint_win::volumes::VolumeOf {
        serial: 1,
        file_system: name.into(),
    };
    let names = ["NTFS", "exFAT", "", LOCKED_FILE_SYSTEM, "FUSE-rclone"];
    assert_eq!(
        names.map(|name| can_be_logged(&volume(name))),
        [true, true, true, false, false]
    );
}

/// The state read from a log isn't kept once the job goes on.
#[test]
fn a_job_cut_off_shows_how_far_it_got_and_is_at_no_drive() {
    let (dir, _, _) = all_copied("shown", JobKind::Copy, &[]);
    let job = cut_off(&dir);
    let view = job.view().clone();
    assert_eq!((view.state, view.files, view.files_done), (JobState::Interrupted, 6, 6));
    assert!(!view.state.under_way() && !view.state.finished());
    let held: Option<Before> = job.before.lock().unwrap().clone();
    assert!(held.is_some());
    drop(job);
    std::fs::remove_dir_all(&dir).unwrap();
}
