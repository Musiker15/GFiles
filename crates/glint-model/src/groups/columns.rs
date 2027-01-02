//! Groups by a name's first letter and by what a column says.
//!
//! Which group an entry is in ([`Key`]) is worked out for every row, and what stands over the group ([`Group`]) once,
//! so a hundred thousand rows cost as many lookups and only as many heads as there are groups.

use super::{DateBounds, DateUnit, Group, GroupBy, Grouping, NOTHING, Order, size_group};
use crate::collate::sort_key;
use crate::columns::{ColumnId, clock_time};
use crate::entries::{FileEntry, MediaFacts, Reads, sync_rank};
use crate::marks::shown;
use crate::natural::natural_key;
use crate::paths::into_text;
use crate::props::{PropOrder, PropValue};
use std::borrow::Cow;
use std::path::Path;

/// What the rows of one group have in common.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Key {
    /// Nothing to go by.
    Nothing,
    /// The first letter of the name, in lower case.
    Letter(char),
    /// A time, cut to its [`DateUnit`], a size's range, or the state of a cloud file.
    Rank(i64),
    /// What the column says.
    Text(String),
    /// A folder's path, in lower case: Windows doesn't mind the case.
    Folder(String),
}

/// Groups by one column.
pub(super) struct Columns<'a, 'f> {
    grouping: Grouping,
    /// Where the days and years around now begin.
    dates: Option<&'a DateBounds>,
    reads: Reads<'a, 'f>,
}

impl<'a, 'f> Columns<'a, 'f> {
    /// The groups of `grouping`, or `None` where they aren't made here.
    pub(super) fn new(grouping: Grouping, dates: Option<&'a DateBounds>, reads: Reads<'a, 'f>) -> Option<Self> {
        let own = match grouping.by {
            GroupBy::Name | GroupBy::Column(_) => true,
            GroupBy::Date => grouping.unit != DateUnit::Year,
            _ => false,
        };
        own.then_some(Self { grouping, dates, reads })
    }

    /// Which group `entry` is in.
    pub(super) fn key(&self, entry: &FileEntry) -> Key {
        if let Some(at) = self.time(entry) {
            return self
                .dates
                .and_then(|dates| dates.rank(at, self.grouping.unit))
                .map_or(Key::Nothing, Key::Rank);
        }
        let text = |text: &str| {
            if text.is_empty() {
                Key::Nothing
            } else {
                Key::Text(text.to_string())
            }
        };
        match self.grouping.by {
            GroupBy::Name => entry.lower.chars().next().map_or(Key::Nothing, Key::Letter),
            GroupBy::Column(ColumnId::Path | ColumnId::Origin) => self
                .folder(entry)
                .map_or(Key::Nothing, |folder| Key::Folder(into_text(folder).to_lowercase())),
            GroupBy::Column(ColumnId::Sync) => sync_rank(entry).map_or(Key::Nothing, |rank| Key::Rank(rank.into())),
            GroupBy::Column(ColumnId::Artist) => {
                text(self.facts(entry).and_then(|f| f.artist.as_deref()).unwrap_or(""))
            }
            GroupBy::Column(ColumnId::Album) => text(self.facts(entry).and_then(|f| f.album.as_deref()).unwrap_or("")),
            GroupBy::Column(ColumnId::Dimensions) => match self.facts(entry).map(|f| (f.width, f.height)) {
                Some((Some(width), Some(height))) if width != 0 && height != 0 => {
                    Key::Text(format!("{width} \u{d7} {height}"))
                }
                _ => Key::Nothing,
            },
            GroupBy::Column(ColumnId::Duration) => match self.facts(entry).and_then(|f| f.duration) {
                Some(seconds) if seconds > 0. => Key::Text(clock_time(seconds)),
                _ => Key::Nothing,
            },
            GroupBy::Column(ColumnId::Tags) => {
                let marks = self.reads.marks;
                let first = marks.and_then(|m| shown(m.labels, (m.of)(entry)?).tags.into_iter().next());
                first.map_or(Key::Nothing, Key::Text)
            }
            GroupBy::Column(ColumnId::Property(_)) if let Some(size) = self.size(entry) => {
                Key::Rank(size_group(size).rank)
            }
            GroupBy::Column(ColumnId::Property(_)) => text(self.said(entry).map_or("", |said| &said.text)),
            _ => Key::Nothing,
        }
    }

