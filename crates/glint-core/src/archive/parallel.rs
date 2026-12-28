//! Work shared out to several threads whose results are taken one after another, in the order the work was given out:
//! an archive is packed on every core, and written front to back all the same.

use std::collections::BTreeMap;
use std::sync::mpsc::channel;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;

/// The most threads one archive is packed on. More would wait for the one that writes.
const MOST: usize = 32;

/// How many threads pack an archive on this PC: one for each core.
pub(super) fn cores() -> usize {
    thread::available_parallelism().map_or(1, usize::from).min(MOST)
}

/// How far the results are taken, for the threads not to run ahead of whoever takes them.
#[derive(Default)]
struct Gate {
    /// How many results are taken, and whether no more are wanted.
    state: Mutex<(usize, bool)>,
    moved: Condvar,
}

impl Gate {
    fn state(&self) -> MutexGuard<'_, (usize, bool)> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits until fewer than `ahead` results before number `n` are still to be taken. False when no more are wanted.
    fn wait_for(&self, n: usize, ahead: usize) -> bool {
        let state = self
            .moved
            .wait_while(self.state(), |(taken, ended)| !*ended && n >= *taken + ahead)
            .unwrap_or_else(PoisonError::into_inner);
        !state.1
    }

    fn take(&self) {
        self.state().0 += 1;
        self.moved.notify_all();
    }

    fn end(&self) {
        self.state().1 = true;
        self.moved.notify_all();
    }
}

/// Ends the work when it goes, so that a thread that panics, and a result that can't be taken, leave no other thread
/// waiting for ever.
struct EndsWork<'a> {
    gate: &'a Gate,
    /// Whether it ends the work only when the thread panics.
    on_panic: bool,
}

impl Drop for EndsWork<'_> {
    fn drop(&mut self) {
        if !self.on_panic || thread::panicking() {
            self.gate.end();
        }
    }
}

/// What gives out the work, and how much of it is given out.
struct Queue<N> {
    next: N,
    given: usize,
    empty: bool,
}

/// Does each piece of work that `next` gives, on `threads` threads, and hands what comes of it to `take` on the calling
/// thread, in the order `next` gave the pieces. `next` runs on one thread at a time, so what it reads is read in order.
/// It is asked no further ahead than twice the threads, and never again once it gave nothing.
///
/// # Errors
///
/// What `take` fails with, which ends the work.
///
/// # Panics
///
/// When a thread panicked.
pub(super) fn in_order<J: Send, T: Send, E>(
    threads: usize,
    next: impl FnMut() -> Option<J> + Send,
    work: impl Fn(J) -> T + Sync,
    mut take: impl FnMut(T) -> Result<(), E>,
) -> Result<(), E> {
    let threads = threads.max(1);
    let gate = Gate::default();
    let queue = Mutex::new(Queue {
        next,
        given: 0,
        empty: false,
    });
    let (sender, results) = channel();
    thread::scope(|scope| {
        // Before the threads: should one not start, those that did are told to end.
        let _ends = EndsWork {
            gate: &gate,
            on_panic: false,
        };
        for _ in 0..threads {
            let (sender, gate, queue, work) = (sender.clone(), &gate, &queue, &work);
            scope.spawn(move || {
                let _ends = EndsWork { gate, on_panic: true };
                // The window and what else runs on this PC come first. Refused, it is only less polite.
                let _ = glint_win::thread::below_normal_priority();
                loop {
                    let (number, piece) = {
                        let mut queue = queue.lock().unwrap_or_else(PoisonError::into_inner);
                        if queue.empty || !gate.wait_for(queue.given, threads * 2) {
                            return;
                        }
                        let Some(piece) = (queue.next)() else {
                            queue.empty = true;
                            return;
                        };
                        queue.given += 1;
                        (queue.given - 1, piece)
                    };
                    if sender.send((number, work(piece))).is_err() {
                        return;
                    }
                }
            });
        }
        drop(sender);
        let mut early = BTreeMap::new();
        let mut wanted = 0;
        for (number, result) in results {
            early.insert(number, result);
            while let Some(result) = early.remove(&wanted) {
                take(result)?;
                wanted += 1;
                gate.take();
            }
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::convert::Infallible;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    #[test]
    fn the_results_come_in_the_order_the_work_was_given_out() {
        for threads in [0, 1, 3, 16] {
            let mut numbers = 0..200u64;
            let mut got = Vec::new();
            let done: Result<(), Infallible> = in_order(
                threads,
                || numbers.next(),
                |n| {
                    // The first of each ten takes longest.
                    thread::sleep(Duration::from_micros(if n % 10 == 0 { 900 } else { 10 }));
                    n * 2
                },
                |n| {
                    got.push(n);
                    Ok(())
                },
            );
            assert_eq!(done, Ok(()));
            assert_eq!(got, (0..200).map(|n| n * 2).collect::<Vec<_>>(), "{threads} threads");
        }
    }

    #[test]
    fn no_more_work_is_given_out_than_can_be_taken_soon() {
        let given = AtomicUsize::new(0);
        let mut taken = 0;
        let mut most_ahead = 0;
        let done: Result<(), Infallible> = in_order(
            4,
            || {
                let n = given.fetch_add(1, Ordering::SeqCst);
                (n < 100).then_some(n)
            },
            |n| n,
            |_| {
                thread::sleep(Duration::from_millis(1));
                most_ahead = most_ahead.max(given.load(Ordering::SeqCst) - taken);
                taken += 1;
                Ok(())
            },
        );
        assert_eq!((done, taken), (Ok(()), 100));
        assert!(most_ahead <= 9, "{most_ahead} pieces were out at once");
    }

    #[test]
    fn a_result_that_cant_be_taken_ends_the_work() {
        let mut given = 0;
        let done = in_order(
            4,
            || {
                given += 1;
                Some(given)
            },
            |n| n,
            |n| if n == 20 { Err("the disk is full") } else { Ok(()) },
        );
        assert_eq!(done, Err("the disk is full"));
        assert!(given <= 30, "{given} pieces were given out");
    }

    #[test]
    fn a_thread_that_panics_ends_the_work_with_its_panic() {
        for in_next in [false, true] {
            let mut given = 0;
            let ended = catch_unwind(AssertUnwindSafe(|| {
                in_order::<_, _, Infallible>(
                    4,
                    || {
                        given += 1;
                        assert!(!in_next || given < 7, "on purpose");
                        Some(given)
                    },
                    |n| assert!(in_next || n != 7, "on purpose"),
                    |()| Ok(()),
                )
            }));
            assert!(ended.is_err());
        }
    }
}
