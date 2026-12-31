//! Reading a tar archive's entries as its headers go by: ustar, GNU long names and links, and PAX
//! headers (path, link, size and time), with every header's checksum checked. Glint reads tar itself
//! rather than with the tar crate, which reads a GNU long name or a PAX header into memory however
//! big it says it is.

use super::tree::{Item, UNREADABLE};
use super::{Bomb, Damage, Failure, Unreadable};
use glint_model::num::{saturating_i64, usize_from_u64};
use std::io::{self, Read};

/// The longest name a GNU long-name entry may give (Windows' paths stop well before).
const MAX_LONG_NAME: u64 = 64 << 10;
/// The biggest PAX header read.
const MAX_PAX: u64 = 1 << 20;
/// Sizes past this are taken for damage (no disk holds an entry that big).
const MAX_SIZE: u64 = 1 << 62;

/// Where an entry's bytes are in the (decompressed) tar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Data {
    /// `size` bytes at `offset`.
    At { offset: u64, size: u64 },
    /// A link's target, given as a small file holding it (as zips' links are extracted).
    Inline(Box<[u8]>),
    /// A hard link to an earlier entry: its bytes (resolved once all are read).
    LinkTo(String),
    /// Nothing to read: a folder, or what can't be extracted (`problem`).
    None,
}

/// One entry: what the tree shows of it, and where its bytes are.
#[derive(Debug, Clone)]
pub(super) struct Entry {
    pub item: Item,
    pub data: Data,
    pub problem: Option<Failure>,
}

/// Whether a 512-byte block looks like a tar header: "ustar" at 257, or (old tars) a checksum that
/// adds up.
pub(super) fn is_header(block: &[u8]) -> bool {
    block.len() >= 512
        && (block.get(257..).is_some_and(|at| at.starts_with(b"ustar")) || checksum_ok(block))
        && block.iter().any(|&b| b != 0)
}

fn checksum_ok(block: &[u8]) -> bool {
    let Some(stored) = block.get(148..156).and_then(number) else {
        return false;
    };
    let unsigned: u64 = block
        .iter()
        .enumerate()
        .map(|(i, &b)| {
            if (148..156).contains(&i) {
                u64::from(b' ')
            } else {
                u64::from(b)
            }
        })
        .sum();
    let signed: i64 = block
        .iter()
        .enumerate()
        .map(|(i, &b)| {
            if (148..156).contains(&i) {
                i64::from(b' ')
            } else {
                i64::from(b.cast_signed())
            }
        })
        .sum();
    stored == unsigned || stored.cast_signed() == signed
}

/// A header's number: octal digits (spaces and NULs around them), or base-256 when the high bit of
/// the first byte is set (GNU's way for sizes past 8 GB).
fn number(field: &[u8]) -> Option<u64> {
    if let Some((&first, rest)) = field.split_first()
        && first & 0x80 != 0
    {
        let mut value = u64::from(first & 0x7F);
        for &b in rest {
            value = value.checked_mul(256)?.checked_add(u64::from(b))?;
        }
        return Some(value);
    }
    let digits = field
        .iter()
        .copied()
        .skip_while(|&b| b == b' ' || b == 0)
        .take_while(|&b| (b'0'..=b'7').contains(&b));
    let mut value = 0u64;
    let mut any = false;
    for d in digits {
        value = value.checked_mul(8)?.checked_add(u64::from(d - b'0'))?;
        any = true;
    }
    // An all-blank field is 0 (some writers leave the mtime of a link empty).
    Some(if any { value } else { 0 })
}

/// A header's time field (seconds since 1970) in milliseconds, 0 when it doesn't read. A base-256 field is two's
/// complement (GNU writes times before 1970 that way) and can hold more than `i64` does, so the time saturates at
/// the earliest and the latest there is.
fn header_time(field: &[u8]) -> i64 {
    let seconds = match field.split_first() {
        Some((&first, rest)) if first & 0x80 != 0 => {
            let mut value = i128::from(first & 0x7F);
            for &b in rest {
                value = value * 256 + i128::from(b);
            }
            if first & 0x40 != 0 {
                value -= 1i128 << (8 * field.len() - 1);
            }
            i64::try_from(value).unwrap_or(if value < 0 { i64::MIN } else { i64::MAX })
        }
        _ => i64::try_from(number(field).unwrap_or(0)).unwrap_or(i64::MAX),
    };
    seconds.saturating_mul(1000)
}

/// A NUL-ended text field.
fn text(field: &[u8]) -> &[u8] {
    field.split(|&b| b == 0).next().unwrap_or_default()
}

fn name(bytes: &[u8]) -> String {
    super::read::zip_name(bytes, true)
}

