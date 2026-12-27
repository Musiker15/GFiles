//! The speed limit for copies, which all of them share.

use super::Job;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// A speed, and what it was used for so far.
struct Limit {
    /// The bytes that may be copied in a second. 0 for no limit.
    speed: AtomicU64,
    /// When what was copied so far is paid for: the next bytes wait until then.
    paid: Mutex<Option<Instant>>,
}

/// The one of this process.
static LIMIT: Limit = Limit::new();

/// The longest a wait goes without a look at whether the job was stopped or the limit changed.
const LOOK: Duration = Duration::from_millis(50);

/// Copies go no faster than `speed` bytes a second from now on, those running too. 0 lets them go as fast as they can.
pub fn set_limit(speed: u64) {
    LIMIT.set(speed);
}

/// Whether there is a limit.
pub(crate) fn is_limited() -> bool {
    LIMIT.speed.load(Ordering::SeqCst) != 0
}

/// Counts `bytes`, and waits until those before them are paid for. False once `job` is stopped.
pub(super) fn wait_for(bytes: u64, job: &Job) -> bool {
    LIMIT.wait_for(bytes, job)
}

impl Limit {
    const fn new() -> Self {
        Limit {
            speed: AtomicU64::new(0),
            paid: Mutex::new(None),
        }
    }

    fn set(&self, speed: u64) {
        if self.speed.swap(speed, Ordering::SeqCst) != speed {
            *self.paid.lock().unwrap_or_else(PoisonError::into_inner) = None;
        }
    }

    fn wait_for(&self, bytes: u64, job: &Job) -> bool {
        let speed = self.speed.load(Ordering::SeqCst);
        if speed == 0 {
            return true;
        }
        let turn = {
            let mut paid = self.paid.lock().unwrap_or_else(PoisonError::into_inner);
            let now = Instant::now();
            let turn = paid.map_or(now, |paid| paid.max(now));
            // Bytes that take longer than time goes on wait for no others.
            *paid = Some(turn.checked_add(cost(bytes, speed)).unwrap_or(turn));
            turn
        };
        loop {
            if !job.hold() {
                return false;
            }
            let left = turn.saturating_duration_since(Instant::now());
            if left.is_zero() || self.speed.load(Ordering::SeqCst) != speed {
                return true;
            }
            std::thread::sleep(left.min(LOOK));
        }
    }
}

/// How long `bytes` take at `speed` bytes a second.
fn cost(bytes: u64, speed: u64) -> Duration {
    let nanos = u128::from(bytes) * 1_000_000_000 / u128::from(speed.max(1));
    Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use super::super::JobView;
    use super::*;
    use std::path::PathBuf;

    fn job() -> Job {
        Job::new(JobView::default(), Vec::new(), PathBuf::new())
    }

    #[test]
    fn bytes_cost_the_time_they_take_at_the_limit() {
        assert_eq!(cost(5_000_000, 10_000_000), Duration::from_millis(500));
        assert_eq!(cost(0, 1), Duration::ZERO);
        assert_eq!(cost(u64::MAX, 1), Duration::from_nanos(u64::MAX));
    }

    #[test]
    fn all_copies_together_keep_to_the_limit() {
        let (limit, jobs) = (Limit::new(), [job(), job()]);
        limit.set(1_000_000);
        let start = Instant::now();
        std::thread::scope(|scope| {
            for job in &jobs {
                scope.spawn(|| {
                    for _ in 0..5 {
                        assert!(limit.wait_for(30_000, job));
                    }
                });
            }
        });
        // The last of the ten waits until the nine before it are paid for.
        assert!(start.elapsed() >= Duration::from_millis(265), "{:?}", start.elapsed());
    }

    #[test]
    fn a_wait_ends_when_the_job_is_stopped_or_the_limit_goes() {
        let (limit, stopped, going) = (Limit::new(), job(), job());
        limit.set(1);
        assert!(limit.wait_for(1_000_000, &stopped), "nothing was before it");
        std::thread::scope(|scope| {
            let stopped_wait = scope.spawn(|| limit.wait_for(1, &stopped));
            let going_wait = scope.spawn(|| limit.wait_for(1, &going));
            stopped.steer(|control| control.cancelled = true);
            assert!(!stopped_wait.join().unwrap());
            assert!(!going_wait.is_finished());
            limit.set(0);
            assert!(going_wait.join().unwrap());
        });
    }
}
