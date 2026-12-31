//! The table of contents of a book for Amazon's readers, which is in its records as an index (INDX): where each chapter
//! begins in the book's text, and what it is called.

use super::mobi::{long, short};
use std::collections::HashMap;

/// So many chapters are read.
const MOST: usize = 10_000;
/// So many records the index can have.
const MOST_RECORDS: usize = 1000;
/// The tags of a chapter: where it begins, and where its name is.
const BEGINS: u8 = 1;
const NAME: u8 = 3;

/// A chapter: where it begins in the text's bytes, and its name as it is written in the book.
pub(super) type Chapter = (usize, Vec<u8>);

/// A field that an entry can have, and how the bytes before the fields say how many of it there are.
#[derive(Clone, Copy)]
struct Field {
    tag: u8,
    /// How many numbers one of it has.
    numbers: usize,
    mask: u8,
    /// The next field's bits are in another byte.
    is_last: bool,
}

/// The chapters that the index at the record `at` has. `record` gives a record. None when there are none that can be read.
pub(super) fn chapters(at: usize, record: &mut dyn FnMut(usize) -> Option<Vec<u8>>) -> Option<Vec<Chapter>> {
    let first = record(at)?;
    if !first.starts_with(b"INDX") {
        return None;
    }
    let (records, names) = (long(&first, 24)?.min(MOST_RECORDS), long(&first, 52)?.min(MOST_RECORDS));
    let (fields, bytes) = fields(first.get(long(&first, 4)?..)?)?;
    let names: Vec<_> = (0..names).map_while(|nth| record(at + records + 1 + nth)).collect();
    let mut chapters = Vec::new();
    for nth in 1..=records {
        let of = record(at + nth)?;
        let (table, entries) = (long(&of, 20)?, long(&of, 24)?);
        if !of.starts_with(b"INDX") || !of.get(table..)?.starts_with(b"IDXT") {
            return None;
        }
        for entry in 0..entries {
            if chapters.len() == MOST {
                return Some(chapters);
            }
            let place = |nth: usize| short(&of, table.checked_add(4 + nth * 2)?);
            let end = if entry + 1 < entries { place(entry + 1)? } else { table };
            let entry = of.get(place(entry)?..end)?;
            // What it is known by.
            let known_by = usize::from(*entry.first()?);
            let has = numbers(entry.get(1 + known_by..)?, &fields, bytes)?;
            let number = |tag| has.get(&tag).and_then(|numbers| numbers.first()).copied();
            if let (Some(begins), Some(name)) = (number(BEGINS), number(NAME))
                && let Some(name) = name_at(&names, name)
            {
                chapters.push((begins, name));
            }
        }
    }
    chapters.sort_by_key(|(begins, _)| *begins);
    Some(chapters)
}

/// The fields that `tagx` says there are, and how many bytes there are before them in each entry.
fn fields(tagx: &[u8]) -> Option<(Vec<Field>, usize)> {
    if !tagx.starts_with(b"TAGX") {
        return None;
    }
    let (end, bytes) = (long(tagx, 4)?, long(tagx, 8)?);
    let (fields, _) = tagx.get(12..end)?.as_chunks::<4>();
    let fields = fields.iter().map(|[tag, numbers, mask, last]| Field {
        tag: *tag,
        numbers: usize::from(*numbers),
        mask: *mask,
        is_last: *last == 1,
    });
    Some((fields.collect(), bytes))
}

/// The numbers of each of the `fields` in `entry`, by their tags. It begins with as many `bytes` that say which there are.
fn numbers(entry: &[u8], fields: &[Field], bytes: usize) -> Option<HashMap<u8, Vec<usize>>> {
    let (says, mut rest) = entry.split_at_checked(bytes)?;
    let mut says = says.iter();
    let mut says_now = *says.next()?;
    let mut wanted = Vec::new();
    for field in fields {
        if field.is_last {
            says_now = says.next().copied().unwrap_or_default();
            continue;
        }
        let said = says_now & field.mask;
        if said == 0 {
            continue;
        }
        if said == field.mask && field.mask.count_ones() > 1 {
            // More than there is room for in the bits: how many bytes they have is a number before the fields.
            wanted.push((field, None, number(&mut rest)?));
        } else {
            wanted.push((field, Some(usize::from(said >> field.mask.trailing_zeros())), 0));
        }
    }
    let mut all = HashMap::new();
    for (field, many, long) in wanted {
        let mut numbers = Vec::new();
        if let Some(many) = many {
            for _ in 0..many * field.numbers {
                numbers.push(number(&mut rest)?);
            }
        } else {
            let (mut own, after) = rest.split_at_checked(long)?;
            while !own.is_empty() {
                numbers.push(number(&mut own)?);
            }
            rest = after;
        }
        all.insert(field.tag, numbers);
    }
    Some(all)
}