/// Reads exactly `n` bytes into a buffer, failing at the end of the tar.
///
/// # Errors
///
/// When the tar ends before `n` bytes or can't be read.
fn read_vec(reader: &mut impl Read, n: u64) -> Result<Vec<u8>, Failure> {
    let mut buf = Vec::with_capacity(usize_from_u64(n));
    reader.take(n).read_to_end(&mut buf)?;
    if buf.len() as u64 != n {
        return Err(Failure::Damaged(Damage::EndsEarly));
    }
    Ok(buf)
}

/// How `walk` passes over data it doesn't need: by reading it (a compressed stream), or with a
/// seek (a plain tar on disk). Returns how many bytes it passed.
pub(super) type Skip<'a, R> = &'a mut dyn FnMut(&mut R, u64) -> io::Result<u64>;

/// Passes over `n` bytes by reading them.
///
/// # Errors
///
/// When `reader` fails.
pub(super) fn read_through<R: Read>(reader: &mut R, n: u64) -> io::Result<u64> {
    io::copy(&mut reader.take(n), &mut io::sink())
}

/// Passes over `n` bytes with `skip_by`.
///
/// # Errors
///
/// When the tar ends first, or `skip_by` fails.
fn skip<R: Read>(reader: &mut R, n: u64, skip_by: Skip<'_, R>) -> Result<(), Failure> {
    if n > 0 && skip_by(reader, n)? != n {
        return Err(Failure::Damaged(Damage::EndsEarly));
    }
    Ok(())
}

/// The bytes an entry of `size` takes: whole 512-byte blocks.
///
/// # Errors
///
/// When they are more than a `u64` counts.
fn padded(size: u64) -> Result<u64, Failure> {
    size.div_ceil(512).checked_mul(512).ok_or_else(past_any_disk)
}

/// `at` moved on by `by` bytes, the stream's position after them.
///
/// # Errors
///
/// When it is past what a `u64` counts.
fn moved(at: u64, by: u64) -> Result<u64, Failure> {
    at.checked_add(by).ok_or_else(past_any_disk)
}

/// A tar whose entries reach past what any disk holds.
fn past_any_disk() -> Failure {
    Failure::Damaged(Damage::TarPastAnyDisk)
}

/// A PAX `size` record's value.
#[derive(Clone, Copy)]
enum PaxSize {
    /// A size no greater than [`MAX_SIZE`].
    Bytes(u64),
    /// One that doesn't read as a number, or is past [`MAX_SIZE`], as a header's own size can't be.
    Wrong,
}

/// PAX records ("length key=value\n"): path, linkpath, size and mtime are what Glint uses.
#[derive(Default)]
struct Pax {
    path: Option<String>,
    link: Option<String>,
    size: Option<PaxSize>,
    mtime: Option<i64>,
}

fn parse_pax(bytes: &[u8], into: &mut Pax) {
    let mut rest = bytes;
    // Each record's length counts the whole record: the length itself, the space and the newline.
    while let Some(space) = rest.iter().position(|&b| b == b' ') {
        let len = rest
            .get(..space)
            .and_then(|l| std::str::from_utf8(l).ok())
            .and_then(|l| l.parse::<usize>().ok());
        let Some((record, after)) = len
            .filter(|&len| len > space)
            .and_then(|len| rest.split_at_checked(len))
        else {
            return;
        };
        let record = record.get(space + 1..).unwrap_or_default();
        let record = record.strip_suffix(b"\n").unwrap_or(record);
        let mut halves = record.splitn(2, |&b| b == b'=');
        if let (Some(key), Some(value)) = (halves.next(), halves.next()) {
            match key {
                b"path" => into.path = Some(name(value)),
                b"linkpath" => into.link = Some(name(value)),
                b"size" => {
                    let size = std::str::from_utf8(value).ok().and_then(|v| v.parse::<u64>().ok());
                    into.size = Some(size.filter(|&s| s <= MAX_SIZE).map_or(PaxSize::Wrong, PaxSize::Bytes));
                }
                b"mtime" => {
                    into.mtime = std::str::from_utf8(value)
                        .ok()
                        .and_then(|v| v.parse::<f64>().ok())
                        .map(|s| saturating_i64(s * 1000.0));
                }
                _ => {}
            }
        }
        rest = after;
    }
}

/// What extended headers say about the next entry (and, for the time, about every one after).
#[derive(Default)]
struct Pending {
    long_name: Option<String>,
    long_link: Option<String>,
    pax: Pax,
    global_mtime: Option<i64>,
}

