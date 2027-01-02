//! Sorting by more than one column: what a list goes by where its sort finds two items alike.

use super::sort::{Sort, SortKey};
use crate::columns::starts_descending;
use serde::{Deserialize, Serialize};

/// The sorts behind a list's first one, the nearest first: there are up to two, each by a key of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Vec<serde_json::Value>", into = "Vec<Sort>")]
pub struct Then([Option<Sort>; 2]);

impl From<Then> for Vec<Sort> {
    fn from(then: Then) -> Self {
        then.iter().collect()
    }
}

/// One that doesn't read is left out: it is a key of another version.
impl From<Vec<serde_json::Value>> for Then {
    fn from(saved: Vec<serde_json::Value>) -> Self {
        Self::new(saved.into_iter().filter_map(|sort| serde_json::from_value(sort).ok()))
    }
}

/// The way round that a column is sorted at first: the newest and the biggest come first.
fn usual(key: SortKey) -> Sort {
    Sort {
        key,
        desc: starts_descending(key),
    }
}

impl Then {
    /// The first two of `sorts`, leaving out a key that was there before.
    pub fn new(sorts: impl IntoIterator<Item = Sort>) -> Self {
        let mut kept = [None; 2];
        for sort in sorts {
            if kept.iter().flatten().any(|there: &Sort| there.key == sort.key) {
                continue;
            }
            let Some(free) = kept.iter_mut().find(|place| place.is_none()) else {
                break;
            };
            *free = Some(sort);
        }
        Self(kept)
    }

    /// These sorts in their order.
    pub fn iter(self) -> impl Iterator<Item = Sort> {
        self.0.into_iter().flatten()
    }

    /// Whether the list goes by its first sort alone.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.iter().all(Option::is_none)
    }

    /// The ones that say something behind `first`: another one by the same key wouldn't.
    #[must_use]
    pub fn behind(self, first: Sort) -> Self {
        Self::new(self.iter().filter(|sort| sort.key != first.key))
    }

    /// Where `key` stands in a list sorted by `first` and then by these, counted from 1, and its sort.
    #[must_use]
    pub fn place_of(self, first: Sort, key: SortKey) -> Option<(usize, Sort)> {
        let all = std::iter::once(first).chain(self.iter());
        (1..).zip(all).find(|(_, sort)| sort.key == key)
    }

    /// The sorts after a click with Shift on the column `key`: it becomes the last one, the next click turns it round and
    /// the one after that takes it out. One more than there is room for takes the place of the last. The only sort of a list
    /// is just turned round.
    #[must_use]
    pub fn pressed(self, first: Sort, key: SortKey) -> (Sort, Self) {
        let mut all: Vec<Sort> = std::iter::once(first).chain(self.behind(first).iter()).collect();
        match all.iter().position(|sort| sort.key == key) {
            None => {
                all.truncate(2);
                all.push(usual(key));
            }
            Some(at) if all.len() > 1 && all.get(at) != Some(&usual(key)) => {
                all.remove(at);
            }
            Some(at) => {
                if let Some(sort) = all.get_mut(at) {
                    sort.desc = !sort.desc;
                }
            }
        }
        let first = all.first().copied().unwrap_or(first);
        (first, Self::new(all.into_iter().skip(1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sort(key: SortKey, desc: bool) -> Sort {
        Sort { key, desc }
    }

    const NAME: SortKey = SortKey::Name;
    const TYPE: SortKey = SortKey::Type;
    const SIZE: SortKey = SortKey::Size;

    #[test]
    fn a_click_with_shift_adds_a_column_turns_it_round_and_takes_it_out() {
        let first = sort(TYPE, false);
        let (now, then) = Then::default().pressed(first, SIZE);
        assert_eq!(
            (now, Vec::from(then)),
            (first, vec![sort(SIZE, true)]),
            "the biggest first"
        );
        let (now, then) = then.pressed(now, SIZE);
        assert_eq!((now, Vec::from(then)), (first, vec![sort(SIZE, false)]));
        let (now, then) = then.pressed(now, SIZE);
        assert_eq!((now, then), (first, Then::default()));
        // The only one stays.
        let (now, then) = then.pressed(now, TYPE);
        assert_eq!((now, then), (sort(TYPE, true), Then::default()));
        let (now, then) = then.pressed(now, TYPE);
        assert_eq!((now, then), (first, Then::default()));
    }

    #[test]
    fn the_next_one_is_first_once_the_first_is_taken_out() {
        let then = Then::new([sort(SIZE, true), sort(NAME, false)]);
        let (now, left) = then.pressed(sort(TYPE, true), TYPE);
        assert_eq!((now, Vec::from(left)), (sort(SIZE, true), vec![sort(NAME, false)]));
    }

    #[test]
    fn there_are_three_at_the_most() {
        let then = Then::new([sort(SIZE, true), sort(NAME, false)]);
        let (now, then) = then.pressed(sort(TYPE, false), SortKey::Modified);
        assert_eq!(now, sort(TYPE, false));
        assert_eq!(Vec::from(then), [sort(SIZE, true), sort(SortKey::Modified, true)]);
        assert_eq!(then.place_of(now, TYPE).map(|(at, _)| at), Some(1));
        assert_eq!(
            then.place_of(now, SortKey::Modified),
            Some((3, sort(SortKey::Modified, true)))
        );
        assert_eq!(then.place_of(now, NAME), None);
    }

    #[test]
    fn a_saved_one_reads_without_what_says_nothing() {
        let read = |json: &str| serde_json::from_str::<Then>(json).unwrap();
        let json = r#"[{"key":"type","desc":false},{"key":"new thing","desc":true},{"key":"type","desc":true},{"key":"size","desc":true},{"key":"name","desc":false}]"#;
        let then = read(json);
        assert_eq!(Vec::from(then), [sort(TYPE, false), sort(SIZE, true)]);
        assert_eq!(read(&serde_json::to_string(&then).unwrap()), then);
        assert_eq!(Vec::from(then.behind(sort(SIZE, false))), [sort(TYPE, false)]);
        assert!(serde_json::from_str::<Then>("7").is_err());
    }
}
