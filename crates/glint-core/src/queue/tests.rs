#![expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
use super::add::protected;
use super::copy::{Pace, copy_file, copy_plain};
use super::names::key;
use super::plan::{Plan, clones_blocks, item_root, plan};
use super::run::{FORCE_WORKERS, SMALL_FILE};
use super::verify::same;
use super::*;
use crate::testing::icacls;
use glint_model::num::{nearest_f64, usize_from_u64};
use glint_model::paths::into_text;
use glint_win::text::exact_path;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;

mod cut_off;
mod labels;
mod losses;
mod resumed;
mod undo_list;

fn quiet() -> Job {
    Job::new(JobView::default(), Vec::new(), PathBuf::new())
}

/// A job on `sources` into `dest`, as `queue_add` makes one: the paths themselves, and the text the queue shows.
fn job_on(kind: JobKind, sources: &[&Path], dest: &Path) -> Job {
    let view = JobView {
        kind,
        sources: sources.iter().map(into_text).collect(),
        dest: into_text(dest),
        ..JobView::default()
    };
    Job::new(
        view,
        sources.iter().map(|source| source.to_path_buf()).collect(),
        dest.to_path_buf(),
    )
}

/// Runs `wait` with `job` on a thread of its own: what it returns, once it does.
fn waiting<T: Send + 'static>(job: &Arc<Job>, wait: fn(&Job) -> T) -> std::sync::mpsc::Receiver<T> {
    let (said, heard) = std::sync::mpsc::channel();
    let job = Arc::clone(job);
    std::thread::spawn(move || said.send(wait(&job)));
    heard
}

/// Long enough for a thread just started to be waiting.
const SETTLE: Duration = Duration::from_millis(5);

/// How long to wait for what isn't to come.
const NOT_YET: Duration = Duration::from_millis(200);

/// How long to wait for what has to come. A job waits with no end of its own, so a wake-up that is missed fails after any
/// time, and a busy PC has enough of it.
const IN_TIME: Duration = Duration::from_secs(20);

#[test]
fn a_resume_or_a_cancel_reaches_a_held_job() {
    let job = Arc::new(quiet());
    for _ in 0..20 {
        job.steer(|control| control.paused = true);
        let held = waiting(&job, Job::hold);
        std::thread::sleep(SETTLE);
        job.steer(|control| control.paused = false);
        assert_eq!(held.recv_timeout(IN_TIME), Ok(true));
    }
    job.steer(|control| control.paused = true);
    let held = waiting(&job, Job::hold);
    std::thread::sleep(SETTLE);
    job.steer(|control| control.cancelled = true);
    assert_eq!(held.recv_timeout(IN_TIME), Ok(false));
}

#[test]
fn a_resume_cant_fall_between_a_held_jobs_look_and_its_wait() {
    let job = Arc::new(quiet());
    job.steer(|control| control.paused = true);
    // A held job looks at `control` and starts to wait without letting go of the lock in between.
    let looked = job.control();
    let resume = {
        let job = Arc::clone(&job);
        std::thread::spawn(move || job.steer(|control| control.paused = false))
    };
    std::thread::sleep(Duration::from_millis(50));
    assert!(!resume.is_finished(), "a resume waits for the job to wait");
    let (control, waited) = job
        .wake
        .wait_timeout_while(looked, Duration::from_secs(1), |control| control.paused)
        .unwrap();
    assert!(!waited.timed_out() && !control.paused);
    drop(control);
    resume.join().unwrap();
}

#[test]
fn an_answer_or_a_cancel_reaches_a_job_that_asks() {
    let job = Arc::new(quiet());
    let asking = waiting(&job, Job::answer);
    std::thread::sleep(SETTLE);
    job.steer(|control| control.answer = Some(Answer::Skip));
    assert_eq!(asking.recv_timeout(IN_TIME), Ok(Some(Answer::Skip)));
    job.steer(|control| control.answer = None);
    let asking = waiting(&job, Job::answer);
    std::thread::sleep(SETTLE);
    job.steer(|control| control.cancelled = true);
    assert_eq!(asking.recv_timeout(IN_TIME), Ok(None));
}

#[test]
fn a_job_that_panics_is_finished_as_failed_and_the_worker_goes_on() {
    let job = quiet();
    job.set(|view| view.state = JobState::Copying);
    // Returning at all is the worker going on to its next job.
    run_one(&job, |_| panic!("on purpose"));
    let view = job.view();
    assert_eq!(view.state, JobState::Failed);
    assert!(view.finished.is_some() && view.current.is_none());
}

#[test]
fn what_a_job_made_is_told_once_when_it_has_finished() {
    let job = quiet();
    job.set(|view| {
        view.state = JobState::Copying;
        view.made = vec![Made {
            from: "C:\\a".into(),
            to: "D:\\a".into(),
        }];
    });
    assert!(told(&job).made.is_empty(), "not while it copies");
    job.set(|view| view.state = JobState::Done);
    assert_eq!(told(&job).made.len(), 1, "the first word that it's done");
    assert!(told(&job).made.is_empty(), "and never again");
    assert_eq!(told(&job).state, JobState::Done);
}

/// Two reports of the queue are said in the order they were taken: the window never applies an older list
/// after a newer one, which would put a finished job back to running or lose its Undo.
#[test]
fn two_reports_of_the_queue_are_said_in_the_order_they_were_taken() {
    use std::sync::mpsc::{Sender, channel};
    // Puts the queue back as it was, and lets a held report go, even when an assert fails.
    struct Clear(Sender<()>);
    impl Drop for Clear {
        fn drop(&mut self) {
            let _ = self.0.send(());
            let mut q = queue();
            q.app = None;
            q.jobs.clear();
        }
    }
    // One job of this test alone in the queue, and a sink that keeps every list it is told, in order.
    let job = Arc::new(quiet());
    {
        let mut view = job.view();
        view.id = 9_999;
        view.state = JobState::Copying;
        view.files_done = 1;
    }
    let said: Arc<Mutex<Vec<Vec<JobView>>>> = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&said);
    let app = AppHandle::new(
        move |event| {
            if let Event::CopyQueue(jobs) = event {
                recorded.lock().unwrap_or_else(PoisonError::into_inner).push(jobs);
            }
        },
        |task| task(),
        |_| {},
    );
    {
        let mut q = queue();
        q.app = Some(app);
        q.jobs = vec![Arc::clone(&job)];
    }
    let (release, release_out) = channel();
    let _clear = Clear(release.clone());

    // The first report stops between its snapshot and its emit.
    let (reached_in, reached) = channel();
    let first = std::thread::spawn(move || {
        *HELD_REPORT.lock().unwrap_or_else(PoisonError::into_inner) = Some(HeldReport {
            thread: std::thread::current().id(),
            reached: reached_in,
            release: release_out,
        });
        tell(true);
    });
    reached
        .recv_timeout(IN_TIME)
        .expect("the first report reaches the seam");

    // A second report, of the list as it is after the first took it.
    job.view().files_done = 2;
    let (done_in, done) = channel();
    let second = std::thread::spawn(move || {
        tell(true);
        let _ = done_in.send(());
    });
    // Today the second report is said here; once tells are serialized it waits for the first to be released.
    let _ = done.recv_timeout(NOT_YET);
    release.send(()).unwrap();
    first.join().unwrap();
    second.join().unwrap();

    // What the app heard never goes backwards.
    let steps: Vec<u64> = said
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .flat_map(|jobs| jobs.iter().filter(|job| job.id == 9_999).map(|job| job.files_done))
        .collect();
    assert!(steps.len() >= 2, "{steps:?}");
    assert!(steps.windows(2).all(|pair| pair[0] <= pair[1]), "{steps:?}");
    assert_eq!(steps.last(), Some(&2), "{steps:?}");
}

