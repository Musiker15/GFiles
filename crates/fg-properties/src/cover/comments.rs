//! The pictures in the comments of FLAC and Ogg files. Every other comment stays byte for byte what it was: a library that
//! takes the comments apart drops those that aren't as they should be, such as one in an old code page.

use super::{Cover, OTHER, Tagged, damaged, stay};
use lofty::picture::PictureInformation;
use ogg_pager::{CONTAINS_FIRST_PAGE_OF_BITSTREAM, Packets, Page, PageError};
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read as _, Seek as _, SeekFrom, Write as _};

/// The name of a comment that is a picture, and of one from before there were such.
const PICTURE: &[u8] = b"METADATA_BLOCK_PICTURE";
const OLD: &[u8] = b"COVERART";
/// What the old one is.
const OLD_KIND: &[u8] = b"COVERARTMIME";
/// The type of a picture that nobody can look into, which nothing else has.
const HIDDEN: u8 = u8::MAX;

/// Kinds of the blocks at the start of a FLAC file.
const PADDING: u8 = 1;
const COMMENTS: u8 = 4;
const BLOCK_PICTURE: u8 = 6;
const NO_KIND: u8 = 0x7f;
/// What the last of them says besides its kind.
const LAST: u8 = 0x80;

/// Takes the number at the start of `bytes` off them.
///
/// # Errors
///
/// When they are too few.
fn number_in(bytes: &mut &[u8]) -> io::Result<usize> {
    let (number, rest) = bytes.split_first_chunk::<4>().ok_or_else(damaged)?;
    *bytes = rest;
    usize::try_from(u32::from_le_bytes(*number)).map_err(|_| damaged())
}

/// `length` as it stands before a comment.
///
/// # Errors
///
/// When it is longer than one can be.
fn number_of(length: usize) -> io::Result<[u8; 4]> {
    let length = u32::try_from(length).map_err(|_| io::Error::from(io::ErrorKind::FileTooLarge))?;
    Ok(length.to_le_bytes())
}

/// Takes as many bytes off `bytes` as the number at its start says.
///
/// # Errors
///
/// When there are fewer.
fn text_in<'a>(bytes: &mut &'a [u8]) -> io::Result<&'a [u8]> {
    let length = number_in(bytes)?;
    let (text, rest) = bytes.split_at_checked(length).ok_or_else(damaged)?;
    *bytes = rest;
    Ok(text)
}

/// The comments of a file, taken apart.
struct Comments<'a> {
    /// The app that wrote the file.
    vendor: &'a [u8],
    /// Each with its name.
    all: Vec<&'a [u8]>,
    /// What follows them.
    after: &'a [u8],
}

impl<'a> Comments<'a> {
    /// # Errors
    ///
    /// When `bytes` end before they do.
    fn read(mut bytes: &'a [u8]) -> io::Result<Self> {
        let vendor = text_in(&mut bytes)?;
        let count = number_in(&mut bytes)?;
        let all = (0..count).map(|_| text_in(&mut bytes)).collect::<io::Result<_>>()?;
        Ok(Self {
            vendor,
            all,
            after: bytes,
        })
    }

    /// The types of the pictures among them.
    fn pictures(&self) -> Vec<Option<u8>> {
        self.all.iter().map(|comment| picture_type(comment)).collect()
    }

    /// Leaves those that `stays` says, and nothing that belongs to an old picture that goes.
    fn keep(&mut self, stays: &[bool]) {
        let mut stays = stays.iter();
        self.all.retain(|_| stays.next().copied().unwrap_or(true));
        if !self
            .all
            .iter()
            .any(|comment| name_of(comment).eq_ignore_ascii_case(OLD))
        {
            self.all
                .retain(|comment| !name_of(comment).eq_ignore_ascii_case(OLD_KIND));
        }
    }

    /// # Errors
    ///
    /// When one of them is longer than one can be.
    fn write(&self) -> io::Result<Vec<u8>> {
        let mut bytes = number_of(self.vendor.len())?.to_vec();
        bytes.extend(self.vendor);
        bytes.extend(number_of(self.all.len())?);
        for comment in &self.all {
            bytes.extend(number_of(comment.len())?);
            bytes.extend(*comment);
        }
        bytes.extend(self.after);
        Ok(bytes)
    }
}