/// The number that `bytes` begin with, which is taken from them: seven bits in each byte, up to the one with the eighth.
fn number(bytes: &mut &[u8]) -> Option<usize> {
    let mut number = 0_usize;
    for nth in 0..5 {
        let byte = *bytes.get(nth)?;
        number = (number << 7) | usize::from(byte & 0x7F);
        if byte & 0x80 != 0 {
            *bytes = bytes.get(nth + 1..)?;
            return Some(number);
        }
    }
    None
}

/// The name at `place` of the records with the names, each of which begins at a multiple of 64 KB.
fn name_at(names: &[Vec<u8>], place: usize) -> Option<Vec<u8>> {
    let mut name = names.get(place >> 16)?.get(place & 0xFFFF..)?;
    let length = number(&mut name)?;
    name.get(..length).map(<[u8]>::to_vec)
}

/// The records of an index with `chapters`, as Amazon's programs write them.
#[cfg(test)]
pub(super) fn written(chapters: &[(usize, &str)]) -> Vec<Vec<u8>> {
    let number = |number: usize| {
        let mut bytes = vec![u8::try_from(number % 128).unwrap() | 0x80];
        let mut rest = number >> 7;
        while rest > 0 {
            bytes.insert(0, (rest % 128).try_into().unwrap());
            rest >>= 7;
        }
        bytes
    };
    let header = |table: usize, count: usize, names: usize| {
        let mut header = b"INDX".to_vec();
        header.extend(192_u32.to_be_bytes());
        header.resize(192, 0);
        for (at, value) in [(20, table), (24, count), (52, names)] {
            header[at..at + 4].copy_from_slice(&u32::try_from(value).unwrap().to_be_bytes());
        }
        header
    };
    let mut first = header(0, 1, 1);
    first.extend(b"TAGX");
    first.extend(28_u32.to_be_bytes());
    first.extend(1_u32.to_be_bytes());
    // Where it begins, how long it is, its name, and the end.
    first.extend([BEGINS, 1, 1, 0, 2, 1, 2, 0, NAME, 1, 4, 0, 0, 0, 0, 1]);
    let (mut entries, mut places, mut names) = (Vec::new(), Vec::new(), Vec::new());
    for (nth, (begins, name)) in chapters.iter().enumerate() {
        places.push(192 + entries.len());
        let known_by = format!("{nth:03}");
        entries.push(3);
        entries.extend(known_by.bytes());
        entries.push(0b111);
        entries.extend([number(*begins), number(9), number(names.len())].concat());
        names.extend(number(name.len()));
        names.extend(name.bytes());
    }
    let mut second = header(192 + entries.len(), chapters.len(), 0);
    second.extend(entries);
    second.extend(b"IDXT");
    for place in places {
        second.extend(u16::try_from(place).unwrap().to_be_bytes());
    }
    vec![first, second, names]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chapters_are_read_in_the_order_they_have_in_the_text() {
        let records = written(&[(70_000, "Zweites"), (300, "Größe"), (2_000_000, "")]);
        let read = |records: &[Vec<u8>]| chapters(5, &mut |at| records.get(at.checked_sub(5)?).cloned());
        let named = |begins: usize, name: &str| (begins, name.as_bytes().to_vec());
        assert_eq!(
            read(&records).unwrap(),
            [named(300, "Größe"), named(70_000, "Zweites"), named(2_000_000, "")]
        );
        assert_eq!(read(&records[..1]), None, "the chapters are gone");
        assert_eq!(read(&records[..2]).unwrap(), [], "their names are gone");
        assert_eq!(chapters(0, &mut |_| Some(b"nothing".to_vec())), None);
        // Wherever one is damaged, it ends.
        for record in 0..records.len() {
            for at in 0..records[record].len() {
                for byte in [0, 0x7F, 0xFF] {
                    let mut damaged = records.clone();
                    damaged[record][at] = byte;
                    read(&damaged);
                }
            }
        }
    }

    #[test]
    fn many_numbers_of_one_field_are_counted_by_their_bytes() {
        let field = |tag, numbers, mask, is_last| Field {
            tag,
            numbers,
            mask,
            is_last,
        };
        let fields = [field(1, 1, 0b11, false), field(0, 0, 0, true), field(2, 2, 0b1, false)];
        // Three bytes with the numbers 1, 2 and 3, then a pair in the field of the second byte.
        let entry = [0b11, 0b1, 0x83, 0x81, 0x82, 0x83, 0x84, 0x01, 0x80];
        let read = numbers(&entry, &fields, 2).unwrap();
        assert_eq!(read[&1], [1, 2, 3]);
        assert_eq!(read[&2], [4, 128]);
        assert!(numbers(&entry[..5], &fields, 2).is_none());
        // Two of the three there can be.
        let two = numbers(&[0b10, 0, 0x85, 0x86], &fields, 2).unwrap();
        assert_eq!(two[&1], [5, 6]);
    }
}