/// Reads the data of an extended header of `kind` (`size` bytes, padded to blocks) into `pending`,
/// and returns the bytes it took in the stream.
///
/// # Errors
///
/// When the header is bigger than a tar's names or extended headers may be, or the tar ends in it or can't be read.
fn read_extended<R: Read>(
    reader: &mut R,
    kind: u8,
    size: u64,
    skip_by: Skip<'_, R>,
    pending: &mut Pending,
) -> Result<u64, Failure> {
    if matches!(kind, b'L' | b'K') && size > MAX_LONG_NAME {
        return Err(Failure::Bomb(Bomb::TarName(size)));
    }
    if matches!(kind, b'x' | b'g') && size > MAX_PAX {
        return Err(Failure::Bomb(Bomb::TarHeader(size)));
    }
    let bytes = read_vec(reader, size)?;
    let whole = padded(size)?;
    skip(reader, whole - size, skip_by)?;
    match kind {
        // GNU long name and link name: the next header's, in this entry's data.
        b'L' => pending.long_name = Some(name(text(&bytes))),
        b'K' => pending.long_link = Some(name(text(&bytes))),
        // PAX: for the next entry ('x'), or for every one after ('g', of which only the time counts).
        b'x' => parse_pax(&bytes, &mut pending.pax),
        _ => {
            let mut global = Pax::default();
            parse_pax(&bytes, &mut global);
            pending.global_mtime = global.mtime.or(pending.global_mtime);
        }
    }
    Ok(whole)
}

/// The entry a header block of `kind` describes, whose data starts `data_at` bytes into the stream
/// (none for devices, FIFOs and volume labels), and how many bytes of data it stores.
///
/// # Errors
///
/// When a PAX header gives the entry a size that doesn't read, or that no disk holds.
fn entry_of(
    block: &[u8; 512],
    kind: u8,
    size: u64,
    data_at: u64,
    pending: &mut Pending,
) -> Result<(u64, Listed), Failure> {
    let ustar = block[257..263] == *b"ustar\0";
    // Each pending name is taken even when another wins, so none is left over for the next entry.
    let long_name = pending.long_name.take();
    let path = pending.pax.path.take().or(long_name).unwrap_or_else(|| {
        let own = text(&block[..100]);
        // ustar's prefix holds the folders of a path too long for the name field.
        let prefix = if ustar { text(&block[345..500]) } else { &[] };
        if prefix.is_empty() {
            name(own)
        } else {
            format!("{}/{}", name(prefix), name(own))
        }
    });
    let long_link = pending.long_link.take();
    let link = pending
        .pax
        .link
        .take()
        .or(long_link)
        .unwrap_or_else(|| name(text(&block[157..257])));
    let size = match pending.pax.size.take() {
        Some(PaxSize::Bytes(size)) => size,
        Some(PaxSize::Wrong) => return Err(Failure::Damaged(Damage::PaxNoSize)),
        None => size,
    };
    let modified = pending
        .pax
        .mtime
        .take()
        .or(pending.global_mtime)
        .unwrap_or_else(|| header_time(&block[136..148]));
    // Only what Windows has: read-only when nobody may write it.
    let mode = number(&block[100..108]).unwrap_or(0o644);
    let attrs = u32::from(mode & 0o222 == 0);
    // What the entry's own header says it stores (a hard link's data is its target's).
    let stored = match kind {
        b'1'..=b'6' => 0,
        _ => size,
    };
    let item = |dir: bool, size: u64, attrs: u32| Item {
        path: path.clone(),
        dir,
        size,
        modified,
        attrs,
    };
    let entry = match kind {
        b'5' | b'D' => Entry {
            item: item(true, 0, attrs),
            data: Data::None,
            problem: None,
        },
        // A symlink: a small file holding where it points.
        b'2' => Entry {
            item: item(false, link.len() as u64, attrs),
            data: Data::Inline(link.into_bytes().into_boxed_slice()),
            problem: None,
        },
        b'1' => Entry {
            item: item(false, 0, attrs),
            data: Data::LinkTo(link),
            problem: None,
        },
        // Devices and FIFOs have no data worth a file; a volume label isn't an entry.
        b'3' | b'4' | b'6' => return Ok((stored, Listed::Not(Some(path)))),
        b'V' => return Ok((stored, Listed::Not(None))),
        b'S' | b'M' => {
            let what = if kind == b'S' {
                Unreadable::SparseTarFile
            } else {
                Unreadable::SplitTar
            };
            Entry {
                item: item(false, size, attrs | UNREADABLE),
                data: Data::None,
                problem: Some(Failure::Unreadable(what)),
            }
        }
        // Regular files, contiguous files, and (as POSIX says to) any type not known.
        _ => Entry {
            item: item(false, size, attrs),
            data: Data::At { offset: data_at, size },
            problem: None,
        },
    };
    Ok((stored, Listed::Entry(entry)))
}

/// Walks a tar's headers from the start of `reader` (decompressed), passing over its data with
/// `skip_by`, and returns every entry in the order stored. `max_entries` keeps a crafted tar from
/// filling memory.
///
/// # Errors
///
/// When a header's checksum or size is wrong, a name or extended header is too big, the tar ends too early or can't be
/// read, or it has more than `max_entries` entries.
pub(super) fn walk<R: Read>(reader: &mut R, max_entries: usize, skip_by: Skip<'_, R>) -> Result<Vec<Entry>, Failure> {
    walk_all(reader, max_entries, skip_by).map(|walked| walked.entries)
}