fn name_of(comment: &[u8]) -> &[u8] {
    comment.split(|byte| *byte == b'=').next().unwrap_or_default()
}

/// The type of the picture that `comment` is, if it is one.
fn picture_type(comment: &[u8]) -> Option<u8> {
    let name = name_of(comment);
    if name.eq_ignore_ascii_case(OLD) {
        return Some(OTHER);
    }
    if !name.eq_ignore_ascii_case(PICTURE) {
        return None;
    }
    // It begins with its type, in four bytes, each letter being six bits.
    let bits = comment.get(name.len() + 1..name.len() + 7).and_then(|letters| {
        letters.iter().try_fold(0_u64, |bits, letter| {
            let six = match letter {
                b'A'..=b'Z' => letter - b'A',
                b'a'..=b'z' => letter - b'a' + 26,
                b'0'..=b'9' => letter - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => return None,
            };
            Some((bits << 6) | u64::from(six))
        })
    });
    Some(bits.and_then(|bits| u8::try_from(bits >> 4).ok()).unwrap_or(HIDDEN))
}

/// `cover` as a block of a FLAC file, or as such a one in letters.
fn picture(cover: &Cover, in_letters: bool) -> Vec<u8> {
    let picture = cover.to_picture();
    let size = PictureInformation::from_picture(&picture).unwrap_or_default();
    picture.as_flac_bytes(size, in_letters)
}

/// Writes the FLAC file `from` with `cover` to `to`, or without any picture. An ID3 tag before it stays, but for its
/// pictures where all are to go.
///
/// # Errors
///
/// When its blocks don't follow one another, the cover is too large for one, or it can't be copied.
pub(super) fn flac(from: &mut File, to: &mut File, cover: Option<&Cover>) -> io::Result<()> {
    let mut before = super::tag_at(from, 0)?;
    from.seek(SeekFrom::Start(u64::try_from(before.len()).map_err(|_| damaged())?))?;
    if cover.is_none() && !before.is_empty() {
        before = super::id3::with_cover(&before, None)?;
    }
    let mut magic = [0; 4];
    from.read_exact(&mut magic)?;
    if magic != *b"fLaC" {
        return Err(damaged());
    }
    let mut blocks: Vec<(u8, Vec<u8>)> = Vec::new();
    loop {
        let mut head = [0; 4];
        from.read_exact(&mut head)?;
        let [kind, size @ ..] = head;
        let size = size.iter().fold(0, |size, byte| (size << 8) | usize::from(*byte));
        let mut block = vec![0; size];
        from.read_exact(&mut block)?;
        if kind & !LAST == NO_KIND {
            return Err(damaged());
        }
        blocks.push((kind & !LAST, block));
        if kind & LAST != 0 {
            break;
        }
    }

    // Its pictures are blocks of their own, or among the comments.
    let mut types: Vec<Option<u8>> = blocks
        .iter()
        .map(|(kind, block)| {
            let number = block.first_chunk::<4>().map(|number| u32::from_be_bytes(*number));
            let number = number.and_then(|number| u8::try_from(number).ok());
            (*kind == BLOCK_PICTURE).then(|| number.unwrap_or(HIDDEN))
        })
        .collect();
    let first = types.iter().position(Option::is_some);
    let at = blocks.iter().position(|(kind, _)| *kind == COMMENTS);
    if let Some(at) = at {
        let mut comments = Comments::read(&blocks[at].1)?;
        types.extend(comments.pictures());
        let stays = stay(&types, cover.is_some());
        let stays = &stays[blocks.len()..];
        if stays.contains(&false) {
            comments.keep(stays);
            let written = comments.write()?;
            blocks[at].1 = written;
        }
    }
    let mut stays = stay(&types, cover.is_some()).into_iter();
    let end = blocks
        .iter()
        .position(|(kind, _)| *kind == PADDING)
        .unwrap_or(blocks.len());
    let first = first.unwrap_or(end);
    blocks.retain(|_| stays.next().unwrap_or(true));
    if let Some(cover) = cover {
        blocks.insert(first, (BLOCK_PICTURE, picture(cover, false)));
    }

    let mut to = BufWriter::new(to);
    to.write_all(&before)?;
    to.write_all(&magic)?;
    let last = blocks.len() - 1;
    for (at, (kind, block)) in blocks.iter().enumerate() {
        let Some([0, size @ ..]) = u32::try_from(block.len()).ok().map(u32::to_be_bytes) else {
            return Err(io::ErrorKind::FileTooLarge.into());
        };
        to.write_all(&[if at == last { kind | LAST } else { *kind }])?;
        to.write_all(&size)?;
        to.write_all(block)?;
    }
    io::copy(from, &mut to)?;
    to.flush()
}

