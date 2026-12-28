//! Drives let go when Windows wants to take one away, as when it is ejected.
//!
//! The index keeps a drive open to follow its journal, and Windows ejects no drive on which something is open. Windows
//! asks first, and waits for the answer: until then the index is saved and everything open on the drive is closed.

use super::stop::StopShared;
use glint_win::removal::{Removal, RemovalNotice};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How long Windows is kept waiting for a drive to be let go. It waits that long, and the user does too. A drive not let
/// go by then stays, as something on it is open.
const LONGEST_ANSWER: Duration = Duration::from_secs(20);

/// How long a drive that was let go waits to hear whether it goes or stays, before it is looked for again.
const LONGEST_SILENCE: Duration = Duration::from_mins(1);

/// How often a wait for that looks whether the service stops.
const LOOK: Duration = Duration::from_millis(200);

/// Where a drive stands with Windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Stand {
    #[default]
    Here,
    /// Somebody wants it gone, or for itself.
    Wanted,
    Gone,
}

#[derive(Debug, Default)]
struct State {
    stand: Stand,
    /// How many have something open on the drive ([`Hold`]).
    holds: usize,
}

/// A drive that may be taken away, as those see it who have something open on it.
#[derive(Debug, Default)]
pub(super) struct Drive {
    state: Mutex<State>,
    changed: Condvar,
}

/// How it went with a drive that was wanted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    Stays,
    Gone,
    /// The service stops, and nobody asks any more.
    Stopped,
}

/// Something may be open on the drive as long as this lives.
#[derive(Debug)]
pub(super) struct Hold<'a>(&'a Drive);

impl Drop for Hold<'_> {
    fn drop(&mut self) {
        self.0.state().holds -= 1;
        self.0.changed.notify_all();
    }
}

impl Drive {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Leave to have something open on the drive, until what it gives is dropped. None while Windows wants it, and once
    /// it is gone.
    pub(super) fn hold(&self) -> Option<Hold<'_>> {
        let mut state = self.state();
        (state.stand == Stand::Here).then(|| {
            state.holds += 1;
            Hold(self)
        })
    }

    /// Whether everything open on the drive is to be closed.
    pub(super) fn is_leaving(&self) -> bool {
        self.state().stand != Stand::Here
    }

    /// What Windows says. `wake` wakes those that sleep with something open. When the drive is wanted, this returns once
    /// nothing is open any more, or after `patience`.
    fn heard(&self, removal: Removal, patience: Duration, wake: impl Fn()) {
        let stand = match removal {
            Removal::Asked | Removal::LockAsked => Stand::Wanted,
            Removal::Refused | Removal::LockOver => Stand::Here,
            Removal::Gone => Stand::Gone,
        };
        let mut state = self.state();
        if state.stand == Stand::Gone {
            return;
        }
        state.stand = stand;
        self.changed.notify_all();
        if stand == Stand::Here {
            return;
        }
        drop(state);
        wake();
        if stand == Stand::Wanted {
            drop(
                self.changed
                    .wait_timeout_while(self.state(), patience, |state| state.holds > 0)
                    .unwrap_or_else(PoisonError::into_inner),
            );
        }
    }

    /// Waits until it is known whether the drive stays. After `silence` it counts as staying: whoever opens it then finds
    /// out.
    pub(super) fn outcome(&self, stopped: impl Fn() -> bool, silence: Duration) -> Outcome {
        let until = Instant::now() + silence;
        let mut state = self.state();
        loop {
            match state.stand {
                Stand::Here => return Outcome::Stays,
                Stand::Gone => return Outcome::Gone,
                Stand::Wanted if stopped() => return Outcome::Stopped,
                Stand::Wanted if Instant::now() >= until => state.stand = Stand::Here,
                Stand::Wanted => {
                    state = self
                        .changed
                        .wait_timeout(state, LOOK)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0;
                }
            }
        }
    }

    /// [`Drive::outcome`] with the time the service gives it.
    pub(super) fn settled(&self, stop: &StopShared) -> Outcome {
        self.outcome(|| stop.is_set(), LONGEST_SILENCE)
    }
}

/// Has `drive`, the one with this `letter`, hear what Windows says of it, and those that sleep in `stop` woken when it is
/// wanted. None when Windows tells nothing.
pub(super) fn listen(drive: &Arc<Drive>, letter: char, stop: Arc<StopShared>) -> Option<RemovalNotice> {
    let root = format!("{letter}:\\");
    let root = Path::new(&root);
    // Programs that check a drive want it for themselves too. In a disk that can't be ejected, the index stays.
    let usb = glint_win::volumes::is_usb(root).unwrap_or(false);
    let drive = drive.clone();
    RemovalNotice::of(root, move |removal| {
        if usb || !matches!(removal, Removal::LockAsked | Removal::LockOver) {
            drive.heard(removal, LONGEST_ANSWER, || stop.poke(super::stop::poke_bit(letter)));
        }
    })
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::thread;

    const PATIENCE: Duration = Duration::from_secs(20);

    #[test]
    fn the_answer_waits_until_nothing_is_open() {
        let drive = Arc::new(Drive::default());
        let (first, second) = (drive.hold().unwrap(), drive.hold().unwrap());
        let (woken, wakes) = mpsc::channel();
        let (answered, answer) = mpsc::channel();
        let asked = drive.clone();
        thread::spawn(move || {
            asked.heard(Removal::Asked, PATIENCE, || woken.send(()).unwrap());
            answered.send(()).unwrap();
        });
        wakes.recv_timeout(PATIENCE).unwrap();
        assert!(drive.is_leaving());
        assert!(drive.hold().is_none(), "nothing new is opened meanwhile");
        drop(first);
        assert!(answer.recv_timeout(Duration::from_millis(200)).is_err(), "one is open");
        drop(second);
        answer.recv_timeout(PATIENCE).unwrap();
    }

    #[test]
    fn a_drive_that_isnt_let_go_in_time_keeps_nobody_waiting() {
        let drive = Drive::default();
        let _held = drive.hold().unwrap();
        let started = Instant::now();
        drive.heard(Removal::Asked, Duration::from_millis(50), || {});
        assert!(started.elapsed() < PATIENCE);
        // Windows refuses then, and says so.
        drive.heard(Removal::Refused, PATIENCE, || {});
        assert!(!drive.is_leaving() && drive.hold().is_some());
    }

    #[test]
    fn a_drive_stays_or_goes_and_a_silent_one_is_looked_for() {
        let short = Duration::from_millis(50);
        for (said, outcome) in [
            (Removal::Refused, Outcome::Stays),
            (Removal::LockOver, Outcome::Stays),
            (Removal::Gone, Outcome::Gone),
        ] {
            let drive = Drive::default();
            drive.heard(Removal::Asked, PATIENCE, || {});
            assert_eq!(drive.outcome(|| true, PATIENCE), Outcome::Stopped);
            drive.heard(said, PATIENCE, || {});
            assert_eq!(drive.outcome(|| false, PATIENCE), outcome, "{said:?}");
        }
        let drive = Drive::default();
        drive.heard(Removal::LockAsked, PATIENCE, || {});
        assert_eq!(drive.outcome(|| false, short), Outcome::Stays);
        assert!(drive.hold().is_some());
        // Pulled out, it isn't asked for first, and never comes back as this one.
        drive.heard(Removal::Gone, PATIENCE, || {});
        drive.heard(Removal::LockOver, PATIENCE, || {});
        assert_eq!(drive.outcome(|| false, short), Outcome::Gone);
        assert!(drive.hold().is_none());
    }
}