/// What is in a tar.
pub(super) struct Walked {
    pub(super) entries: Vec<Entry>,
    /// The paths of what isn't an entry: devices and FIFOs.
    pub(super) devices: Vec<String>,
    /// It has the block of zeros that a tar ends with.
    pub(super) has_end: bool,
}

/// [`walk`], with what isn't an entry.
///
/// # Errors
///
/// Those of [`walk`].
pub(super) fn walk_all<R: Read>(reader: &mut R, max_entries: usize, skip_by: Skip<'_, R>) -> Result<Walked, Failure> {
    let mut entries = Vec::new();
    let mut devices = Vec::new();
    let mut at = 0u64;
    let mut pending = Pending::default();
    let mut block = [0u8; 512];
    let has_end = loop {
        // The end: a block of zeros (two, by the book; one, or none, from tools that stop early).
        let got = read_block(reader, &mut block)?;
        if !got || block.iter().all(|&b| b == 0) {
            break got;
        }
        at = moved(at, 512)?;
        if !checksum_ok(&block) {
            return Err(Failure::Damaged(Damage::TarChecksum));
        }
        let kind = block[156];
        let size = number(&block[124..136])
            .filter(|&s| s <= MAX_SIZE)
            .ok_or(Failure::Damaged(Damage::TarNoSize))?;
        if matches!(kind, b'L' | b'K' | b'x' | b'g') {
            at = moved(at, read_extended(reader, kind, size, skip_by, &mut pending)?)?;
            continue;
        }
        let (stored, entry) = entry_of(&block, kind, size, at, &mut pending)?;
        let whole = padded(stored)?;
        skip(reader, whole, skip_by)?;
        at = moved(at, whole)?;
        let entry = match entry {
            Listed::Entry(entry) => entry,
            Listed::Not(device) => {
                devices.extend(device.filter(|_| devices.len() < max_entries));
                continue;
            }
        };
        if entries.len() >= max_entries {
            return Err(Failure::TooManyEntries(entries.len() + 1));
        }
        entries.push(entry);
    };
    resolve_links(&mut entries);
    Ok(Walked {
        entries,
        devices,
        has_end,
    })
}

/// What becomes of an entry of a tar that is copied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Fate {
    Stays,
    Goes,
    /// It gets this path, with "/" between folders and none at the end.
    Becomes(String),
}

/// What a header of a tar stands for.
enum Listed {
    /// An entry that [`walk`] gives.
    Entry(Entry),
    /// Nothing that is shown: a device or a FIFO, with its path, or the label of a tape.
    Not(Option<String>),
}

/// What becomes of the entries of a tar that is copied.
pub(super) struct Fates<'a> {
    /// Of each entry [`walk`] would give, by its place there.
    pub(super) of: &'a dyn Fn(usize) -> Fate,
    /// Of a device or a FIFO, by its path. The window doesn't show them, so they go and move with their folder.
    pub(super) of_unlisted: &'a dyn Fn(&str) -> Fate,
}

/// Why a tar couldn't be copied.
#[derive(Debug)]
pub(super) enum CopyError {
    /// It can't be read.
    Source(Failure),
    /// The copy can't be written.
    Write(io::Error),
    /// The entry with this path is only a link to one that goes.
    LinkedTo(String),
    /// There is something behind the tar's end, like a second tar, which would be lost.
    MoreBehind,
}

impl From<Failure> for CopyError {
    fn from(failure: Failure) -> Self {
        CopyError::Source(failure)
    }
}