/// Why the pages of an Ogg file can't be read or written.
fn of_pages(error: PageError) -> io::Error {
    match error {
        PageError::Io(error) => error,
        _ => damaged(),
    }
}

/// Writes the Ogg file `from` with `cover` to `to`, or without any picture. Its first `count` packets are its head, of
/// which the second has the comments, after `mark`.
///
/// # Errors
///
/// When it isn't one, there are others at once with it in the file, or it can't be copied.
pub(super) fn ogg(from: &mut File, to: &mut File, cover: Option<&Cover>, (count, mark): Tagged) -> io::Result<()> {
    let mut from = BufReader::new(from);
    from.rewind()?;
    let (mut packets, rest) = Packets::read_count(&mut from, count).map_err(of_pages)?;
    let end = from.stream_position()?;

    // Another one's pages may stand between those of the head.
    from.rewind()?;
    let mut serial = None;
    let mut number = 0_u32;
    while from.stream_position()? < end {
        let page = Page::read(&mut from).map_err(of_pages)?;
        let head = page.header();
        if *serial.get_or_insert(head.stream_serial) != head.stream_serial {
            return Err(damaged());
        }
        number = head.sequence_number;
    }
    from.seek(SeekFrom::Start(end))?;
    let serial = serial.ok_or_else(damaged)?;

    let old = packets
        .get(1)
        .and_then(|packet| packet.strip_prefix(mark))
        .ok_or_else(damaged)?;
    let mut comments = Comments::read(old)?;
    let types = comments.pictures();
    let at = types.iter().position(Option::is_some).unwrap_or(types.len());
    comments.keep(&stay(&types, cover.is_some()));
    let new = cover.map(|cover| [PICTURE, b"=", &picture(cover, true)].concat());
    if let Some(new) = &new {
        comments.all.insert(at.min(comments.all.len()), new);
    }
    let new = [mark, &comments.write()?].concat();
    packets.set(1, new);

    let mut to = BufWriter::new(to);
    let written = packets.write_to(&mut to, serial, 0, CONTAINS_FIRST_PAGE_OF_BITSTREAM);
    let written = u32::try_from(written.map_err(of_pages)?).map_err(|_| damaged())?;
    // The page after them has this number now.
    let first = if rest.is_some() { number } else { number.wrapping_add(1) };
    let moved = written.wrapping_sub(first);
    let mut write = |mut page: Page| {
        if page.header().stream_serial == serial && moved != 0 {
            let head = page.header_mut();
            head.sequence_number = head.sequence_number.wrapping_add(moved);
            page.gen_crc();
        }
        to.write_all(&page.as_bytes())
    };
    if let Some(mut page) = rest {
        page.gen_crc();
        write(page)?;
    }
    loop {
        let at = from.stream_position()?;
        if let Ok(page) = Page::read(&mut from) {
            write(page)?;
            continue;
        }
        // Whatever is after the last page stays, too, unless there are more of them, which would have wrong numbers.
        from.seek(SeekFrom::Start(at))?;
        let mut tail = Vec::new();
        from.read_to_end(&mut tail)?;
        if tail.windows(4).skip(1).any(|window| window == b"OggS") {
            return Err(damaged());
        }
        to.write_all(&tail)?;
        return to.flush();
    }
}
