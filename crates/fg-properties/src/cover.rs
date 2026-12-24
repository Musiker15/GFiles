//! The cover of a song: the picture in its tags. The song itself is written to a copy beside it, which takes its place
//! only once it was read again.

mod atoms;
mod comments;
mod id3;

use crate::details::online_only;
use crate::icons::{Icon, PictureError, upright};
use atoms::Tags;
use glint_win::files::{move_no_replace, replace};
use image::{ImageFormat, ImageReader};
use lofty::ape::ApeTag;
use lofty::config::{ParseOptions, WriteOptions};
use lofty::file::{AudioFile as _, FileType, TaggedFileExt as _};
use lofty::mp4::Mp4File;
use lofty::mpeg::MpegFile;
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::probe::Probe;
use lofty::tag::{Tag, TagExt as _};
use std::error::Error;
use std::fs::{self, File, OpenOptions};
use std::hash::{BuildHasher as _, Hasher as _, RandomState};
use std::io::{self, BufReader, Cursor, Read as _, Seek as _, SeekFrom, Write as _};
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_LOCK_VIOLATION, ERROR_NEGATIVE_SEEK, ERROR_SHARING_VIOLATION,
    ERROR_UNABLE_TO_MOVE_REPLACEMENT, ERROR_UNABLE_TO_MOVE_REPLACEMENT_2, ERROR_UNABLE_TO_REMOVE_REPLACED,
    ERROR_USER_MAPPED_FILE,
};

/// The songs, and films, whose tags can be written.
const SONGS: [&str; 13] = [
    "mp3", "m4a", "m4b", "mp4", "m4v", "3gp", "flac", "ogg", "opus", "wav", "aiff", "aif", "aac",
];
/// The most bytes a cover may have.
const MOST_BYTES: u64 = 10 * 1024 * 1024;
/// How far the length of a song may be off after its tags were written, as it is guessed for some.
const OFF: Duration = Duration::from_millis(100);
/// How often a song that another app has open is tried.
const TRIES: u32 = 5;

/// The types of pictures that count here, as ID3 and all that came after it number them.
const OTHER: u8 = 0;
const FRONT: u8 = 3;

/// A picture that a song can have as its cover.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cover {
    /// The picture's file.
    pub bytes: Vec<u8>,
    pub kind: CoverKind,
}

/// What a cover's bytes are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoverKind {
    Jpeg,
    Png,
}

impl CoverKind {
    fn mime(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
        }
    }
}

impl Cover {
    /// The picture, no larger than a square of `side` pixels. None where it can't be read.
    #[must_use]
    pub fn preview(&self, side: u32) -> Option<Icon> {
        let reader = ImageReader::new(Cursor::new(&self.bytes));
        let whole = upright(reader.with_guessed_format().ok()?).ok()?;
        let small = whole.thumbnail(side, side).into_rgba8();
        let (width, height) = small.dimensions();
        Some(Icon {
            width,
            height,
            rgba: small.into_raw(),
        })
    }

    fn to_picture(&self) -> Picture {
        let kind = match self.kind {
            CoverKind::Jpeg => MimeType::Jpeg,
            CoverKind::Png => MimeType::Png,
        };
        Picture::unchecked(self.bytes.clone())
            .pic_type(PictureType::CoverFront)
            .mime_type(kind)
            .build()
    }
}

/// Whether the file at `path` can have a cover, by its name.
#[must_use]
pub fn takes_cover(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| SONGS.iter().any(|song| extension.eq_ignore_ascii_case(song)))
}

