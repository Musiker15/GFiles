//! The picture in an ID3 tag, as MP3, AAC, WAV and AIFF files have it. Every other frame of the tag stays byte for byte
//! what it was, whether it is known here or not: a library that takes the frames apart and puts them together again
//! drops those that the version of the tag shouldn't have.

use super::{Cover, CoverKind, FRONT, damaged, front_of};
use std::io;

/// The length of a tag's head, and of a frame's from version 3 on.
pub(super) const HEAD: usize = 10;
/// How much room is left after the frames, so that a player that adds one needn't move the sound.
const PADDING: usize = 1024;
/// The first size that seven bits in each of four bytes can't say.
const TOO_LONG: usize = 1 << 28;

/// Flags of a tag. What they mean differs by its version.
const UNSYNCHRONISED: u8 = 0x80;
const EXTENDED: u8 = 0x40;
const COMPRESSED_V2: u8 = 0x40;
const FOOTER: u8 = 0x10;

/// Flags of a frame, in the second of their two bytes.
const V4_GROUPED: u8 = 0x40;
const V4_CLOSED: u8 = 0x08 | 0x04;
const V4_UNSYNCHRONISED: u8 = 0x02;
const V4_LENGTH: u8 = 0x01;
const V3_CLOSED: u8 = 0x80 | 0x40;
const V3_GROUPED: u8 = 0x20;

/// A size of seven bits in each byte, which no player can take for the start of sound.
fn synchsafe(bytes: [u8; 4]) -> Option<usize> {
    bytes
        .into_iter()
        .try_fold(0, |size, byte| (byte < 0x80).then_some((size << 7) | usize::from(byte)))
}

/// `size` as [`synchsafe`] reads it.
fn to_synchsafe(size: usize) -> [u8; 4] {
    [21, 14, 7, 0].map(|shift| u8::try_from((size >> shift) & 0x7f).unwrap_or_default())
}

fn plain(bytes: &[u8]) -> usize {
    bytes.iter().fold(0, |size, byte| (size << 8) | usize::from(*byte))
}

/// How long the tag is that begins with `head`, its head and foot included. None where it is no tag.
pub(super) fn length(head: [u8; HEAD]) -> Option<usize> {
    let [b'I', b'D', b'3', major, _, flags, size @ ..] = head else {
        return None;
    };
    let foot = if major == 4 && flags & FOOTER != 0 { HEAD } else { 0 };
    Some(HEAD + synchsafe(size)? + foot)
}

/// `bytes` without the zero that follows each byte of ones.
fn resynchronised(bytes: &[u8]) -> Vec<u8> {
    let mut whole = Vec::with_capacity(bytes.len());
    let mut after_ones = false;
    for &byte in bytes {
        if !(after_ones && byte == 0) {
            whole.push(byte);
        }
        after_ones = byte == 0xff;
    }
    whole
}

/// `bytes` with a zero wherever a player could take them for the start of sound.
fn unsynchronised(bytes: &[u8]) -> Vec<u8> {
    let mut safe = Vec::with_capacity(bytes.len() + bytes.len() / 64);
    for (at, &byte) in bytes.iter().enumerate() {
        safe.push(byte);
        if byte == 0xff && bytes.get(at + 1).is_none_or(|next| *next >= 0xe0 || *next == 0) {
            safe.push(0);
        }
    }
    safe
}

/// A tag, taken apart into its frames.
struct Tag {
    major: u8,
    /// Whether each of its frames says that it is unsynchronised. Only from version 4 on.
    unsynchronised: bool,
    /// Each with its head.
    frames: Vec<Vec<u8>>,
}

impl Tag {
    /// Takes `bytes` apart.
    ///
    /// # Errors
    ///
    /// When they are no tag whose frames can all be kept.
    fn read(bytes: &[u8]) -> io::Result<Self> {
        let (head, body) = bytes.split_first_chunk::<HEAD>().ok_or_else(damaged)?;
        let [b'I', b'D', b'3', major @ 2..=4, _, flags, size @ ..] = *head else {
            return Err(damaged());
        };
        let body = synchsafe(size).and_then(|size| body.get(..size)).ok_or_else(damaged)?;
        if major == 2 && flags & COMPRESSED_V2 != 0 {
            return Err(damaged());
        }
        let unsynchronised = flags & UNSYNCHRONISED != 0;
        let whole = if unsynchronised && major < 4 {
            resynchronised(body)
        } else {
            body.to_vec()
        };
        let mut rest = whole.as_slice();
        if major > 2 && flags & EXTENDED != 0 {
            // A checksum and how long the padding was, which are no longer true.
            let size = *rest.first_chunk::<4>().ok_or_else(damaged)?;
            let size = if major == 3 {
                4 + plain(&size)
            } else {
                synchsafe(size).ok_or_else(damaged)?
            };
            rest = rest.get(size..).ok_or_else(damaged)?;
        }
        // iTunes wrote plain sizes in version 4 for years.
        let frames = split(major, rest, false).or_else(|error| match major {
            4 => split(major, rest, true),
            _ => Err(error),
        })?;
        Ok(Self {
            major,
            unsynchronised: unsynchronised && major == 4,
            frames,
        })
    }

