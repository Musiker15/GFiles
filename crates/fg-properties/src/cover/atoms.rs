//! The tags of an MP4 file as they are in it, to see that none went missing when lofty wrote them.

use super::damaged;
use lofty::picture::{MimeType, Picture};
use std::fs::File;
use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::ops::Range;

/// The kinds of values that are numbers, or nothing that is known.
const NUMBERS: [u32; 3] = [0, 21, 22];

/// The atoms in `place` of `file`: the name of each, and where its body is.
///
/// # Errors
///
/// When they don't follow one another, or can't be read.
fn atoms(file: &mut File, place: Range<u64>) -> io::Result<Vec<([u8; 4], Range<u64>)>> {
    let mut found = Vec::new();
    let mut at = place.start;
    while at + 8 <= place.end {
        file.seek(SeekFrom::Start(at))?;
        let (mut size, mut name) = ([0; 4], [0; 4]);
        file.read_exact(&mut size)?;
        file.read_exact(&mut name)?;
        let (head, size) = match u32::from_be_bytes(size) {
            0 => (8, place.end - at),
            1 => {
                let mut size = [0; 8];
                file.read_exact(&mut size)?;
                (16, u64::from_be_bytes(size))
            }
            size => (8, u64::from(size)),
        };
        let end = at.checked_add(size).filter(|end| size >= head && *end <= place.end);
        let end = end.ok_or_else(damaged)?;
        found.push((name, at + head..end));
        at = end;
    }
    Ok(found)
}

/// The tags of an MP4 file: the name of each, and its body.
pub(super) struct Tags(Vec<([u8; 4], Vec<u8>)>);

impl Tags {
    /// # Errors
    ///
    /// When `file` can't be read, or its atoms don't follow one another.
    pub(super) fn read(file: &mut File) -> io::Result<Self> {
        let mut place = 0..file.metadata()?.len();
        for wanted in [b"moov", b"udta", b"meta", b"ilst"] {
            let Some((_, found)) = atoms(file, place)?.into_iter().find(|(name, _)| name == wanted) else {
                return Ok(Self(Vec::new()));
            };
            place = found;
            if wanted == b"meta" {
                // Its version comes first, but not in the files of QuickTime.
                let mut start = [0; 8];
                file.seek(SeekFrom::Start(place.start))?;
                file.read_exact(&mut start)?;
                place.start += if start.ends_with(b"hdlr") { 0 } else { 4 };
            }
        }
        let mut tags = Vec::new();
        for (name, place) in atoms(file, place)? {
            let mut body = Vec::new();
            file.seek(SeekFrom::Start(place.start))?;
            file.take(place.end - place.start).read_to_end(&mut body)?;
            tags.push((name, body));
        }
        Ok(Self(tags))
    }

    /// The pictures in them, also those in a second tag for pictures, which lofty leaves out.
    pub(super) fn pictures(&self) -> Vec<Picture> {
        let covers = self.0.iter().filter(|(name, _)| name == b"covr");
        let values = covers.flat_map(|(_, body)| values(body));
        values
            .map(|(kind, bytes)| {
                let kind = match kind {
                    12 => Some(MimeType::Gif),
                    13 => Some(MimeType::Jpeg),
                    14 => Some(MimeType::Png),
                    27 => Some(MimeType::Bmp),
                    _ => None,
                };
                let picture = Picture::unchecked(bytes.to_vec());
                kind.into_iter()
                    .fold(picture, lofty::picture::PictureBuilder::mime_type)
                    .build()
            })
            .collect()
    }

    /// Whether all of them but the pictures are in `now` too. A number may have got another length.
    pub(super) fn all_are_in(&self, now: &Self) -> bool {
        let mut now: Vec<&([u8; 4], Vec<u8>)> = now.0.iter().collect();
        self.0.iter().filter(|(name, _)| name != b"covr").all(|(name, body)| {
            let same = |(other, there): &&([u8; 4], Vec<u8>)| name == other && is_same(body, there);
            now.iter().position(same).map(|at| now.remove(at)).is_some()
        })
    }
}

/// The values in the body of a tag, each with its kind.
fn values(mut body: &[u8]) -> Vec<(u32, &[u8])> {
    let mut found = Vec::new();
    while let Some((size, rest)) = body.split_first_chunk::<4>() {
        let size = usize::try_from(u32::from_be_bytes(*size)).unwrap_or(usize::MAX);
        let Some((value, after)) = size.checked_sub(4).and_then(|size| rest.split_at_checked(size)) else {
            break;
        };
        if let Some(([kind @ .., _, _, _, _], value)) =
            value.strip_prefix(b"data").and_then(<[u8]>::split_first_chunk::<8>)
        {
            found.push((u32::from_be_bytes(*kind), value));
        }
        body = after;
    }
    found
}

fn is_same(one: &[u8], other: &[u8]) -> bool {
    /// Without the zeros before a number.
    fn short(value: &[u8]) -> &[u8] {
        let zeros = value.iter().take_while(|byte| **byte == 0).count();
        &value[zeros..]
    }
    let numbers = |body| match values(body).as_slice() {
        [(kind, value)] if NUMBERS.contains(kind) => Some(short(value)),
        _ => None,
    };
    one == other || numbers(one).is_some_and(|one| numbers(other) == Some(one))
}