/// The picture at `path` as a cover. One that songs can't have becomes one they can.
///
/// # Errors
///
/// When it can't be opened, is no picture, is too large or only online.
pub fn picture(path: &Path) -> Result<Cover, PictureError> {
    let read = || {
        is_here(path)?;
        let mut bytes = Vec::new();
        File::open(path)?.take(MOST_BYTES + 1).read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    let bytes = read().map_err(PictureError::Io)?;
    if is_too_large(&bytes) {
        return Err(PictureError::OverLimit(MOST_BYTES));
    }
    // Its first bytes say what it is, and not its name.
    let reader = ImageReader::new(Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(PictureError::Io)?;
    let format = reader.format();
    let decoded = upright(reader)?;
    let kind = match format {
        Some(ImageFormat::Jpeg) => CoverKind::Jpeg,
        Some(ImageFormat::Png) => CoverKind::Png,
        _ => {
            let mut bytes = Vec::new();
            decoded.write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)?;
            if is_too_large(&bytes) {
                return Err(PictureError::OverLimit(MOST_BYTES));
            }
            return Ok(Cover {
                bytes,
                kind: CoverKind::Png,
            });
        }
    };
    Ok(Cover { bytes, kind })
}

fn is_too_large(bytes: &[u8]) -> bool {
    u64::try_from(bytes.len()).is_ok_and(|size| size > MOST_BYTES)
}

/// # Errors
///
/// When there is no file at `path`, or its contents are only online ([`io::ErrorKind::Unsupported`]).
fn is_here(path: &Path) -> io::Result<()> {
    if online_only(path)? {
        return Err(io::ErrorKind::Unsupported.into());
    }
    Ok(())
}

/// The file's tags can't be read in a way that keeps all there is in them.
fn damaged() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

/// Which of pictures of these `types` a new front cover takes the place of: the front covers, or else the first one that
/// says nothing of what it shows, as many apps write a cover.
fn front_of(types: &[u8]) -> Vec<usize> {
    let of = |wanted: u8| {
        let all = types.iter().enumerate();
        all.filter(move |(_, kind)| **kind == wanted).map(|(at, _)| at)
    };
    let fronts: Vec<usize> = of(FRONT).collect();
    if fronts.is_empty() {
        of(OTHER).take(1).collect()
    } else {
        fronts
    }
}

/// Which parts of a tag stay when a new cover comes, or none does. `types` are those of the pictures among them.
fn stay(types: &[Option<u8>], comes: bool) -> Vec<bool> {
    let pictures: Vec<u8> = types.iter().copied().flatten().collect();
    let replaced = front_of(&pictures);
    let mut nth = 0;
    let stays = |kind: &Option<u8>| {
        if kind.is_none() {
            return true;
        }
        nth += 1;
        comes && !replaced.contains(&(nth - 1))
    };
    types.iter().map(stays).collect()
}

/// Gives the song at `path` the front cover `cover`, or takes all its pictures out. Everything else stays: its sound, its
/// other tags, its rights, its attributes, the date it was made and its streams.
///
/// # Errors
///
/// When it can't be written, is only online, or something in it would be lost ([`io::ErrorKind::InvalidData`]). Then it
/// is what it was, and there is no copy.
pub fn set_cover(path: &Path, cover: Option<&Cover>) -> io::Result<()> {
    is_here(path)?;
    // A link would be replaced itself, and not what it leads to.
    let path = if fs::symlink_metadata(path)?.is_symlink() {
        fs::canonicalize(path)?
    } else {
        path.to_path_buf()
    };
    if cover.is_none() && has_no_picture(&path) {
        return Ok(());
    }
    if fs::metadata(&path)?.permissions().readonly() {
        return Err(io::Error::from_raw_os_error(ERROR_ACCESS_DENIED.0.cast_signed()));
    }
    rewrite(&path, |mut file, copy| {
        write(&path, &mut file, cover)?;
        file.sync_all()?;
        drop(file);
        check(&path, copy, cover)
    })
    .map_err(without_place)
}

/// Whether the song at `path` can be read and has no picture. There is nothing to take out then, and it stays as it is.
fn has_no_picture(path: &Path) -> bool {
    let options = ParseOptions::new().read_properties(false);
    let read = || {
        let probe = probe(path).ok()?;
        if probe.file_type() == Some(FileType::Mpeg) {
            // An APE tag doesn't count its pictures as such.
            let song = MpegFile::read_from(&mut File::open(path).ok()?, options).ok()?;
            if song.ape().and_then(|tag| without_cover(tag, true)).is_some() {
                return None;
            }
        }
        probe.options(options).read().ok()
    };
    read().is_some_and(|song| song.tags().iter().all(|tag| tag.pictures().is_empty()))
}

/// A copy of a song. It goes away again, unless it `stays` or got another name.
pub(crate) struct Copied {
    path: PathBuf,
    stays: bool,
}

impl Copied {
    pub(crate) fn at(path: PathBuf) -> Self {
        Self { path, stays: false }
    }
}

impl Drop for Copied {
    fn drop(&mut self) {
        if !self.stays {
            fs::remove_file(&self.path).ok();
        }
    }
}

/// Puts a copy in the place of the file at `path`, once `fill` has written it and found it right.
///
/// # Errors
///
/// When `fill` fails or panics, as a library may on a broken file, when the file was changed meanwhile or is gone, or when
/// Windows can't replace it.
pub(crate) fn rewrite(path: &Path, fill: impl FnOnce(File, &Path) -> io::Result<()>) -> io::Result<()> {
    let before = fs::metadata(path)?;
    let (beside, empty) = new_beside(path)?;
    let copy = Copied::at(beside);
    catch_unwind(AssertUnwindSafe(|| fill(empty, &copy.path))).unwrap_or_else(|_| Err(damaged()))?;
    let now = fs::metadata(path)?;
    if now.modified()? != before.modified()? || now.len() != before.len() {
        // Another app has written to it meanwhile.
        return Err(io::Error::from_raw_os_error(ERROR_SHARING_VIOLATION.0.cast_signed()));
    }
    let swapped = swap(path, &copy.path);
    settle(swapped, copy, path)
}

/// What is to be done with `copy` after it was, or wasn't, `swapped` with the file at `path`.
///
/// # Errors
///
/// When it wasn't. Where Windows took the file away and `copy` can't have its name either, `copy` stays: it is all there
/// is.
pub(crate) fn settle(swapped: io::Result<()>, mut copy: Copied, path: &Path) -> io::Result<()> {
    let lost = [ERROR_UNABLE_TO_MOVE_REPLACEMENT, ERROR_UNABLE_TO_MOVE_REPLACEMENT_2];
    match swapped {
        Err(error)
            if lost
                .iter()
                .any(|lost| error.raw_os_error() == Some(lost.0.cast_signed())) =>
        {
            copy.stays = true;
            move_no_replace(&copy.path, path)
        }
        done => done,
    }
}

/// A new file beside `path`, open to be read and written.
///
/// # Errors
///
/// When the folder takes no new file.
fn new_beside(path: &Path) -> io::Result<(PathBuf, File)> {
    loop {
        let random = RandomState::new().build_hasher().finish();
        let copy = path.with_file_name(format!(".gfiles-{random:016x}.tmp"));
        match OpenOptions::new().read(true).write(true).create_new(true).open(&copy) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            opened => return Ok((copy, opened?)),
        }
    }
}