/// An item whose marks didn't come along is among the failures of its job, in words that say the item itself went, and
/// once though a move names it as its copy is made and again as its original goes.
#[test]
fn an_item_whose_marks_didnt_come_along_is_a_failure_of_its_job_once() {
    use crate::marks::carry::{NotCarried, Uncarried};
    let left = |source: &str| Uncarried {
        source: source.into(),
        destination: format!("D:\\to\\{source}"),
        why: NotCarried::Unread {
            kind: io::ErrorKind::PermissionDenied,
            message: "Access is denied.".into(),
        },
    };
    let moved = quiet();
    tell_left(&moved, JobKind::Move, &[left("a.txt"), left("b.txt"), left("a.txt")]);
    tell_left(&moved, JobKind::Move, &[]);
    let why = "The marks file beside the original couldn't be read: Access is denied.";
    let failure = |path: &str, done: &str| Failure {
        path: path.into(),
        kind: FailureKind::MarksLeft,
        error: format!("{done}, but its marks didn't come along: {why}"),
    };
    assert_eq!(
        moved.view().errors,
        [failure("a.txt", "Moved"), failure("b.txt", "Moved")]
    );
    let copied = quiet();
    tell_left(&copied, JobKind::Copy, &[left("a.txt")]);
    assert_eq!(copied.view().errors, [failure("a.txt", "Copied")]);
    // Each sentence is translated whole, so the pseudo-language brackets the reason within the failure.
    let pseudo = glint_model::i18n::speaking(glint_model::i18n::Language::Pseudo, || {
        Failure::marks_left(JobKind::Move, &left("a.txt")).error
    });
    assert!(
        pseudo.starts_with('[') && pseudo.contains(": [") && pseudo.ends_with(']'),
        "{pseudo}"
    );
}