/// Copies the entries of the tar in `reader` (decompressed) into `out` as they are stored, but for those that go or get
/// another path by `fates`. The end of the tar isn't written. A hard link to an entry with a new path follows it.
///
/// # Errors
///
/// When the tar can't be read, as [`walk`], the copy can't be written, an entry that stays is a hard link to one that
/// goes, or there is more behind the tar's end.
pub(super) fn copy(reader: &mut impl Read, out: &mut impl io::Write, fates: &Fates) -> Result<(), CopyError> {
    let clean = |p: &str| p.trim_start_matches("./").trim_matches('/').to_string();
    // What became of the last entry with each path so far, for links to it.
    let mut so_far: std::collections::HashMap<String, Fate> = std::collections::HashMap::new();
    let mut pending = Pending::default();
    // The extended headers of the next entry, each as its kind and all its blocks.
    let mut before: Vec<(u8, Vec<u8>)> = Vec::new();
    let mut block = [0u8; 512];
    let mut n = 0;
    loop {
        if !read_block(reader, &mut block)? {
            return Ok(());
        }
        if block.iter().all(|&b| b == 0) {
            return only_zeros(reader);
        }
        if !checksum_ok(&block) {
            return Err(Failure::Damaged(Damage::TarChecksum).into());
        }
        let kind = block[156];
        let size = number(&block[124..136])
            .filter(|&s| s <= MAX_SIZE)
            .ok_or(Failure::Damaged(Damage::TarNoSize))?;
        if matches!(kind, b'L' | b'K' | b'x' | b'g') {
            let mut raw = Kept {
                from: reader,
                kept: block.to_vec(),
            };
            read_extended(&mut raw, kind, size, &mut read_through, &mut pending)?;
            let raw = raw.kept;
            if kind == b'g' {
                // For everything after it, whatever becomes of the next entry.
                out.write_all(&raw).map_err(CopyError::Write)?;
            } else {
                before.push((kind, raw));
            }
            continue;
        }
        let (stored, entry) = entry_of(&block, kind, size, 0, &mut pending)?;
        let whole = padded(stored)?;
        let mut becomes = Fate::Stays;
        let mut link = None;
        if let Listed::Not(Some(path)) = &entry {
            becomes = (fates.of_unlisted)(path);
        }
        if let Listed::Entry(entry) = entry {
            becomes = (fates.of)(n);
            n += 1;
            if let Data::LinkTo(target) = &entry.data
                && becomes != Fate::Goes
            {
                match so_far.get(&clean(target)) {
                    Some(Fate::Goes) => return Err(CopyError::LinkedTo(entry.item.path)),
                    Some(Fate::Becomes(new)) => link = Some(new.clone()),
                    Some(Fate::Stays) | None => {}
                }
            }
            if !entry.item.dir {
                so_far.insert(clean(&entry.item.path), becomes.clone());
            }
        }
        let headers = std::mem::take(&mut before);
        let name = match &becomes {
            Fate::Goes => {
                skip(reader, whole, &mut read_through)?;
                continue;
            }
            Fate::Becomes(name) if matches!(kind, b'5' | b'D') => Some(format!("{name}/")),
            Fate::Becomes(name) => Some(name.clone()),
            Fate::Stays => None,
        };
        if name.is_some() || link.is_some() {
            out.write_all(&renamed(&headers, block, name.as_deref(), link.as_deref()))
        } else {
            headers
                .iter()
                .try_for_each(|(_, raw)| out.write_all(raw))
                .and_then(|()| out.write_all(&block))
        }
        .map_err(CopyError::Write)?;
        copy_data(reader, out, whole)?;
    }
}

/// Reads on to the end of `reader`, where a tar's padding is all that may be left.
///
/// # Errors
///
/// [`CopyError::MoreBehind`] when there is anything but zeros, or when it can't be read.
fn only_zeros(reader: &mut impl Read) -> Result<(), CopyError> {
    let mut piece = vec![0u8; 64 << 10];
    loop {
        match reader.read(&mut piece) {
            Ok(0) => return Ok(()),
            Ok(n) if piece.iter().take(n).all(|&b| b == 0) => {}
            Ok(_) => return Err(CopyError::MoreBehind),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(Failure::from(e).into()),
        }
    }
}

/// Copies the `whole` bytes of an entry's data.
///
/// # Errors
///
/// When the tar ends first or can't be read, or the copy can't be written.
fn copy_data(reader: &mut impl Read, out: &mut impl io::Write, whole: u64) -> Result<(), CopyError> {
    let mut left = whole;
    let mut piece = vec![0u8; usize_from_u64(whole.min(256 << 10))];
    while left > 0 {
        let most = usize_from_u64(left.min(piece.len() as u64));
        let n = match reader.read(piece.get_mut(..most).unwrap_or_default()) {
            Ok(0) => return Err(Failure::Damaged(Damage::EndsEarly).into()),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(Failure::from(e).into()),
        };
        out.write_all(piece.get(..n).unwrap_or_default())
            .map_err(CopyError::Write)?;
        left -= n as u64;
    }
    Ok(())
}

/// Reads on from `from` and keeps what was read.
struct Kept<'a, R> {
    from: &'a mut R,
    kept: Vec<u8>,
}

impl<R: Read> Read for Kept<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.from.read(buf)?;
        self.kept.extend_from_slice(buf.get(..n).unwrap_or_default());
        Ok(n)
    }
}