/// Puts `copy` in the place of `path`. While another app has that open for a moment, it is tried again.
///
/// # Errors
///
/// When Windows can't.
fn swap(path: &Path, copy: &Path) -> io::Result<()> {
    let held = [
        ERROR_SHARING_VIOLATION,
        ERROR_LOCK_VIOLATION,
        ERROR_ACCESS_DENIED,
        ERROR_UNABLE_TO_REMOVE_REPLACED,
        ERROR_USER_MAPPED_FILE,
    ];
    let mut tried = 1;
    loop {
        match replace(path, copy) {
            Err(error)
                if tried < TRIES
                    && held
                        .iter()
                        .any(|held| error.raw_os_error() == Some(held.0.cast_signed())) =>
            {
                thread::sleep(Duration::from_millis(20) * tried);
                tried += 1;
            }
            done => return done,
        }
    }
}

/// Whether `copy` is as long as the song at `path` and has `cover`, as another app would read it.
///
/// # Errors
///
/// When it isn't, or can't be read.
fn check(path: &Path, copy: &Path, cover: Option<&Cover>) -> io::Result<()> {
    let read = |path: &Path| probe(path)?.read().map_err(|error| told(&error));
    let (before, now) = (read(path)?, read(copy)?);
    let length = now.properties().duration();
    let mut pictures = now.tags().iter().flat_map(Tag::pictures);
    let as_wished = match cover {
        Some(cover) => pictures.any(|picture| picture.data() == cover.bytes),
        None => pictures.next().is_none(),
    };
    if as_wished && before.properties().duration().abs_diff(length) <= OFF {
        Ok(())
    } else {
        Err(damaged())
    }
}

/// The song at `path`, whose bytes say what kind it is, and not its name.
///
/// # Errors
///
/// When it can't be opened.
fn probe(path: &Path) -> io::Result<Probe<BufReader<File>>> {
    Probe::open(path).map_err(|error| told(&error))?.guess_file_type()
}

/// `error`, where it says that something was looked for before the file's start or after its end, as what it means: the
/// file isn't what it was taken for.
fn without_place(error: io::Error) -> io::Error {
    let before = error.raw_os_error() == Some(ERROR_NEGATIVE_SEEK.0.cast_signed());
    if before || matches!(error.kind(), io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidInput) {
        damaged()
    } else {
        error
    }
}