/// A folder moved within its drive whose marks didn't come along is named once the job has ended, and the job that
/// moved it is done. A folder's own marks are read and written whatever the drives keep, so the `.glint-marks` beside
/// it that can't be read leaves them behind.
#[test]
fn a_folder_moved_within_its_drive_whose_marks_didnt_come_along_is_named_by_a_done_job() {
    let dir = std::env::temp_dir().join(format!("glint-queue-marks-left-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(from.join("held")).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    // Everyone (S-1-1-0) may delete it but not read it, as on a share where another account wrote it.
    let sidecar = from.join(".glint-marks");
    std::fs::write(&sidecar, "{}\n").unwrap();
    icacls(&sidecar, &["/deny", "*S-1-1-0:(RD)"]);
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let job = job_on(JobKind::Move, &[&from.join("held")], &to);
    run(&job);
    icacls(&sidecar, &["/remove:d", "*S-1-1-0"]);

    let view = job.view().clone();
    assert!(
        to.join("held").is_dir() && !from.join("held").exists(),
        "the folder moved"
    );
    assert_eq!(view.state, JobState::Done, "{:?}", view.errors);
    assert!(
        matches!(&view.errors[..], [failure] if failure.path == text(&from.join("held"))
            && failure.kind == FailureKind::MarksLeft
            && failure.error.starts_with("Moved, but its marks didn't come along: ")),
        "{:?}",
        view.errors
    );
    assert_eq!(
        (
            view.failures(FailureKind::NotDone),
            view.failures(FailureKind::MarksLeft)
        ),
        (0, 1)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_this_account_may_not_change_isnt_the_queues() {
    let dir = std::env::temp_dir().join(format!("glint-queue-protected-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (open, shut, kept) = (dir.join("open"), dir.join("shut"), dir.join("kept"));
    for folder in [&open, &shut, &kept] {
        std::fs::create_dir_all(folder).unwrap();
    }
    std::fs::write(open.join("a.txt"), "a").unwrap();
    std::fs::write(kept.join("b.txt"), "b").unwrap();
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let (free, held, gone) = (open.join("a.txt"), kept.join("b.txt"), open.join("gone.txt"));
    // Everyone (S-1-1-0) is refused making files and folders in one folder, and taking the file out of another
    // (deleting it, and deleting from its folder: either would allow it).
    let everyone = "*S-1-1-0";
    icacls(&shut, &["/deny", &format!("{everyone}:(WD,AD)")]);
    icacls(&kept, &["/deny", &format!("{everyone}:(DC)")]);
    icacls(&kept.join("b.txt"), &["/deny", &format!("{everyone}:(DE)")]);
    let found = [
        protected(JobKind::Copy, std::slice::from_ref(&free), &kept),
        protected(JobKind::Copy, std::slice::from_ref(&free), &shut),
        protected(JobKind::Move, std::slice::from_ref(&free), &kept),
        // A copy takes nothing away.
        protected(JobKind::Copy, std::slice::from_ref(&held), &open),
        protected(JobKind::Move, std::slice::from_ref(&held), &open),
        protected(JobKind::Move, &[free.clone(), held.clone()], &dir),
        // One that's gone isn't refused: the job says so itself.
        protected(JobKind::Move, std::slice::from_ref(&gone), &kept),
    ];
    // Allowed again before anything is checked, so a failure leaves nothing that can't be deleted.
    icacls(&kept.join("b.txt"), &["/remove:d", everyone]);
    icacls(&kept, &["/remove:d", everyone]);
    icacls(&shut, &["/remove:d", everyone]);
    std::fs::remove_dir_all(&dir).unwrap();
    let held = text(&held);
    assert_eq!(
        found,
        [
            None,
            Some(text(&shut)),
            None,
            None,
            Some(held.clone()),
            Some(held),
            None
        ]
    );
}

#[test]
fn plans_copies_and_checks_them() {
    let dir = std::env::temp_dir().join(format!("glint-queue-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("from").join("sub")).unwrap();
    std::fs::create_dir_all(dir.join("to")).unwrap();
    std::fs::write(dir.join("from").join("a.txt"), "alpha").unwrap();
    std::fs::write(dir.join("from").join("sub").join("b.bin"), vec![7u8; 300_000]).unwrap();
    std::fs::write(dir.join("one.txt"), "one").unwrap();
    let mut failures = Vec::new();
    let sources = [dir.join("from"), dir.join("one.txt")];
    let Plan {
        steps,
        folders,
        special,
    } = plan(&quiet(), &sources, &dir.join("to"), &mut failures).unwrap();
    assert!(!special);
    assert_eq!(failures, Vec::<Failure>::new());
    assert_eq!(steps.len(), 3);
    assert_eq!(steps.iter().map(|s| s.size).sum::<u64>(), 5 + 300_000 + 3);
    assert!(folders.contains(&(dir.join("from").join("sub"), dir.join("to").join("from").join("sub"))));
    let job = quiet();
    let done = AtomicU64::new(0);
    for (_, folder) in &folders {
        std::fs::create_dir_all(folder).unwrap();
    }
    for step in &steps {
        copy_file(&step.from, &step.to, &job, &done, 0, &Pace::new(0, Instant::now())).unwrap();
        assert!(
            same(&step.from, &step.to, &job).unwrap(),
            "{} reads the same",
            step.to.display()
        );
    }
    std::fs::write(dir.join("to").join("one.txt"), "changed").unwrap();
    assert!(!same(&dir.join("one.txt"), &dir.join("to").join("one.txt"), &job).unwrap());
    let taken = dir.join("to").join("one.txt");
    assert_eq!(free_name(&taken, |_| false), Some(dir.join("to").join("one (2).txt")));
    // A name the job already handed out isn't handed out again.
    let planned = HashSet::from([key(&dir.join("to").join("one (2).txt"))]);
    assert_eq!(
        free_name(&taken, |name| planned.contains(name)),
        Some(dir.join("to").join("one (3).txt"))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn keep_both_numbers_a_name_with_every_unit_kept() {
    let dir = std::env::temp_dir().join(format!("glint-queue-surrogates-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (file, _) = crate::testing::surrogate_names(&dir);
    let numbered = crate::testing::name_with("a", 0xD800, "b (2).txt");
    assert_eq!(free_name(&dir.join(&file), |_| false), Some(dir.join(numbered)));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A copy of a file whose name holds an unpaired surrogate copies that file, never the one whose name reads the
/// same as text (U+FFFD in place of the surrogate).
#[test]
fn a_copy_of_a_surrogate_name_acts_on_that_file() {
    let dir = std::env::temp_dir().join(format!("glint-queue-surrogate-copy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(&from).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    let real = from.join(crate::testing::name_with("a", 0xD800, "b.txt"));
    let lookalike = from.join(crate::testing::name_with("a", 0xFFFD, "b.txt"));
    std::fs::write(&real, "kept").unwrap();
    std::fs::write(&lookalike, "other").unwrap();
    let job = job_on(JobKind::Copy, &[&real], &to);
    run(&job);
    let copied = std::fs::read_to_string(to.join(crate::testing::name_with("a", 0xD800, "b.txt")));
    let wrong = std::fs::read_to_string(to.join(crate::testing::name_with("a", 0xFFFD, "b.txt")));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        copied.ok().as_deref(),
        Some("kept"),
        "the copy is the file that was chosen"
    );
    assert_eq!(
        wrong.ok(),
        None,
        "the file whose name only reads the same is not copied"
    );
}

/// A copy into a folder whose name holds an unpaired surrogate goes into that folder, never into the one whose
/// name reads the same as text.
#[test]
fn a_copy_into_a_surrogate_folder_goes_there() {
    let dir = std::env::temp_dir().join(format!("glint-queue-surrogate-dest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(&from).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    let real_dest = to.join(crate::testing::name_with("d", 0xDC00, "x"));
    let lookalike_dest = to.join(crate::testing::name_with("d", 0xFFFD, "x"));
    std::fs::create_dir(&real_dest).unwrap();
    std::fs::create_dir(&lookalike_dest).unwrap();
    let file = from.join("a.txt");
    std::fs::write(&file, "kept").unwrap();
    let job = job_on(JobKind::Copy, &[&file], &real_dest);
    run(&job);
    let here = std::fs::read_to_string(real_dest.join("a.txt"));
    let there = std::fs::read_to_string(lookalike_dest.join("a.txt"));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        here.ok().as_deref(),
        Some("kept"),
        "the copy is in the folder that was chosen"
    );
    assert_eq!(
        there.ok(),
        None,
        "the folder whose name only reads the same got nothing"
    );
}

/// A move of a file whose name holds an unpaired surrogate moves that file, and leaves the one whose name reads
/// the same as text where it was.
#[test]
fn a_move_of_a_surrogate_name_acts_on_that_file() {
    let dir = std::env::temp_dir().join(format!("glint-queue-surrogate-move-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(&from).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    let real = from.join(crate::testing::name_with("a", 0xD800, "b.txt"));
    let lookalike = from.join(crate::testing::name_with("a", 0xFFFD, "b.txt"));
    std::fs::write(&real, "kept").unwrap();
    std::fs::write(&lookalike, "other").unwrap();
    let job = job_on(JobKind::Move, &[&real], &to);
    run(&job);
    let moved = std::fs::read_to_string(to.join(crate::testing::name_with("a", 0xD800, "b.txt")));
    let lookalike_kept = std::fs::read_to_string(&lookalike);
    let real_gone = !real.exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        moved.ok().as_deref(),
        Some("kept"),
        "the move is of the file that was chosen"
    );
    assert_eq!(
        lookalike_kept.ok().as_deref(),
        Some("other"),
        "the file whose name only reads the same stays"
    );
    assert!(real_gone, "the file that was chosen is gone from where it was");
}

#[test]
fn a_cancelled_job_stops_a_copy_and_its_check() {
    let dir = std::env::temp_dir().join(format!("glint-queue-cancelled-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (from, to) = (dir.join("from.bin"), dir.join("to.bin"));
    std::fs::write(&from, vec![7; 300_000]).unwrap();
    let job = quiet();
    job.steer(|control| control.cancelled = true);
    let copied = copy_file(&from, &to, &job, &AtomicU64::new(0), 0, &Pace::new(0, Instant::now()));
    assert!(matches!(copied, Err(FileError::Cancelled)), "{copied:?}");
    assert!(!to.exists());
    let checked = same(&from, &from, &job);
    assert!(matches!(checked, Err(FileError::Cancelled)), "{checked:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_in_use_is_reported_and_the_others_are_copied() {
    use std::io::Write;
    use std::os::windows::fs::OpenOptionsExt;
    let dir = std::env::temp_dir().join(format!("glint-queue-in-use-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(&from).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    // The queue copies small files and big files in different ways.
    let [small, big, free] = ["small.bin", "big.bin", "free.bin"].map(|name| from.join(name));
    std::fs::write(&free, "free").unwrap();
    let open_alone = |path: &Path, size: u64| {
        let mut options = std::fs::File::options();
        let mut file = options.write(true).create_new(true).share_mode(0).open(path).unwrap();
        file.write_all(&vec![7; usize_from_u64(size)]).unwrap();
        file
    };
    let in_use = [open_alone(&small, 5), open_alone(&big, SMALL_FILE)];

    let text = |path: &Path| path.to_string_lossy().into_owned();
    let job = job_on(JobKind::Copy, &[&small, &big, &free], &to);
    run(&job);
    drop(in_use);

    let view = job.view().clone();
    assert_eq!((view.files, view.bytes), (3, 5 + SMALL_FILE + 4));
    let failure = |path: &Path| Failure {
        path: text(path),
        kind: FailureKind::NotDone,
        error: "Another app is using this file, so it can't be read right now.".into(),
    };
    assert_eq!(view.errors, [failure(&small), failure(&big)]);
    assert_eq!(walk_count(&to), 1);
    assert_eq!(std::fs::read_to_string(to.join("free.bin")).unwrap(), "free");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Copies `count` small files through the queue's own `run` with `workers` workers: the seconds it took,
/// and the job it left.
fn timed_copy(count: usize, workers: usize, verify: bool) -> (f64, JobView) {
    let dir = std::env::temp_dir().join(format!("glint-queue-bench-{}-{count}-{workers}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(&to).unwrap();
    for d in 0..(count / 500).max(1) {
        std::fs::create_dir_all(from.join(format!("d{d}"))).unwrap();
    }
    let data = vec![5u8; 4096];
    for i in 0..count {
        std::fs::write(
            from.join(format!("d{}", i % (count / 500).max(1)))
                .join(format!("f{i}.bin")),
            &data,
        )
        .unwrap();
    }
    let job = job_on(JobKind::Copy, &[&from], &to);
    job.set(|v| v.verify = verify);
    FORCE_WORKERS.store(workers, Ordering::Relaxed);
    let start = Instant::now();
    run(&job);
    let seconds = start.elapsed().as_secs_f64();
    FORCE_WORKERS.store(0, Ordering::Relaxed);
    let view = job.view().clone();
    let copied = walk_count(&to.join("from"));
    assert_eq!(copied, count, "every file is there");
    let _ = std::fs::remove_dir_all(&dir);
    (seconds, view)
}

fn walk_count(dir: &Path) -> usize {
    std::fs::read_dir(dir).map_or(0, |entries| {
        entries
            .flatten()
            .map(|e| {
                if e.file_type().is_ok_and(|t| t.is_dir()) {
                    walk_count(&e.path())
                } else {
                    1
                }
            })
            .sum()
    })
}

/// Prints the cost of a copy of many small files (run with `-- --nocapture`; `GLINT_BENCH_COPY=50000`
/// for the big one) and checks what the job says at the end.
#[test]
fn small_files_cost_little_through_the_queue() {
    let count = std::env::var("GLINT_BENCH_COPY")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(2000);
    for workers in [1, 16] {
        let (seconds, view) = timed_copy(count, workers, false);
        println!(
            "queue copy of {count} small files, {workers} worker(s): {:.0} ms ({:.0} files/s)",
            seconds * 1000.0,
            nearest_f64(count) / seconds
        );
        assert_eq!(view.state, JobState::Done);
        assert_eq!(view.files, count as u64);
        assert_eq!(view.files_done, count as u64);
        assert_eq!(view.bytes_done, count as u64 * 4096);
        assert!(view.errors.is_empty(), "{:?}", view.errors);
        assert_eq!(view.made.len(), 1, "a new folder is one entry for Undo");
    }
}

#[test]
fn a_verified_queue_copy_counts_every_file_checked() {
    let (_, view) = timed_copy(300, 4, true);
    assert_eq!(view.state, JobState::Done);
    assert_eq!(view.verified, 300);
    assert_eq!(view.files_done, 300);
}

#[test]
fn only_a_volume_that_clones_blocks_skips_the_room_check() {
    let dir = std::env::temp_dir().join(format!("glint-queue-clone-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), "a").unwrap();
    let source = dir.join("a.txt");
    assert!(!clones_blocks(&[], &dir), "nothing to copy");
    assert!(
        !clones_blocks(&[PathBuf::from(r"Z:\no\such\file")], &dir),
        "a source that isn't there"
    );
    // The temp folder is NTFS on this PC: no block cloning, so a copy that doesn't fit is still refused.
    if reflink_copy::check_reflink_support(&source, &dir).is_ok_and(|s| s == reflink_copy::ReflinkSupport::Supported) {
        assert!(clones_blocks(std::slice::from_ref(&source), &dir));
    } else {
        assert!(!clones_blocks(std::slice::from_ref(&source), &dir));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_folder_that_cant_be_made_is_reported() {
    let dir = std::env::temp_dir().join(format!("glint-queue-no-folder-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(from.join("empty")).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    // A file where the copy of the folder belongs.
    std::fs::write(to.join("from"), "in the way").unwrap();

    let job = job_on(JobKind::Copy, &[&from], &to);
    run(&job);

    let view = job.view().clone();
    assert!(
        view.errors.iter().any(|f| f.path == to.join("from").to_string_lossy()),
        "{:?}",
        view.errors
    );
    assert_eq!(view.state, JobState::Failed);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_read_only_file_past_max_path_is_made_writable() {
    let dir = std::env::temp_dir().join(format!("glint-queue-read-only-{}", std::process::id()));
    let file = dir.join("a".repeat(120)).join("b".repeat(120)).join("c.txt");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, b"kept").unwrap();
    let set_read_only = |read_only: bool| {
        let mut permissions = std::fs::metadata(&file).unwrap().permissions();
        permissions.set_readonly(read_only);
        std::fs::set_permissions(&file, permissions).unwrap();
    };
    set_read_only(true);
    assert!(file.as_os_str().len() > 260);
    clear_read_only(&file);
    let writable = !std::fs::metadata(&file).unwrap().permissions().readonly();
    set_read_only(false);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(writable);
}

/// The queue's words for what it couldn't do are in the interface's language, Windows' as it gives them.
#[test]
fn what_the_queue_couldnt_do_is_said_in_the_interfaces_language() {
    use glint_model::i18n::{Language, speaking};
    let gone = std::env::temp_dir().join(format!("glint-queue-said-{}", std::process::id()));
    let mut failures = Vec::new();
    let said = speaking(Language::Pseudo, || {
        plan(&quiet(), &[gone.join("a.txt")], &gone, &mut failures).unwrap();
        let errors = [
            Error::NotAFolder(r"C:\a.txt".into()),
            Error::IntoItself(r"C:\a".into()),
            Error::Protected(r"C:\Windows".into()),
            Error::OnlyOnServer("nas".into()),
            Error::NoJob,
        ]
        .map(|error| error.to_string());
        let files = [
            FileError::OutOfMemory,
            FileError::Copy(io::Error::from_raw_os_error(32)),
        ]
        .map(|error| error.to_string());
        errors.into_iter().chain(files).collect::<Vec<_>>()
    });
    assert_eq!(failures.len(), 1, "{failures:?}");
    for text in said.iter().chain([&failures[0].error]) {
        assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
    }
    let windows = FileError::Check(io::Error::other("The disk is full."));
    assert_eq!(speaking(Language::Pseudo, || windows.to_string()), "The disk is full.");
}

/// A link to a folder that was moved to another drive took the files out of the folder it points to.
#[test]
fn a_moved_link_stays_and_so_does_all_that_is_where_it_points() {
    let dir = std::env::temp_dir().join(format!("glint-queue-junction-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (outside, to) = (dir.join("outside"), dir.join("to"));
    std::fs::create_dir_all(outside.join("deep")).unwrap();
    std::fs::write(outside.join("file"), "kept").unwrap();
    // The name is taken there, so the link can't just be renamed, as on another drive.
    std::fs::create_dir_all(to.join("link")).unwrap();
    let link = dir.join("link");
    glint_win::files::make_junction(&link, &outside).unwrap();
    // One in a folder that is moved, too.
    let folder = dir.join("folder");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(to.join("folder")).unwrap();
    std::fs::write(folder.join("goes"), "").unwrap();
    glint_win::files::make_junction(&folder.join("within"), &outside).unwrap();
    let job = job_on(JobKind::Move, &[&link, &folder], &to);
    run(&job);
    let (kept, left, went) = (names_in(&outside), names_in(&folder), names_in(&to.join("folder")));
    // These fail when a link is gone.
    let links = [&link, &folder.join("within")].map(|link| std::fs::remove_dir(link).is_ok());
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!((kept, links), (vec!["deep".into(), "file".into()], [true, true]));
    assert_eq!((left, went), (vec!["within".into()], vec!["goes".into()]));
    assert_eq!(job.view().errors.len(), 2);
}

/// A small-copy worker that panics is reported as a failure of the job, not dropped.
#[test]
fn a_panicking_small_copy_worker_is_reported() {
    let dir = std::env::temp_dir().join(format!("glint-queue-panic-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(&from).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    // A name no other test copies: its worker panics (run.rs).
    std::fs::write(from.join("glint-test-panic-on-purpose.bin"), vec![3u8; 1024]).unwrap();
    for i in 0..31 {
        std::fs::write(from.join(format!("f{i}.bin")), vec![3u8; 1024]).unwrap();
    }
    let job = job_on(JobKind::Copy, &[&from], &to);
    FORCE_WORKERS.store(2, Ordering::Relaxed);
    run(&job);
    FORCE_WORKERS.store(0, Ordering::Relaxed);
    let view = job.view().clone();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        view.errors
            .iter()
            .any(|f| f.kind == FailureKind::NotDone && f.error.contains("failed unexpectedly")),
        "{:?}",
        view.errors
    );
}

/// A link to another folder inside an item is left out, and the words that say so are in the interface's language.
/// They were English whatever the language.
#[test]
fn a_link_to_another_folder_is_left_out_in_the_interfaces_language() {
    use glint_model::i18n::{Language, speaking};
    let dir = std::env::temp_dir().join(format!("glint-queue-link-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (item, real) = (dir.join("item"), dir.join("real"));
    std::fs::create_dir_all(&item).unwrap();
    std::fs::create_dir_all(&real).unwrap();
    let link = item.join("link");
    // A junction needs no rights of its own, where a symbolic link does.
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&link)
        .arg(&real)
        .output()
        .is_ok_and(|out| out.status.success());
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let mut failures = Vec::new();
    if made {
        speaking(Language::Pseudo, || {
            plan(&quiet(), std::slice::from_ref(&item), &dir.join("to"), &mut failures).unwrap()
        });
        let _ = std::fs::remove_dir(&link);
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(made, "the junction couldn't be made");
    assert!(
        matches!(&failures[..], [failure] if failure.path == text(&link)
            && failure.kind == FailureKind::NotDone
            && failure.error.starts_with('[')
            && failure.error.ends_with(']')),
        "{failures:?}"
    );
}

/// A cancelled move renames nothing more: the items it didn't rename are left to copy.
#[test]
fn a_cancelled_move_leaves_the_rest() {
    let dir = std::env::temp_dir().join(format!("glint-queue-cancel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(&from).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    std::fs::write(from.join("a.txt"), "a").unwrap();
    let job = quiet();
    job.steer(|control| control.cancelled = true);
    let (left, _) = plan::move_within_drive(&job, vec![from.join("a.txt")], &to);
    let renamed = to.join("a.txt").exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(left.len(), 1, "the item is left to copy");
    assert!(!renamed, "a cancelled move renamed the item anyway");
}

/// A source that is a drive root has no name to go under, so the plan reports it instead of skipping it.
#[test]
fn a_drive_root_source_is_reported() {
    let mut failures = Vec::new();
    let Plan { steps, folders, .. } = plan(
        &quiet(),
        &[PathBuf::from(r"C:\")],
        Path::new(r"D:\not-there"),
        &mut failures,
    )
    .unwrap();
    assert!(steps.is_empty() && folders.is_empty());
    assert!(
        matches!(&failures[..], [failure] if failure.path == r"C:\" && failure.kind == FailureKind::NotDone),
        "{failures:?}"
    );
}

/// A whole share has no file name either, but it has a name to go under: the share's.
#[test]
fn a_share_is_copied_under_its_own_name() {
    let to = Path::new(r"D:\to");
    for share in [r"\\nas\photos", r"\\nas\photos\", r"\\?\UNC\nas\photos"] {
        assert_eq!(item_root(to, Path::new(share)), to.join("photos"), "{share}");
    }
    assert_eq!(item_root(to, Path::new(r"\\nas\photos\2026")), to.join("2026"));
    assert_eq!(item_root(to, Path::new(r"C:\")), to);
}

/// A job whose only source is a drive root says it failed, not Done having copied nothing.
#[test]
fn a_job_of_a_drive_root_fails_instead_of_saying_done() {
    let dir = std::env::temp_dir().join(format!("glint-queue-drive-root-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let job = job_on(JobKind::Copy, &[Path::new(r"C:\")], &dir);
    run(&job);
    let view = job.view().clone();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(view.state, JobState::Failed);
    assert_eq!(view.failures(FailureKind::NotDone), 1, "{:?}", view.errors);
}

/// "Keep both" remembers the names it numbers for this job: a later file planned for one of them is
/// numbered again instead of overwriting it.
#[test]
fn keeping_both_never_numbers_two_copies_onto_one_name() {
    let dir = std::env::temp_dir().join(format!("glint-queue-both-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(&from).unwrap();
    std::fs::create_dir_all(to.join("from")).unwrap();
    std::fs::write(from.join("a.txt"), "one").unwrap();
    std::fs::write(from.join("a (2).txt"), "two").unwrap();
    std::fs::write(to.join("from").join("a.txt"), "old").unwrap();
    let job = job_on(JobKind::Copy, &[&from], &to);
    *job.always.lock().unwrap() = Some(Answer::Both);
    run(&job);
    let view = job.view().clone();
    let made: Vec<String> = view.made.iter().map(|made| made.to.clone()).collect();
    let mut unique = made.clone();
    unique.sort();
    unique.dedup();
    let mut kept =
        ["a (2).txt", "a (3).txt"].map(|name| std::fs::read_to_string(to.join("from").join(name)).unwrap_or_default());
    kept.sort();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(view.state, JobState::Done, "{:?}", view.errors);
    assert!(view.errors.is_empty(), "{:?}", view.errors);
    assert_eq!(made.len(), 2, "{made:?}");
    assert_eq!(unique.len(), made.len(), "two copies went to one name: {made:?}");
    assert_eq!(kept, ["one", "two"], "one copy overwrote the other");
}

/// Two sources of one name, both kept, go to two names: neither copy overwrites the other, and the
/// file that was there stays.
#[test]
fn two_sources_of_one_name_kept_both_go_to_two_names() {
    let dir = std::env::temp_dir().join(format!("glint-queue-same-name-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (first, second, to) = (dir.join("first"), dir.join("second"), dir.join("to"));
    std::fs::create_dir_all(&first).unwrap();
    std::fs::create_dir_all(&second).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    std::fs::write(first.join("a.txt"), "one").unwrap();
    std::fs::write(second.join("a.txt"), "two").unwrap();
    std::fs::write(to.join("a.txt"), "old").unwrap();
    let job = job_on(JobKind::Copy, &[&first.join("a.txt"), &second.join("a.txt")], &to);
    *job.always.lock().unwrap() = Some(Answer::Both);
    run(&job);
    let view = job.view().clone();
    let made: Vec<String> = view.made.iter().map(|made| made.to.clone()).collect();
    let mut unique = made.clone();
    unique.sort();
    unique.dedup();
    let mut kept = ["a (2).txt", "a (3).txt"].map(|name| std::fs::read_to_string(to.join(name)).unwrap_or_default());
    kept.sort();
    let old = std::fs::read_to_string(to.join("a.txt")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(view.state, JobState::Done, "{:?}", view.errors);
    assert_eq!(unique.len(), made.len(), "two copies went to one name: {made:?}");
    assert_eq!(kept, ["one", "two"], "one copy overwrote the other");
    assert_eq!(old, "old");
}

/// Skip leaves the name that is taken as it is, counts the source as done, and lists nothing for Undo.
#[test]
fn skipping_a_taken_name_keeps_the_file_there_and_counts_it_done() {
    let dir = std::env::temp_dir().join(format!("glint-queue-skip-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(&from).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    std::fs::write(from.join("a.txt"), "source").unwrap();
    std::fs::write(to.join("a.txt"), "kept").unwrap();
    let job = job_on(JobKind::Copy, &[&from.join("a.txt")], &to);
    *job.always.lock().unwrap() = Some(Answer::Skip);
    run(&job);

    let view = job.view().clone();
    let kept = std::fs::read_to_string(to.join("a.txt")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(view.state, JobState::Done, "{:?}", view.errors);
    assert!(view.errors.is_empty(), "{:?}", view.errors);
    assert_eq!(kept, "kept", "the file that was there was overwritten");
    assert!(view.made.is_empty(), "{:?}", view.made);
    assert_eq!(
        (view.files_done, view.bytes_done),
        (1, 6),
        "the skipped source counts as done"
    );
}

/// Replace copies over the name that is taken, after making a read-only file writable.
#[test]
fn replacing_a_read_only_file_copies_over_it_and_makes_it_writable() {
    let dir = std::env::temp_dir().join(format!("glint-queue-replace-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(&from).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    std::fs::write(from.join("a.txt"), "source").unwrap();
    let target = to.join("a.txt");
    std::fs::write(&target, "kept").unwrap();
    let mut permissions = std::fs::metadata(&target).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&target, permissions).unwrap();
    let job = job_on(JobKind::Copy, &[&from.join("a.txt")], &to);
    *job.always.lock().unwrap() = Some(Answer::Replace);
    run(&job);

    let view = job.view().clone();
    let replaced = std::fs::read_to_string(&target).unwrap_or_default();
    let writable = !std::fs::metadata(&target).unwrap().permissions().readonly();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(view.state, JobState::Done, "{:?}", view.errors);
    assert!(view.errors.is_empty(), "{:?}", view.errors);
    assert_eq!(replaced, "source", "the file was not replaced");
    assert!(writable, "the replaced file is still read-only");
}

/// Once every numbered name is taken, `free_name` hands out nothing rather than a taken name.
#[test]
fn free_name_hands_out_no_taken_name_once_every_number_is_taken() {
    let dir = std::env::temp_dir().join(format!("glint-queue-free-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a.txt");
    std::fs::write(&path, "").unwrap();
    let planned: HashSet<String> = (2..10_000).map(|n| key(&dir.join(format!("a ({n}).txt")))).collect();
    let free = free_name(&path, |name| planned.contains(name));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(free, None);
}

/// A folder for a test of the queue, empty, with a `from` and a `to` in it.
fn from_and_to(test: &str) -> (PathBuf, PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("glint-queue-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(&from).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    (dir, from, to)
}

#[test]
fn an_item_moved_within_its_drive_has_the_rights_of_its_new_folder() {
    use glint_win::security::inheritance::FolderRights;
    let (dir, from, to) = from_and_to("rights");
    // Guests may read what is in the one, and Users what is in the other.
    icacls(&from, &["/grant", "*S-1-5-32-546:(OI)(CI)R"]);
    icacls(&to, &["/grant", "*S-1-5-32-545:(OI)(CI)R"]);
    let item = from.join("item");
    std::fs::create_dir(&item).unwrap();
    std::fs::write(item.join("file"), "kept").unwrap();
    let job = job_on(JobKind::Move, &[&item], &to);
    run(&job);
    let moved = to.join("item");
    let same =
        |folder: &Path, path: &Path, is_dir| FolderRights::of(folder).unwrap().leave_as_is(path, is_dir).unwrap();
    assert_eq!(job.view().errors, []);
    assert!(!item.exists() && same(&to, &moved, true) && same(&moved, &moved.join("file"), false));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_copied_folder_is_hidden_and_read_only_as_its_original_is() {
    use glint_model::entries::attr::{HIDDEN, READONLY};
    use glint_win::files::{attributes, set_attributes};
    let (dir, from, to) = from_and_to("look");
    let album = from.join("album");
    std::fs::create_dir(&album).unwrap();
    std::fs::write(album.join("song"), "kept").unwrap();
    set_attributes(&album, HIDDEN | READONLY).unwrap();
    run(&job_on(JobKind::Copy, &[&album], &to));
    let copy = to.join("album");
    assert_eq!(std::fs::read(copy.join("song")).unwrap(), b"kept");
    assert_eq!(attributes(&copy).unwrap() & (HIDDEN | READONLY), HIDDEN | READONLY);
    // A move takes the read-only folder away once it is empty, here by a copy, as the name is taken.
    set_attributes(&copy, 0).unwrap();
    std::fs::remove_file(copy.join("song")).unwrap();
    run(&job_on(JobKind::Move, &[&album], &to));
    assert!(!album.exists() && copy.join("song").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn replacing_a_hidden_file_copies_over_it() {
    use glint_model::entries::attr::{HIDDEN, SYSTEM};
    let (dir, from, to) = from_and_to("hidden");
    let (source, taken) = (from.join("a"), to.join("a"));
    std::fs::write(&source, "new").unwrap();
    std::fs::write(&taken, "old").unwrap();
    glint_win::files::set_attributes(&taken, HIDDEN | SYSTEM).unwrap();
    let job = job_on(JobKind::Copy, &[&source], &to);
    *job.always.lock().unwrap() = Some(Answer::Replace);
    run(&job);
    assert_eq!(job.view().errors, []);
    assert_eq!(std::fs::read(&taken).unwrap(), b"new");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Runs a job of `kind` on `sources` into `to` that answers every taken name with `answer`, and gives how it ended.
fn answered(kind: JobKind, sources: &[&Path], to: &Path, answer: Answer) -> JobView {
    let job = job_on(kind, sources, to);
    *job.always.lock().unwrap() = Some(answer);
    run(&job);
    job.view.into_inner().unwrap()
}

/// The names in `folder`.
fn names_in(folder: &Path) -> Vec<String> {
    let found = std::fs::read_dir(folder).unwrap();
    let mut names: Vec<String> = found.map(|found| into_text(found.unwrap().file_name())).collect();
    names.sort();
    names
}

/// Changes the date of the file at `path` to `seconds` after 1970.
fn change_date(path: &Path, seconds: u64) {
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(seconds))
        .unwrap();
}

/// A file that can't be replaced stays as it was, read-only and all, and nothing of its copy stays.
#[test]
fn a_file_that_couldnt_be_replaced_is_still_there() {
    use std::os::windows::fs::OpenOptionsExt;
    let (dir, from, to) = from_and_to("replace-fails");
    for (name, size) in [("small", 5), ("big", usize_from_u64(SMALL_FILE))] {
        let (source, taken) = (from.join(name), to.join(name));
        std::fs::write(&source, vec![7; size]).unwrap();
        std::fs::write(&taken, "old").unwrap();
        glint_win::files::set_attributes(&taken, 1).unwrap();
        // First the source is in use, then the file to replace.
        for in_use in [&source, &taken] {
            let open = std::fs::File::options().read(true).share_mode(0).open(in_use).unwrap();
            let view = answered(JobKind::Copy, &[&source], &to, Answer::Replace);
            drop(open);
            assert_eq!(view.errors.len(), 1, "{:?}", view.errors);
            assert_eq!(view.made, []);
            assert_eq!(std::fs::read(&taken).unwrap(), b"old");
            assert_eq!(glint_win::files::attributes(&taken).unwrap() & 1, 1);
        }
        glint_win::files::set_attributes(&taken, 0).unwrap();
        // A move that couldn't replace it leaves the original too.
        let open = std::fs::File::options().read(true).share_mode(0).open(&taken).unwrap();
        answered(JobKind::Move, &[&source], &to, Answer::Replace);
        drop(open);
        assert!(source.exists());
    }
    assert_eq!(names_in(&to), ["big", "small"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_replaced_file_keeps_its_rights() {
    let (dir, from, to) = from_and_to("kept-rights");
    let (source, taken) = (from.join("a"), to.join("a"));
    std::fs::write(&source, "new").unwrap();
    std::fs::write(&taken, "old").unwrap();
    icacls(&taken, &["/grant", "*S-1-5-32-546:R"]);
    let rights = || {
        let said = std::process::Command::new("icacls").arg(&taken).output().unwrap();
        String::from_utf8_lossy(&said.stdout).into_owned()
    };
    let before = rights();
    let view = answered(JobKind::Copy, &[&source], &to, Answer::Replace);
    assert_eq!(view.errors, []);
    assert_eq!(std::fs::read(&taken).unwrap(), b"new");
    assert_eq!(rights(), before);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn only_a_file_changed_later_replaces_one_when_asked_so() {
    let (dir, from, to) = from_and_to("newer");
    // Older, just as old, and newer than the file there.
    for (name, seconds) in [("older", 990), ("same", 1001), ("newer", 1010)] {
        for (folder, text, seconds) in [(&from, "new", seconds), (&to, "old", 1000)] {
            std::fs::write(folder.join(name), text).unwrap();
            change_date(&folder.join(name), seconds);
        }
    }
    let sources = ["older", "same", "newer"].map(|name| from.join(name));
    let view = answered(
        JobKind::Move,
        &sources.each_ref().map(PathBuf::as_path),
        &to,
        Answer::Newer,
    );
    assert_eq!((view.state, view.files_done), (JobState::Done, 3), "{:?}", view.errors);
    let there = ["older", "same", "newer"].map(|name| std::fs::read_to_string(to.join(name)).unwrap());
    assert_eq!(there, ["old", "old", "new"]);
    // What wasn't moved is still where it was.
    assert_eq!(names_in(&from), ["older", "same"]);
    assert_eq!(view.made.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two items of one name in one job: the one that has to give way isn't copied, and a move leaves it where it was.
#[test]
fn of_two_sources_of_one_name_the_one_that_gives_way_stays() {
    for (answer, first_date, stays) in [
        (Answer::Replace, 1, "first"),
        (Answer::Newer, 1, "first"),
        (Answer::Newer, 9_000, "second"),
        (Answer::Skip, 1, "second"),
    ] {
        let (dir, from, to) = from_and_to("one-name");
        for (folder, seconds) in [("first", first_date), ("second", 5_000)] {
            let file = from.join(folder).join("a");
            std::fs::create_dir(from.join(folder)).unwrap();
            std::fs::write(&file, folder).unwrap();
            change_date(&file, seconds);
        }
        let (first, second) = (from.join(r"first\a"), from.join(r"second\a"));
        let view = answered(JobKind::Copy, &[&first, &second], &to, answer);
        let copied = std::fs::read_to_string(to.join("a")).unwrap();
        assert_ne!(copied, stays, "{answer:?}");
        assert_eq!((view.files_done, view.made.len()), (2, 1), "{answer:?}");
        assert!(first.exists() && second.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A file that has come to a name since the job looked is never written over.
#[test]
fn nothing_is_copied_over_a_file_the_job_didnt_ask_about() {
    let (dir, from, to) = from_and_to("came");
    for size in [5, SMALL_FILE] {
        let (source, there) = (from.join("a"), to.join("a"));
        std::fs::write(&source, vec![7; usize_from_u64(size)]).unwrap();
        std::fs::write(&there, "came").unwrap();
        assert!(copy_plain(&source, &there).is_err());
        assert!(
            copy_file(
                &source,
                &there,
                &quiet(),
                &AtomicU64::new(0),
                0,
                &Pace::new(0, Instant::now())
            )
            .is_err()
        );
        assert_eq!(std::fs::read(&there).unwrap(), b"came");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A job between drives of these names.
fn between(id: u64, drives: &[&str]) -> Arc<Job> {
    let job = quiet();
    job.view().id = id;
    *job.drives() = drives
        .iter()
        .map(|id| Drive {
            id: (*id).into(),
            at_once: 1,
        })
        .collect();
    Arc::new(job)
}

#[test]
fn jobs_that_share_no_drive_run_together_and_the_others_in_order() {
    let mut queue = Queue::default();
    for job in [
        between(1, &["a", "b"]),
        between(2, &["b", "c"]),
        between(3, &["c", "d"]),
        between(4, &["e"]),
        between(5, &["a"]),
    ] {
        queue.waiting.push_back(job.view().id);
        queue.jobs.push(job);
    }
    let ids = |jobs: &[Arc<Job>]| -> Vec<u64> { jobs.iter().map(|job| job.view().id).collect() };
    // The third has a free drive, but would go before the second, which waits longer for it.
    assert_eq!(ids(&queue.take_ready()), [1, 4]);
    assert_eq!(ids(&queue.take_ready()), [0; 0]);
    queue.running.retain(|job| job.view().id != 1);
    assert_eq!(ids(&queue.take_ready()), [2, 5]);
    assert_eq!(queue.waiting, [3]);
    // One that was cancelled as it waited holds nobody up.
    queue.running.clear();
    queue.waiting = [2, 3].into();
    queue.jobs.retain(|job| job.view().id != 2);
    assert_eq!(ids(&queue.take_ready()), [3]);
}

#[test]
fn the_queue_is_at_a_drive_until_its_last_job_there_has_ended() {
    let drive = |id: &str| Drive {
        id: id.into(),
        at_once: 1,
    };
    let queue = Queue {
        jobs: vec![between(1, &["a", "b"]), between(2, &["b"])],
        ..Queue::default()
    };
    let states = |first, second| {
        queue.jobs[0].view().state = first;
        queue.jobs[1].view().state = second;
        ["a", "b", "c"].map(|id| queue.is_at(&drive(id)))
    };
    assert_eq!(states(JobState::Copying, JobState::Waiting), [true, true, false]);
    assert_eq!(states(JobState::Done, JobState::Paused), [false, true, false]);
    assert_eq!(states(JobState::Failed, JobState::Cancelled), [false; 3]);
}

#[test]
fn a_drive_is_kept_in_the_pc_while_a_copy_is_at_it() {
    let Some(disk) = glint_win::removal::testing::TestDisk::new() else {
        return;
    };
    let kept = keep_in([disk.root().join("a").as_path(), Path::new(r"\\server\share\b")]);
    assert_eq!(kept.len(), 1);
    assert_eq!(disk.remove().unwrap_err().kind(), io::ErrorKind::ResourceBusy);
    drop(kept);
    disk.remove_once_free().unwrap();
}

#[test]
fn the_pc_is_kept_awake_only_while_a_job_is_at_work() {
    let job = quiet();
    let awake = |state: JobState| {
        job.set(|view| view.state = state);
        job.awake.lock().unwrap().is_some()
    };
    for (state, expected) in [
        (JobState::Waiting, false),
        (JobState::Planning, true),
        (JobState::Copying, true),
        (JobState::Asking, false),
        (JobState::WithWindows, true),
        (JobState::Paused, false),
        (JobState::Checking, true),
        (JobState::Done, false),
    ] {
        assert_eq!(awake(state), expected, "{state:?}");
    }
}

/// What Windows does more to than copy is Windows', also when it is found only as the files are listed.
#[test]
fn a_job_taken_over_from_windows_gives_it_back_when_it_has_something_special() {
    let (dir, from, to) = from_and_to("special");
    let (elsewhere, folder) = (dir.join("elsewhere"), from.join("folder"));
    std::fs::create_dir(&elsewhere).unwrap();
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("a"), "a").unwrap();
    glint_win::files::make_junction(&folder.join("link"), &elsewhere).unwrap();
    let job = job_on(JobKind::Copy, &[&folder], &to);
    job.view().taken_over = true;
    run(&job);
    let view = job.view().clone();
    assert_eq!((view.state, &view.errors[..]), (JobState::Done, &[][..]));
    assert_eq!(view.made.len(), 1);
    assert_eq!(std::fs::read(to.join(r"folder\a")).unwrap(), b"a");
    // Glint alone would have left the link out.
    assert!(to.join(r"folder\link").exists());
    assert!(job.is_over_with());
    let _ = std::fs::remove_dir(folder.join("link"));
    let _ = std::fs::remove_dir(to.join(r"folder\link"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn windows_tries_again_what_couldnt_be_copied() {
    use std::os::windows::fs::OpenOptionsExt;
    for kind in [JobKind::Copy, JobKind::Move] {
        let (dir, from, to) = from_and_to("again");
        let folder = from.join("folder");
        std::fs::create_dir(&folder).unwrap();
        for name in ["free", "in use"] {
            std::fs::write(folder.join(name), name).unwrap();
        }
        // There already, so that a move goes file by file.
        std::fs::create_dir(to.join("folder")).unwrap();
        let in_use = folder.join("in use");
        let open = std::fs::File::options().read(true).share_mode(0).open(&in_use).unwrap();
        let job = job_on(kind, &[&folder], &to);
        run(&job);
        let view = job.view().clone();
        assert_eq!((view.state, view.errors.len(), view.again), (JobState::Done, 1, 1));
        assert!(!job.is_over_with());
        drop(open);
        by_windows::start_again(&job);
        run(&job);
        let view = job.view().clone();
        assert_eq!((view.state, &view.errors[..]), (JobState::Done, &[][..]));
        assert_eq!(view.made.len(), 1, "Undo is for what was made now");
        assert_eq!(std::fs::read(to.join(r"folder\in use")).unwrap(), b"in use");
        assert_eq!(folder.exists(), kind == JobKind::Copy);
        assert!(job.again().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// The speed of a big file is told as it is copied, not once it is whole.
#[test]
fn the_speed_is_that_of_the_last_second() {
    let start = Instant::now();
    let after = |seconds: u64| start + Duration::from_secs(seconds);
    let pace = Pace::new(500, start);
    assert_eq!(pace.speed(700, start), None);
    assert_eq!(pace.speed(2_500, after(2)), Some(1_000.0));
    assert_eq!(pace.speed(2_600, after(2)), None);
    assert_eq!(pace.speed(2_600, after(3)), Some(100.0));
}

/// Windows drops a dot or a space at the end of a name in a plain path: a move of "report." deleted the "report" beside it.
#[test]
fn a_move_of_a_name_that_ends_in_a_dot_leaves_the_file_beside_it() {
    for (name, verify) in [("report.", false), ("report.", true), ("report ", false)] {
        let (dir, from, to) = from_and_to("loose-move");
        std::fs::write(from.join("report"), "another").unwrap();
        std::fs::write(exact_path(&from.join(name)), "this one").unwrap();
        // The name is taken, so it is copied and then deleted, as between two drives.
        std::fs::write(exact_path(&to.join(name)), "old").unwrap();
        let job = job_on(JobKind::Move, &[&from.join(name)], &to);
        *job.always.lock().unwrap() = Some(Answer::Replace);
        job.set(|v| v.verify = verify);
        run(&job);

        let errors = job.view().errors.len();
        let there = std::fs::read_to_string(exact_path(&to.join(name))).unwrap();
        let (left, went) = (names_in(&from), names_in(&to));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!((errors, there.as_str()), (0, "this one"));
        assert_eq!((left, went), (vec!["report".into()], vec![name.into()]), "{verify}");
    }
}

/// The queue took such a name for free, or asked about the file beside it.
#[test]
fn a_taken_name_that_ends_in_a_dot_is_asked_about() {
    let (dir, from, to) = from_and_to("loose-taken");
    let (mine, there) = (from.join("report."), to.join("report."));
    std::fs::write(exact_path(&mine), "mine").unwrap();
    std::fs::write(exact_path(&there), "there").unwrap();
    let job = job_on(JobKind::Copy, &[&mine], &to);
    *job.always.lock().unwrap() = Some(Answer::Skip);
    run(&job);
    let kept = std::fs::read_to_string(exact_path(&there)).unwrap();
    let went = names_in(&to);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!((went, kept.as_str()), (vec!["report.".into()], "there"));
}

/// A folder "Vol. 1." became an empty "Vol. 1", and none of its files was copied. A move also took the empty folders out of
/// the "Vol. 1" beside it.
#[test]
fn a_folder_whose_name_ends_in_a_dot_goes_whole() {
    for (kind, is_there) in [(JobKind::Copy, false), (JobKind::Copy, true), (JobKind::Move, true)] {
        let (dir, from, to) = from_and_to("loose-folder");
        let volume = from.join("Vol. 1.");
        std::fs::create_dir_all(from.join("Vol. 1").join("empty")).unwrap();
        std::fs::create_dir_all(exact_path(&volume.join("notes "))).unwrap();
        std::fs::write(exact_path(&volume.join("notes ").join("a.txt")), "text").unwrap();
        if is_there {
            std::fs::create_dir_all(exact_path(&to.join("Vol. 1."))).unwrap();
        }
        let job = job_on(kind, &[&volume], &to);
        run(&job);

        let errors = job.view().errors.len();
        let there = std::fs::read_to_string(exact_path(&to.join("Vol. 1.").join("notes ").join("a.txt")));
        let beside = from.join("Vol. 1").join("empty").is_dir();
        let (left, went) = (names_in(&from), names_in(&to));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!((errors, there.ok().as_deref()), (0, Some("text")), "{kind:?}");
        assert!(beside, "{kind:?}: the folder beside it is as it was");
        assert_eq!(went, ["Vol. 1."]);
        let stay = if kind == JobKind::Move { 1 } else { 2 };
        assert_eq!(left.len(), stay, "{kind:?}: {left:?}");
    }
}

/// Whoever follows a move goes where the item went, and stays with what couldn't go.
#[test]
fn a_move_names_a_folder_as_gone_only_when_nothing_stayed_in_it() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let (dir, from, to) = from_and_to("went");
    for name in ["album\\a", "album\\open", "notes\\n"] {
        let file = from.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "kept").unwrap();
    }
    // Both names are taken there, so their files are copied one by one.
    std::fs::create_dir(to.join("album")).unwrap();
    std::fs::create_dir(to.join("notes")).unwrap();
    // FILE_SHARE_READ: it can be copied, and not deleted.
    let mut options = std::fs::OpenOptions::new();
    let open = options.read(true).share_mode(1).open(from.join("album\\open")).unwrap();
    let job = job_on(JobKind::Move, &[&from.join("album"), &from.join("notes")], &to);
    run(&job);
    drop(open);
    let _ = std::fs::remove_dir_all(&dir);
    let view = told(&job);
    let pair = |name: &str| Made {
        from: into_text(from.join(name)),
        to: into_text(to.join(name)),
    };
    assert_eq!(view.went, [pair("album\\a"), pair("notes")]);
    assert_eq!((view.made.len(), view.failures(FailureKind::NotDone)), (2, 1));
}