/// The headers of an entry with another `name` or `link` target: its extended `headers` in one PAX header, where there
/// is anything the header's own fields can't say, and its own header `block`.
fn renamed(headers: &[(u8, Vec<u8>)], mut block: [u8; 512], name: Option<&str>, link: Option<&str>) -> Vec<u8> {
    let mut records: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    for (kind, raw) in headers {
        let size = raw.get(124..136).and_then(number).map_or(0, usize_from_u64);
        let data = raw.get(512..512 + size).unwrap_or_default();
        match kind {
            b'L' => records.push((b"path".into(), text(data).into())),
            b'K' => records.push((b"linkpath".into(), text(data).into())),
            _ => records.extend(pax_records(data).map(|(key, value)| (key.into(), value.into()))),
        }
    }
    let mut own = |keys: &[&[u8]], new: &str, field: std::ops::Range<usize>, block: &mut [u8; 512]| {
        records.retain(|(key, _)| !keys.contains(&key.as_slice()));
        let fits = new.is_ascii() && new.len() <= field.len();
        if !fits {
            records.push((keys.first().map(|key| key.to_vec()).unwrap_or_default(), new.into()));
        }
        // For a program that knows no PAX headers, as much of it as goes in.
        let short = new.bytes().map(|b| if b.is_ascii() { b } else { b'_' });
        let short = short.chain(std::iter::repeat(0));
        for (to, from) in block.get_mut(field).unwrap_or_default().iter_mut().zip(short) {
            *to = from;
        }
    };
    if let Some(name) = name {
        own(&[b"path", b"GNU.sparse.name"], name, 0..100, &mut block);
        if block[257..263] == *b"ustar\0" {
            // The folders of a path too long for the name field.
            block[345..500].fill(0);
        }
    }
    if let Some(link) = link {
        own(&[b"linkpath"], link, 157..257, &mut block);
    }
    block[148..156].fill(b' ');
    let sum: u64 = block.iter().map(|&b| u64::from(b)).sum();
    block[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    let mut all = Vec::new();
    if !records.is_empty() {
        let data: Vec<u8> = records.iter().flat_map(|(key, value)| pax_record(key, value)).collect();
        let mut header = ::tar::Header::new_ustar();
        header.set_entry_type(::tar::EntryType::XHeader);
        header.as_mut_bytes()[..11].copy_from_slice(b"PaxHeader/x");
        header.set_mode(0o644);
        header.set_size(data.len() as u64);
        header.set_cksum();
        all.extend_from_slice(header.as_bytes());
        all.extend_from_slice(&data);
        all.resize(all.len().next_multiple_of(512), 0);
    }
    all.extend_from_slice(&block);
    all
}

/// The records of a PAX header, as key and value.
fn pax_records(bytes: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    let mut rest = bytes;
    std::iter::from_fn(move || {
        let space = rest.iter().position(|&b| b == b' ')?;
        let len = std::str::from_utf8(rest.get(..space)?).ok()?.parse::<usize>().ok()?;
        let (record, after) = rest.split_at_checked(len).filter(|_| len > space)?;
        rest = after;
        let record = record.get(space + 1..)?;
        let record = record.strip_suffix(b"\n").unwrap_or(record);
        let equals = record.iter().position(|&b| b == b'=')?;
        Some((record.get(..equals)?, record.get(equals + 1..)?))
    })
}

/// One PAX record: its length, which counts itself, the key and the value.
fn pax_record(key: &[u8], value: &[u8]) -> Vec<u8> {
    let rest = key.len() + value.len() + 3;
    let mut len = rest + 1;
    while len != rest + len.to_string().len() {
        len = rest + len.to_string().len();
    }
    let mut record = format!("{len} ").into_bytes();
    record.extend_from_slice(key);
    record.push(b'=');
    record.extend_from_slice(value);
    record.push(b'\n');
    record
}

/// Reads one block; false at a clean end of the stream.
///
/// # Errors
///
/// When `reader` fails.
fn read_block(reader: &mut impl Read, block: &mut [u8; 512]) -> Result<bool, Failure> {
    let mut got = 0;
    while got < 512 {
        match reader.read(block.get_mut(got..).unwrap_or_default()) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(Failure::from(e)),
        }
    }
    match got {
        0 => Ok(false),
        512 => Ok(true),
        _ => Err(Failure::Damaged(Damage::EndsInTarHeader)),
    }
}

/// A hard link reads its target's bytes: the last entry before it with that path. One whose target
/// isn't there can't be extracted.
fn resolve_links(entries: &mut [Entry]) {
    let clean = |p: &str| p.trim_start_matches("./").trim_matches('/').to_string();
    // Each path's last entry so far: a place in `entries` before the one being resolved.
    let mut by_path: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for i in 0..entries.len() {
        let Some((before, [entry, ..])) = entries.split_at_mut_checked(i) else {
            break;
        };
        if let Data::LinkTo(target) = entry.data.clone() {
            match by_path
                .get(&clean(&target))
                .and_then(|&t| before.get(t))
                .map(|t| (t.data.clone(), t.item.size))
            {
                Some((Data::At { offset, size }, _)) => {
                    entry.data = Data::At { offset, size };
                    entry.item.size = size;
                }
                Some((Data::Inline(bytes), size)) => {
                    entry.data = Data::Inline(bytes);
                    entry.item.size = size;
                }
                _ => {
                    entry.data = Data::None;
                    entry.item.attrs |= UNREADABLE;
                    entry.problem = Some(Failure::Damaged(Damage::LinkToNothing(target.clone())));
                }
            }
        }
        if !entry.item.dir {
            by_path.insert(clean(&entry.item.path), i);
        }
    }
}