/// `error` as what Windows said, where it is that, or else that the tags can't be read and kept.
fn told(error: &(dyn Error + 'static)) -> io::Error {
    let mut cause = Some(error);
    while let Some(error) = cause {
        if let Some(code) = error.downcast_ref::<io::Error>().and_then(io::Error::raw_os_error) {
            return io::Error::from_raw_os_error(code);
        }
        cause = error.source();
    }
    damaged()
}

/// Writes the song at `path` with `cover` to `to`, which is empty.
///
/// # Errors
///
/// When one can't be read or the other not be written, or something would be lost.
fn write(path: &Path, to: &mut File, cover: Option<&Cover>) -> io::Result<()> {
    // As it is there, without the values of an older version turned into those of a newer one.
    let options = ParseOptions::new().read_properties(false).implicit_conversions(false);
    let kind = probe(path)?.file_type();
    let mut from = File::open(path)?;
    match kind {
        Some(FileType::Mpeg | FileType::Aac) => {
            let old = tag_at(&mut from, 0)?;
            let end = u64::try_from(old.len()).map_err(|_| damaged())?;
            let new = id3::with_cover(&old, cover)?;
            splice(&mut from, to, vec![(0..end, new)])?;
            if kind == Some(FileType::Mpeg) {
                to.rewind()?;
                let song = MpegFile::read_from(to, options).map_err(|error| told(&error))?;
                if let Some(tag) = song.ape()
                    && let Some(new) = without_cover(tag, cover.is_none())
                {
                    if tag.into_iter().count() != ape_items(to)? {
                        // It has some that can't be read, and would lose them.
                        return Err(damaged());
                    }
                    to.rewind()?;
                    new.save_to(to, WriteOptions::new()).map_err(|error| told(&error))?;
                }
            }
            Ok(())
        }
        Some(FileType::Wav) => chunks(&mut from, to, cover, false),
        Some(FileType::Aiff) => chunks(&mut from, to, cover, true),
        Some(FileType::Flac) => comments::flac(&mut from, to, cover),
        Some(FileType::Vorbis) => comments::ogg(&mut from, to, cover, (3, b"\x03vorbis")),
        Some(FileType::Opus) => comments::ogg(&mut from, to, cover, (2, b"OpusTags")),
        Some(FileType::Speex) => comments::ogg(&mut from, to, cover, (2, b"")),
        Some(FileType::Mp4) => {
            let before = Tags::read(&mut from)?;
            from.rewind()?;
            io::copy(&mut from, to)?;
            to.rewind()?;
            let mut film = Mp4File::read_from(to, options).map_err(|error| told(&error))?;
            let mut tag = film.remove_ilst().unwrap_or_default();
            tag.remove_pictures();
            if let Some(cover) = cover {
                tag.insert_picture(cover.to_picture());
                // They have no types: the first is the front cover.
                for other in before.pictures().into_iter().skip(1) {
                    tag.insert_picture(other);
                }
            }
            film.set_ilst(tag);
            to.rewind()?;
            film.save_to(to, WriteOptions::new().parse_options(options))
                .map_err(|error| told(&error))?;
            let now = Tags::read(to)?;
            let pictures = cover.map_or(0, |_| before.pictures().len().max(1));
            if before.all_are_in(&now) && now.pictures().len() == pictures {
                Ok(())
            } else {
                Err(damaged())
            }
        }
        _ => Err(damaged()),
    }
}

/// How many packets an Ogg file has at its start before the sound, and what the comments in the second begin with.
type Tagged = (isize, &'static [u8]);

/// `tag` without its front cover, or without any where `all` says so. None where it has none.
fn without_cover(tag: &ApeTag, all: bool) -> Option<ApeTag> {
    let is_cover = |key: &str| {
        let key = key.to_ascii_lowercase();
        key == "cover art (front)" || all && key.starts_with("cover art (")
    };
    let covers: Vec<String> = tag
        .into_iter()
        .map(|item| item.key().to_owned())
        .filter(|key| is_cover(key))
        .collect();
    if covers.is_empty() {
        return None;
    }
    let mut tag = tag.clone();
    for key in &covers {
        tag.remove(key);
    }
    Some(tag)
}

/// How many items the last APE tag in `file` says it has.
///
/// # Errors
///
/// When there is none, or the file can't be read.
fn ape_items(file: &mut File) -> io::Result<usize> {
    const MARK: &[u8] = b"APETAGEX";
    let mut bytes = Vec::new();
    file.rewind()?;
    file.read_to_end(&mut bytes)?;
    let at = bytes.windows(MARK.len()).rposition(|window| window == MARK);
    // After it are its version and its length, and then this.
    let count = at.and_then(|at| bytes.get(at + 16..at + 20)?.as_array().copied());
    let count = count.map(u32::from_le_bytes).ok_or_else(damaged)?;
    usize::try_from(count).map_err(|_| damaged())
}

/// The ID3 tag at `start` of `file`, empty where there is none.
///
/// # Errors
///
/// When the file can't be read, or ends within it.
fn tag_at(file: &mut File, start: u64) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(start))?;
    let mut head = Vec::with_capacity(id3::HEAD);
    file.take(id3::HEAD as u64).read_to_end(&mut head)?;
    let Some(length) = head.as_array().copied().and_then(id3::length) else {
        return Ok(Vec::new());
    };
    let mut tag = head;
    file.take((length - id3::HEAD) as u64).read_to_end(&mut tag)?;
    if tag.len() == length { Ok(tag) } else { Err(damaged()) }
}

