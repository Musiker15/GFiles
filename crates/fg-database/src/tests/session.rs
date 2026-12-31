use super::*;
use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::sync::mpsc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::Thread;
use std::time::{Duration, Instant};

/// Waits for `future` on this thread.
fn wait<F: Future>(future: F) -> F::Output {
    struct Unpark(Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let mut future = pin!(future);
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut Context::from_waker(&waker)) {
            return output;
        }
        std::thread::park();
    }
}

const ENDLESS: &str = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT max(i) FROM n";

#[test]
fn a_question_nobody_waits_for_ends_and_the_next_is_answered() {
    let folder = Folder::new();
    let (_other, _) = folder.made(&["CREATE TABLE t(a)", "INSERT INTO t VALUES (1)"]);
    let session = wait(Session::open(&folder.path(), false)).expect("the database");
    let (began, begins) = mpsc::channel();
    let (ended, ends) = mpsc::channel();
    let endless = session.ask(move |open| {
        began.send(()).ok();
        let said = open.connection.rows(ENDLESS, &[]);
        ended.send(said.clone().map(|_| ())).ok();
        said
    });
    begins.recv().expect("it runs");
    // It may still be before its first step, where an interruption has nothing to end.
    std::thread::sleep(Duration::from_millis(100));
    // One that didn't begin yet is never begun.
    let (never, none) = mpsc::channel();
    drop(session.ask(move |_| {
        never.send(()).ok();
        Ok(())
    }));
    drop(endless);
    let said = ends.recv_timeout(Duration::from_secs(10)).expect("it ends");
    assert_eq!(said.expect_err("it was ended").kind, Kind::Stopped);
    let count = wait(session.ask(|open| open.count(&table(open, "t"), &[])));
    assert_eq!(count, Ok(1));
    assert!(none.recv().is_err());
}

#[test]
fn one_that_goes_to_the_end_does_so_without_anyone_waiting() {
    let folder = Folder::new();
    let (_other, _) = folder.made(&[]);
    let session = wait(Session::open(&folder.path(), false)).expect("the database");
    let (done, is_done) = mpsc::channel();
    let answer = session.ask(move |_| {
        std::thread::sleep(Duration::from_millis(50));
        done.send(()).ok();
        Ok(())
    });
    drop(answer.to_the_end());
    is_done.recv_timeout(Duration::from_secs(10)).expect("it was done");
}

#[test]
fn the_file_is_free_once_the_session_is_gone() {
    let folder = Folder::new();
    let (other, _) = folder.made(&["PRAGMA journal_mode = wal", "CREATE TABLE t(a)"]);
    drop(other);
    let session = wait(Session::open(&folder.path(), false)).expect("the database");
    let kept = session.ask(|open| open.catalog()).to_the_end();
    assert_eq!(wait(kept).expect("what is in it").tables.len(), 1);
    drop(session);
    let since = Instant::now();
    while std::fs::remove_file(folder.path()).is_err() {
        assert!(since.elapsed() < Duration::from_secs(10), "it is still open");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(names_in(&folder.0), Vec::<String>::new(), "nothing is left beside it");
}

#[test]
fn what_another_program_writes_is_seen_and_told() {
    let folder = Folder::new();
    for log in ["delete", "wal"] {
        let _ = std::fs::remove_file(folder.path());
        let (other, open) = folder.made(&[&format!("PRAGMA journal_mode = {log}"), "CREATE TABLE t(a)"]);
        let t = table(&open, "t");
        let before = open.version().expect("a number");
        assert_eq!(open.version(), Ok(before));
        run(&other, &["INSERT INTO t VALUES (1)"]);
        assert_ne!(open.version(), Ok(before), "{log}");
        assert_eq!(open.count(&t, &[]), Ok(1), "{log}");
        assert!(!open.is_frozen());
        assert!(open.connection.run("DELETE FROM t", &[]).is_err(), "it is only read");
        drop((open, other));
    }
}

#[test]
fn what_is_none_or_is_gone_says_so() {
    let folder = Folder::new();
    std::fs::write(folder.path(), "a text, and no database at all".repeat(40)).expect("a file");
    let said = wait(Session::open(&folder.path(), false)).err().expect("it is none");
    assert_eq!(said.kind, Kind::NoDatabase);
    let said = wait(Session::open(&folder.0.join("gone.db"), false))
        .err()
        .expect("it is gone");
    assert_eq!(said.kind, Kind::CannotOpen);
    assert_eq!(names_in(&folder.0), ["a base.db"]);
}