    /// The type of the picture in `frame`, if it has one. One that nobody can look into has a type that nothing has.
    fn picture_type(&self, frame: &[u8]) -> Option<u8> {
        const HIDDEN: u8 = u8::MAX;
        if self.major == 2 {
            return frame
                .starts_with(b"PIC")
                .then(|| frame.get(10).copied().unwrap_or(HIDDEN));
        }
        if !frame.starts_with(b"APIC") {
            return None;
        }
        let flags = frame.get(9).copied().unwrap_or_default();
        let (closed, before) = if self.major == 3 {
            (flags & V3_CLOSED != 0, usize::from(flags & V3_GROUPED != 0))
        } else {
            let length = if flags & V4_LENGTH == 0 { 0 } else { 4 };
            (flags & V4_CLOSED != 0, usize::from(flags & V4_GROUPED != 0) + length)
        };
        if closed {
            return Some(HIDDEN);
        }
        // How its text is written, what it is up to a zero, and then the type.
        let kind = frame.get(HEAD + before + 1..).and_then(|rest| {
            let end = rest.iter().position(|byte| *byte == 0)?;
            rest.get(end + 1).copied()
        });
        Some(kind.unwrap_or(HIDDEN))
    }

    /// Puts `cover` in the place of the front cover, or takes all pictures out.
    fn set(&mut self, cover: Option<&Cover>) {
        let types: Vec<Option<u8>> = self.frames.iter().map(|frame| self.picture_type(frame)).collect();
        let pictures: Vec<u8> = types.iter().copied().flatten().collect();
        let replaced = front_of(&pictures);
        let first = types.iter().position(Option::is_some).unwrap_or(self.frames.len());
        let mut nth = 0;
        let mut types = types.into_iter();
        self.frames.retain(|_| {
            if types.next().flatten().is_none() {
                return true;
            }
            nth += 1;
            cover.is_some() && !replaced.contains(&(nth - 1))
        });
        if let Some(cover) = cover {
            let frame = self.frame(cover);
            self.frames.insert(first, frame);
        }
    }

    /// `cover` as a frame.
    fn frame(&self, cover: &Cover) -> Vec<u8> {
        let mut body = vec![0];
        if self.major == 2 {
            body.extend(match cover.kind {
                CoverKind::Jpeg => b"JPG",
                CoverKind::Png => b"PNG",
            });
        } else {
            body.extend(cover.kind.mime().as_bytes());
            body.push(0);
        }
        body.extend([FRONT, 0]);
        body.extend(&cover.bytes);
        if self.unsynchronised {
            body = unsynchronised(&body);
        }
        // A cover is far from what these sizes can say.
        let size = u32::try_from(body.len()).unwrap_or(u32::MAX).to_be_bytes();
        let mut frame = match self.major {
            2 => [b"PIC".as_slice(), &size[1..]].concat(),
            3 => [b"APIC".as_slice(), &size, &[0, 0]].concat(),
            _ => {
                let flags = if self.unsynchronised { V4_UNSYNCHRONISED } else { 0 };
                [b"APIC".as_slice(), &to_synchsafe(body.len()), &[0, flags]].concat()
            }
        };
        frame.append(&mut body);
        frame
    }

    /// The tag's bytes, none where it has no frames.
    ///
    /// # Errors
    ///
    /// When it is longer than a tag can be.
    fn write(self) -> io::Result<Vec<u8>> {
        if self.frames.is_empty() {
            return Ok(Vec::new());
        }
        let size = self.frames.iter().map(Vec::len).sum::<usize>() + PADDING;
        if size >= TOO_LONG {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        let flags = if self.unsynchronised { UNSYNCHRONISED } else { 0 };
        let mut bytes = Vec::with_capacity(HEAD + size);
        bytes.extend([b'I', b'D', b'3', self.major, 0, flags]);
        bytes.extend(to_synchsafe(size));
        for frame in self.frames {
            bytes.extend(frame);
        }
        bytes.resize(HEAD + size, 0);
        Ok(bytes)
    }
}

/// The frames in `rest`, with sizes that are `plain_sizes` or not, up to the padding.
///
/// # Errors
///
/// When they don't follow one another up to there.
fn split(major: u8, mut rest: &[u8], plain_sizes: bool) -> io::Result<Vec<Vec<u8>>> {
    let (name, head) = if major == 2 { (3, 6) } else { (4, HEAD) };
    let mut frames = Vec::new();
    while rest.first().is_some_and(|byte| *byte != 0) {
        let is_name = |byte: &u8| byte.is_ascii_uppercase() || byte.is_ascii_digit() || *byte == b' ';
        let begins = rest.get(..head).ok_or_else(damaged)?;
        if !begins.iter().take(name).all(is_name) {
            return Err(damaged());
        }
        let size = &begins[name..name * 2];
        let size = match size.first_chunk::<4>() {
            Some(size) if major == 4 && !plain_sizes => synchsafe(*size).ok_or_else(damaged)?,
            _ => plain(size),
        };
        let (frame, after) = head
            .checked_add(size)
            .and_then(|end| rest.split_at_checked(end))
            .ok_or_else(damaged)?;
        let mut frame = frame.to_vec();
        if plain_sizes {
            if size >= TOO_LONG {
                return Err(damaged());
            }
            frame[4..8].copy_from_slice(&to_synchsafe(size));
        }
        frames.push(frame);
        rest = after;
    }
    Ok(frames)
}

/// The tag `old` with `cover` as its front cover, or without any picture. `old` is empty where there is no tag yet, and
/// what comes back is where there is none any more.
///
/// # Errors
///
/// When something of `old` would be lost, or the tag is longer than one can be.
pub(super) fn with_cover(old: &[u8], cover: Option<&Cover>) -> io::Result<Vec<u8>> {
    let mut tag = if old.is_empty() {
        Tag {
            // The one that Windows reads and writes.
            major: 3,
            unsynchronised: false,
            frames: Vec::new(),
        }
    } else {
        Tag::read(old)?
    };
    tag.set(cover);
    tag.write()
}