    /// What stands over the group of `key`, which `entry` is the first of.
    pub(super) fn head(&self, key: &Key, entry: &FileEntry) -> Group {
        match key {
            Key::Nothing => Group {
                rank: NOTHING,
                label: Cow::Borrowed(self.nothing()),
                ..Group::default()
            },
            Key::Letter(letter) => Group {
                rank: 0,
                label: Cow::Owned(capital(*letter).to_string()),
                order: Order::Text(natural_key(letter.encode_utf8(&mut [0; 4]))),
                ..Group::default()
            },
            Key::Rank(_) if let Some(size) = self.size(entry) => size_group(size),
            Key::Rank(rank) => Group {
                rank: *rank,
                label: match self.time(entry).zip(self.dates) {
                    Some((at, dates)) => dates.head(*rank, at, self.grouping.unit),
                    None => Cow::Borrowed(cloud(*rank)),
                },
                newest_first: self.time(entry).is_some(),
                ..Group::default()
            },
            Key::Text(text) => {
                let rank = self.amount(entry);
                Group {
                    rank: rank.unwrap_or(0),
                    label: Cow::Owned(text.clone()),
                    order: if rank.is_none() {
                        Order::Text(sort_key(text))
                    } else {
                        Order::Rank
                    },
                    ..Group::default()
                }
            }
            Key::Folder(folder) => {
                let path = self.folder(entry).unwrap_or_else(|| Path::new(""));
                Group {
                    // A drive has no name of its own.
                    label: Cow::Owned(into_text(path.file_name().unwrap_or(path.as_os_str()))),
                    order: Order::Text(natural_key(folder)),
                    hint: Some(into_text(path)),
                    ..Group::default()
                }
            }
        }
    }

    /// The folder that a group by path or by original location goes by.
    pub(super) fn folder<'e>(&self, entry: &'e FileEntry) -> Option<&'e Path> {
        match self.grouping.by {
            GroupBy::Column(ColumnId::Path) => entry.path.parent(),
            GroupBy::Column(ColumnId::Origin) => entry.origin.as_deref(),
            _ => None,
        }
    }

    /// The time that a group by a date goes by, when `entry` has one.
    fn time(&self, entry: &FileEntry) -> Option<i64> {
        let at = match self.grouping.by {
            GroupBy::Date => entry.modified,
            GroupBy::Column(ColumnId::Created) => entry.created,
            GroupBy::Column(ColumnId::Taken) => self.facts(entry)?.taken?,
            GroupBy::Column(ColumnId::Property(_)) => match self.said(entry)?.order {
                PropOrder::Time(at) => at,
                PropOrder::Number(_) | PropOrder::Bytes(_) | PropOrder::Text => return None,
            },
            _ => return None,
        };
        (at != 0).then_some(at)
    }

    /// The size that a group by a property goes by, when `entry` has one.
    fn size(&self, entry: &FileEntry) -> Option<u64> {
        match self.said(entry)?.order {
            PropOrder::Bytes(bytes) => Some(bytes),
            PropOrder::Number(_) | PropOrder::Time(_) | PropOrder::Text => None,
        }
    }

    /// Where the text of `entry` stands, when it is an amount: its pixels, its length or its number.
    fn amount(&self, entry: &FileEntry) -> Option<i64> {
        match self.grouping.by {
            GroupBy::Column(ColumnId::Dimensions) => {
                let facts = self.facts(entry)?;
                Some(i64::from(facts.width?).saturating_mul(facts.height?.into()))
            }
            GroupBy::Column(ColumnId::Duration) => self.facts(entry)?.duration.map(place),
            GroupBy::Column(ColumnId::Property(_)) => match self.said(entry)?.order {
                PropOrder::Number(number) => Some(place(number)),
                PropOrder::Bytes(_) | PropOrder::Time(_) | PropOrder::Text => None,
            },
            _ => None,
        }
    }

    fn facts(&self, entry: &FileEntry) -> Option<&'f MediaFacts> {
        self.reads.facts_of.and_then(|of| of(entry))
    }

    fn said(&self, entry: &FileEntry) -> Option<&'f PropValue> {
        let GroupBy::Column(ColumnId::Property(id)) = self.grouping.by else {
            return None;
        };
        self.reads.props.and_then(|of| of(entry, id))
    }

    /// What stands over those that have nothing to go by.
    fn nothing(&self) -> &'static str {
        match self.grouping.by {
            GroupBy::Date => crate::english!("Unknown"),
            GroupBy::Column(ColumnId::Sync) => crate::english!("Not synced"),
            GroupBy::Column(ColumnId::Tags) => crate::english!("No tag"),
            _ => crate::english!("Not specified"),
        }
    }
}

/// `letter` as a head. One that more than one letter stand for in capitals, as "\u{df}", stays as it is.
fn capital(letter: char) -> char {
    let mut capitals = letter.to_uppercase();
    match (capitals.next(), capitals.next()) {
        (Some(capital), None) => capital,
        _ => letter,
    }
}

/// The words for the state of cloud files, by [`sync_rank`].
fn cloud(rank: i64) -> &'static str {
    match rank {
        0 => crate::english!("Sync pending"),
        1 => crate::english!("Available when online"),
        2 => crate::english!("Available on this device"),
        _ => crate::english!("Always available on this device"),
    }
}

/// A whole number that stands among others as `number` does.
fn place(number: f64) -> i64 {
    // The bits of a float are in its order, but for the negative ones, which run the other way. 0 and -0 are one.
    let bits = (number + 0.).to_bits().cast_signed();
    if bits < 0 { i64::MIN - bits } else { bits }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_keep_their_order() {
        let numbers = [f64::MIN, -10., -1.5, -0., 0.25, 1., 9., 10., 1e18, f64::MAX];
        let places = numbers.map(place);
        assert!(places.is_sorted_by(|a, b| a < b), "{places:?}");
        assert_eq!(place(0.), place(-0.));
    }
}