/// Copies `from` to `to`, with other bytes in some places. These follow one another.
///
/// # Errors
///
/// When one can't be read or the other not be written.
fn splice(from: &mut File, to: &mut File, places: Vec<(Range<u64>, Vec<u8>)>) -> io::Result<()> {
    from.rewind()?;
    let mut at = 0;
    for (place, bytes) in places {
        let wanted = place.start - at;
        if io::copy(&mut from.take(wanted), to)? != wanted {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        to.write_all(&bytes)?;
        from.seek(SeekFrom::Start(place.end))?;
        at = place.end;
    }
    io::copy(from, to)?;
    Ok(())
}

/// Copies `from`, a file of chunks as WAV and AIFF are, with `cover` in the chunk of its ID3 tag. The sizes in it begin
/// with their largest byte where `big` says so.
///
/// # Errors
///
/// When its chunks don't follow one another, it would be too large, or it can't be copied.
fn chunks(from: &mut File, to: &mut File, cover: Option<&Cover>, big: bool) -> io::Result<()> {
    const HEAD: u64 = 8;
    let number = |bytes: [u8; 4]| {
        u64::from(if big {
            u32::from_be_bytes(bytes)
        } else {
            u32::from_le_bytes(bytes)
        })
    };
    let bytes_of = |size: u64| {
        let size = u32::try_from(size).map_err(|_| io::Error::from(io::ErrorKind::FileTooLarge))?;
        Ok::<_, io::Error>(if big { size.to_be_bytes() } else { size.to_le_bytes() })
    };
    let mut head = |at: u64| {
        let (mut name, mut size) = ([0; 4], [0; 4]);
        from.seek(SeekFrom::Start(at))?;
        from.read_exact(&mut name)?;
        from.read_exact(&mut size)?;
        Ok::<_, io::Error>((name, number(size)))
    };
    let (_, whole) = head(0)?;
    let end = HEAD + whole;
    let mut at = HEAD + 4;
    let mut found = None;
    while at + HEAD <= end {
        let (name, size) = head(at)?;
        let after = at + HEAD + size;
        if after > end {
            return Err(damaged());
        }
        if name.eq_ignore_ascii_case(b"id3 ") {
            // Some leave out the byte that makes its length even.
            found = Some((name, at..(after + size % 2).min(end)));
            break;
        }
        at = after + size % 2;
    }
    if from.metadata()?.len() < end {
        return Err(damaged());
    }
    let fallback = if big { *b"ID3 " } else { *b"id3 " };
    let (name, place, old) = match found {
        Some((name, place)) => {
            let old = tag_at(from, place.start + HEAD)?;
            if old.is_empty() {
                return Err(damaged());
            }
            (name, place, old)
        }
        None => (fallback, end..end, Vec::new()),
    };
    let tag = id3::with_cover(&old, cover)?;
    let mut chunk = Vec::new();
    if !tag.is_empty() {
        if place.start % 2 == 1 {
            chunk.push(0);
        }
        chunk.extend(name);
        chunk.extend(bytes_of(u64::try_from(tag.len()).map_err(|_| damaged())?)?);
        chunk.extend(&tag);
        if tag.len() % 2 == 1 {
            chunk.push(0);
        }
    }
    let grown = whole + u64::try_from(chunk.len()).map_err(|_| damaged())?;
    let whole = bytes_of(grown - (place.end - place.start))?;
    splice(from, to, vec![(4..8, whole.to_vec()), (place, chunk)])
}
