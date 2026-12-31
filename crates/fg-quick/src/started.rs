//! What was started from quick search and how often, so that it comes first the next time. Kept in one file with the
//! app's other data. Bookmarks and sums aren't written down.

use glint_model::rank::{Visit, frecency};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::Path;
use std::time::{Duration, Instant};
use std::{fs, io, thread};

/// How many are kept. The one started longest ago goes first.
const MOST: usize = 200;

/// How often each was started, by what Windows knows it by.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Started(BTreeMap<String, Times>);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Times {
    count: u64,
    last: i64,
}

impl Started {
    /// What is in `file`. Nothing for one that isn't there or says something else.
    #[must_use]
    pub fn read(file: &Path) -> Self {
        let read = fs::read(file).ok();
        read.and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// One more start of `id` in `file`, at `now` in ms since the Unix epoch, and what is in it then. Another GFiles may do the
    /// same at the same time.
    ///
    /// # Errors
    ///
    /// When it can't be written.
    pub fn add_in(file: &Path, id: &str, now: i64) -> io::Result<Self> {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        let _alone = alone(&file.with_extension("lock"))?;
        let mut started = Self::read(file);
        started.add(id, now);
        started.write(file)?;
        Ok(started)
    }

    /// Writes it to `file`: beside it first, so that the old one stays until the new one is whole.
    ///
    /// # Errors
    ///
    /// When it can't be written.
    fn write(&self, file: &Path) -> io::Result<()> {
        let beside = file.with_extension("new");
        fs::write(&beside, serde_json::to_vec(self)?)?;
        let written = fs::rename(&beside, file);
        if written.is_err() {
            let _ = fs::remove_file(&beside);
        }
        written
    }

    /// One more start of `id`, at `now` in ms since the Unix epoch.
    pub fn add(&mut self, id: &str, now: i64) {
        let times = self.0.entry(id.to_owned()).or_insert(Times { count: 0, last: now });
        times.count = times.count.saturating_add(1);
        times.last = now;
        while self.0.len() > MOST {
            let oldest = self
                .0
                .iter()
                .min_by_key(|(_, times)| times.last)
                .map(|(id, _)| id.clone());
            let Some(oldest) = oldest else { break };
            self.0.remove(&oldest);
        }
    }

    /// How much `id` is used: how often, and how lately.
    #[must_use]
    pub fn use_of(&self, id: &str, now: i64) -> f64 {
        self.0.get(id).map_or(0., |times| {
            let Times { count, last } = *times;
            frecency(&Visit { count, last }, now)
        })
    }
}

/// Waits until nobody else has `lock`, a file that is there for as long as someone has it open.
///
/// # Errors
///
/// When that takes too long, or the file can't be made.
fn alone(lock: &Path) -> io::Result<fs::File> {
    const DELETE_ON_CLOSE: u32 = 0x0400_0000;
    const WITHIN: Duration = Duration::from_secs(2);
    let until = Instant::now() + WITHIN;
    loop {
        let opened = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .custom_flags(DELETE_ON_CLOSE)
            .open(lock);
        match opened {
            Err(_) if Instant::now() < until => thread::sleep(Duration::from_millis(10)),
            opened => return opened,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_started_more_and_lately_counts_more() {
        const DAY: i64 = 86_400_000;
        let mut started = Started::default();
        for _ in 0..3 {
            started.add("often", 100 * DAY);
        }
        started.add("once", 100 * DAY);
        let now = 100 * DAY + 1;
        assert!(started.use_of("often", now) > started.use_of("once", now));
        assert!(started.use_of("once", now) > started.use_of("once", now + 30 * DAY));
        assert!(started.use_of("never", now).abs() < f64::EPSILON);
    }

    #[test]
    fn it_is_the_same_after_a_start_and_a_broken_file_is_none() {
        let folder = std::env::temp_dir().join(format!("fg-quick-{}", std::process::id()));
        let file = folder.join("started.json");
        Started::add_in(&file, "a", 1).expect("the file");
        let started = Started::add_in(&file, "a", 2).expect("the file once more");
        assert_eq!(started.0["a"], Times { count: 2, last: 2 });
        assert_eq!(Started::read(&file), started);
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&file)
            .expect("the file");
        assert!(Started::add_in(&file, "a", 3).is_err());
        drop(held);
        assert_eq!(Started::read(&file), started, "the old one stays");
        let there = fs::read_dir(&folder).expect("the folder").count();
        assert_eq!(there, 1, "nothing is left beside it");
        fs::write(&file, "{").expect("a broken file");
        assert_eq!(Started::read(&file), Started::default());
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn no_start_is_lost_when_several_write_at_once() {
        let folder = std::env::temp_dir().join(format!("fg-quick-many-{}", std::process::id()));
        let file = folder.join("started.json");
        thread::scope(|scope| {
            for one in ["a", "b", "c", "d"] {
                let file = &file;
                scope.spawn(move || {
                    for now in 0..10 {
                        // On a busy PC the others can have the file for longer than one start waits.
                        let until = Instant::now() + Duration::from_secs(60);
                        while let Err(error) = Started::add_in(file, one, now) {
                            assert!(Instant::now() < until, "a start: {error}");
                        }
                    }
                });
            }
        });
        let counts: Vec<u64> = Started::read(&file).0.values().map(|times| times.count).collect();
        assert_eq!(counts, [10; 4]);
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_oldest_goes_when_there_are_too_many() {
        let mut started = Started::default();
        for n in 0..=MOST {
            started.add(&n.to_string(), i64::try_from(n).expect("a small number"));
        }
        assert_eq!(started.0.len(), MOST);
        assert!(!started.0.contains_key("0") && started.0.contains_key("1"));
    }
}
