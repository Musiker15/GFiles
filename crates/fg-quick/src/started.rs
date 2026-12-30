//! What was started from quick search and how often, so that it comes first the next time. Kept in one file with the
//! app's other data. Bookmarks and sums aren't written down.

use glint_model::rank::{Visit, frecency};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::{fs, io};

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

    /// Writes it to `file`: beside it first, so that the old one stays until the new one is whole.
    ///
    /// # Errors
    ///
    /// When it can't be written.
    pub fn write(&self, file: &Path) -> io::Result<()> {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        let beside = file.with_extension("new");
        fs::write(&beside, serde_json::to_vec(self)?)?;
        fs::rename(&beside, file)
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
        let mut started = Started::default();
        started.add("a", 1);
        started.write(&file).expect("the file");
        started.add("a", 2);
        started.write(&file).expect("the file once more");
        assert_eq!(Started::read(&file), started);
        fs::write(&file, "{").expect("a broken file");
        assert_eq!(Started::read(&file), Started::default());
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