#[cfg(test)]
pub(super) mod testing {
    /// A tar header block for `path`, of `kind`, `size` bytes, with a correct checksum.
    pub(crate) fn header(path: &str, kind: u8, size: u64, link: &str) -> [u8; 512] {
        let mut block = [0u8; 512];
        block[..path.len().min(100)].copy_from_slice(&path.as_bytes()[..path.len().min(100)]);
        block[100..107].copy_from_slice(b"0000644");
        block[124..135].copy_from_slice(format!("{size:011o}").as_bytes());
        block[136..147].copy_from_slice(b"14727123000");
        block[156] = kind;
        block[157..157 + link.len()].copy_from_slice(link.as_bytes());
        block[257..263].copy_from_slice(b"ustar\0");
        block[263..265].copy_from_slice(b"00");
        summed(block)
    }

    /// `block` with its checksum made right for what it holds.
    pub(crate) fn summed(mut block: [u8; 512]) -> [u8; 512] {
        block[148..156].copy_from_slice(b"        ");
        let sum: u64 = block.iter().map(|&b| u64::from(b)).sum();
        block[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
        block
    }

    /// A tar of these headers, each followed by its data padded to a block, and the two empty blocks that end it.
    pub(crate) fn tar_of(parts: &[(&[u8; 512], &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        for (head, data) in parts {
            out.extend_from_slice(*head);
            out.extend_from_slice(data);
            out.resize(out.len().div_ceil(512) * 512, 0);
        }
        out.extend([0u8; 1024]);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{header, summed, tar_of};
    use super::*;

    #[test]
    fn reads_numbers_in_octal_and_base_256() {
        assert_eq!(number(b"00000001750\0"), Some(1000));
        assert_eq!(number(b"   1750 \0"), Some(1000));
        assert_eq!(number(b"\0\0\0\0"), Some(0));
        assert_eq!(number(&[0x80, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0]), Some(2 << 32));
    }

    #[test]
    fn a_gnu_time_before_1970_reads_negative() {
        // GNU writes a time before 1970 as two's complement in base-256, where all ones is -1 second.
        assert_eq!(header_time(&[0xFF; 12]), -1000);
        assert_eq!(header_time(&[0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]), 0);
    }

    #[test]
    fn a_time_past_what_a_clock_holds_saturates() {
        let dated = |name: &str, field: [u8; 12]| {
            let mut block = header(name, b'0', 0, "");
            block[136..148].copy_from_slice(&field);
            summed(block)
        };
        let base_256 = |n: u64| {
            let mut field = [0x80; 12];
            field[1..4].fill(0);
            field[4..].copy_from_slice(&n.to_be_bytes());
            field
        };
        // A PAX record counts its own length's digits and the space: 2 + 1 + 13 = 16.
        let pax = "16 mtime=-1e300\n";
        let tar = tar_of(&[
            (&dated("seconds.txt", base_256(1_700_000_000)), b""),
            (&dated("past-millis.txt", base_256(i64::MAX.cast_unsigned())), b""),
            (&dated("past-i64.txt", base_256(u64::MAX)), b""),
            (&header("pax", b'x', pax.len() as u64, ""), pax.as_bytes()),
            (&header("ancient.txt", b'0', 0, ""), b""),
        ]);
        let entries = walk(&mut tar.as_slice(), 100, &mut read_through).unwrap();
        let times: Vec<i64> = entries.iter().map(|e| e.item.modified).collect();
        assert_eq!(times, [1_700_000_000_000, i64::MAX, i64::MAX, i64::MIN]);
    }

    #[test]
    fn walks_files_folders_links_and_long_names() {
        let long = format!("{}/deep.txt", "folder".repeat(30));
        // A PAX record counts its own length's digits and the space: 2 + 1 + 19 = 22.
        let pax = format!("{} path=pax-named.txt\n", "path=pax-named.txt\n".len() + 3);
        let tar = tar_of(&[
            (&header("docs/", b'5', 0, ""), b""),
            (&header("docs/a.txt", b'0', 5, ""), b"hello"),
            (
                &header("././@LongLink", b'L', long.len() as u64 + 1, ""),
                format!("{long}\0").as_bytes(),
            ),
            (&header("short", b'0', 3, ""), b"abc"),
            (&header("pax", b'x', pax.len() as u64, ""), pax.as_bytes()),
            (&header("ignored.txt", b'0', 2, ""), b"hi"),
            (&header("docs/link", b'2', 0, "a.txt"), b""),
            (&header("docs/hard.txt", b'1', 0, "docs/a.txt"), b""),
            (&header("dev", b'3', 0, ""), b""),
        ]);
        let entries = walk(&mut tar.as_slice(), 100, &mut read_through).unwrap();
        let paths: Vec<&str> = entries.iter().map(|e| e.item.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "docs/",
                "docs/a.txt",
                long.as_str(),
                "pax-named.txt",
                "docs/link",
                "docs/hard.txt"
            ]
        );
        assert!(entries[0].item.dir);
        assert_eq!(entries[1].data, Data::At { offset: 1024, size: 5 });
        assert_eq!(entries[4].data, Data::Inline(b"a.txt".to_vec().into_boxed_slice()));
        assert_eq!(
            (entries[5].data.clone(), entries[5].item.size),
            (Data::At { offset: 1024, size: 5 }, 5),
            "a hard link reads its target"
        );
        assert_eq!(entries[1].item.modified, 0o14_727_123_000 * 1000);
    }

    #[test]
    fn refuses_what_a_crafted_tar_could_do() {
        // A long name claiming gigabytes, a PAX header too, a bad checksum, data cut short.
        let huge = tar_of(&[(&header("././@LongLink", b'L', 4 << 30, ""), b"")]);
        assert!(matches!(
            walk(&mut huge.as_slice(), 100, &mut read_through),
            Err(Failure::Bomb(_))
        ));
        let pax = tar_of(&[(&header("pax", b'x', 2 << 20, ""), b"")]);
        assert!(matches!(
            walk(&mut pax.as_slice(), 100, &mut read_through),
            Err(Failure::Bomb(_))
        ));
        let mut bad = header("a.txt", b'0', 1, "");
        bad[0] = b'b';
        assert!(matches!(
            walk(&mut tar_of(&[(&bad, b"x")]).as_slice(), 100, &mut read_through),
            Err(Failure::Damaged(_))
        ));
        let cut = &tar_of(&[(&header("a.txt", b'0', 5000, ""), &[1; 5000])])[..2000];
        assert!(walk(&mut &cut[..], 100, &mut read_through).is_err());
        let many: Vec<_> = (0..5).map(|i| header(&format!("{i}.txt"), b'0', 0, "")).collect();
        let parts: Vec<(&[u8; 512], &[u8])> = many.iter().map(|h| (h, &b""[..])).collect();
        assert!(matches!(
            walk(&mut tar_of(&parts).as_slice(), 3, &mut read_through),
            Err(Failure::TooManyEntries(_))
        ));
        // A hard link to nothing can't be extracted; sparse files say so.
        let tar = tar_of(&[
            (&header("lost", b'1', 0, "nowhere"), b""),
            (&header("sparse", b'S', 10, ""), &[0; 10]),
        ]);
        let entries = walk(&mut tar.as_slice(), 100, &mut read_through).unwrap();
        assert!(
            entries
                .iter()
                .all(|e| e.problem.is_some() && e.item.attrs & UNREADABLE != 0)
        );
        assert!(is_header(&header("x", b'0', 0, "")) && !is_header(&[0u8; 512]) && !is_header(b"hello"));
    }

    /// A PAX record `key=value`, its length counting its own digits, the space and the line end.
    fn pax_record(key: &str, value: &str) -> String {
        let body = format!(" {key}={value}\n");
        let mut len = body.len() + 1;
        while len.to_string().len() + body.len() != len {
            len = len.to_string().len() + body.len();
        }
        format!("{len}{body}")
    }

    /// A tar of one file whose PAX header gives its size as `size`, with `data` after it.
    fn sized_by_pax(size: &str, data: &[u8]) -> Vec<u8> {
        let pax = pax_record("size", size);
        let pax_header = header("pax", b'x', pax.len() as u64, "");
        tar_of(&[(&pax_header, pax.as_bytes()), (&header("big.bin", b'0', 0, ""), data)])
    }

    /// A PAX size is held to what a header's own size may be: one past it, or one that doesn't read, is damage.
    /// The largest a `u64` holds overflowed the entry's blocks before.
    #[test]
    fn a_pax_size_is_held_to_what_a_header_may_give() {
        let read = |tar: Vec<u8>| walk(&mut tar.as_slice(), 100, &mut read_through);
        assert!(matches!(read(sized_by_pax("3", b"abc")), Ok(entries) if entries[0].item.size == 3));
        for size in [u64::MAX.to_string(), (MAX_SIZE + 1).to_string(), "12x".into()] {
            assert!(
                matches!(read(sized_by_pax(&size, b"")), Err(Failure::Damaged(_))),
                "size={size}"
            );
        }
        assert_eq!(padded(MAX_SIZE).ok(), Some(MAX_SIZE));
        assert!(padded(u64::MAX).is_err() && moved(u64::MAX, 1).is_err());
    }
}
