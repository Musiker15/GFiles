use super::Dir;
use crate::{Cover, CoverKind, PictureError, picture, set_cover, takes_cover};
use image::{ImageFormat, RgbImage};
use lofty::file::TaggedFileExt as _;
use lofty::picture::PictureType;
use lofty::tag::Tag;
use std::fs::{self, OpenOptions};
use std::io::Cursor;
use std::os::windows::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_HIDDEN, FILE_SHARE_READ};

/// Half a second of silence as each kind of file, with the title "Silence".
pub(super) const SOUNDS: [(&str, &[u8]); 7] = [
    ("a.mp3", include_bytes!("files/silence.mp3")),
    ("a.flac", include_bytes!("files/silence.flac")),
    ("a.m4a", include_bytes!("files/silence.m4a")),
    ("a.ogg", include_bytes!("files/silence.ogg")),
    ("a.opus", include_bytes!("files/silence.opus")),
    ("a.aac", include_bytes!("files/silence.aac")),
    ("a.aiff", include_bytes!("files/silence.aiff")),
];

/// A second of silence, without tags. Its last chunk has an odd length.
fn wav() -> Vec<u8> {
    let mut wav = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x40\x1f\0\0\x01\0\x08\0data".to_vec();
    wav.extend(8001u32.to_le_bytes());
    wav.extend([0x80; 8001]);
    wav.push(0);
    let size = u32::try_from(wav.len() - 8).unwrap();
    wav[4..8].copy_from_slice(&size.to_le_bytes());
    wav
}

/// A song of each kind in `dir`.
fn songs(dir: &Dir) -> Vec<PathBuf> {
    let mut songs: Vec<_> = SOUNDS.iter().map(|(name, bytes)| dir.file(name, bytes)).collect();
    songs.push(dir.file("a.wav", wav()));
    songs
}

pub(super) fn cover(kind: CoverKind, side: u32) -> Cover {
    let format = match kind {
        CoverKind::Jpeg => ImageFormat::Jpeg,
        CoverKind::Png => ImageFormat::Png,
    };
    let mut bytes = Vec::new();
    let picture = RgbImage::from_fn(side, side, |x, y| {
        image::Rgb([x.to_le_bytes()[0], (y * 5).to_le_bytes()[0], 90])
    });
    picture.write_to(&mut Cursor::new(&mut bytes), format).unwrap();
    Cover { bytes, kind }
}

/// The pictures in the tags of the song at `path`.
pub(super) fn pictures(path: &Path) -> Vec<(PictureType, Vec<u8>)> {
    let song = lofty::read_from_path(path).unwrap();
    let pictures = song.tags().iter().flat_map(Tag::pictures);
    pictures.map(|one| (one.pic_type(), one.data().to_vec())).collect()
}

fn title(path: &Path) -> Option<String> {
    use lofty::tag::Accessor as _;
    let song = lofty::read_from_path(path).unwrap();
    song.tags().iter().find_map(|tag| tag.title().map(Into::into))
}

/// What is in `dir`, by name.
pub(super) fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|one| one.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn only_songs_take_a_cover() {
    for song in [
        "a.mp3", "b.M4A", "c.flac", "d.m4b", "e.mp4", "f.m4v", "g.3gp", "h.ogg", "i.opus", "j.wav", "k.aiff", "l.aac",
    ] {
        assert!(takes_cover(Path::new(song)), "{song}");
    }
    for other in ["a.wma", "b.mkv", "c.webm", "d.mov", "e.txt", "mp3", "f.mp3.txt"] {
        assert!(!takes_cover(Path::new(other)), "{other}");
    }
}

#[test]
fn a_cover_is_written_and_read_back() {
    let dir = Dir::new("cover-back");
    for song in songs(&dir) {
        let told = title(&song);
        // Large, so that what comes after it has to move.
        let covers = [cover(CoverKind::Jpeg, 300), cover(CoverKind::Png, 40)];
        for one in covers {
            set_cover(&song, Some(&one)).unwrap_or_else(|error| panic!("{}: {error}", song.display()));
            let found = pictures(&song);
            assert_eq!(found.len(), 1, "{}", song.display());
            assert_eq!(found[0].1, one.bytes, "{}", song.display());
        }
        assert_eq!(title(&song), told, "{}", song.display());
    }
    assert_eq!(names(&dir).len(), SOUNDS.len() + 1);
}

/// Seven bits in each byte.
fn synchsafe(size: usize) -> [u8; 4] {
    [21, 14, 7, 0].map(|shift| u8::try_from((size >> shift) & 0x7f).unwrap())
}

/// A frame of an ID3 tag of the version `major`.
pub(super) fn frame(major: u8, id: &str, body: &[u8]) -> Vec<u8> {
    let mut frame = id.as_bytes().to_vec();
    match major {
        2 => frame.extend(&u32::try_from(body.len()).unwrap().to_be_bytes()[1..]),
        3 => frame.extend(u32::try_from(body.len()).unwrap().to_be_bytes()),
        _ => frame.extend(synchsafe(body.len())),
    }
    if major > 2 {
        frame.extend([0, 0]);
    }
    frame.extend(body);
    frame
}

/// An ID3 tag with `frames` in it.
pub(super) fn tag(major: u8, flags: u8, frames: &[Vec<u8>]) -> Vec<u8> {
    let body = frames.concat();
    let mut tag = vec![b'I', b'D', b'3', major, 0, flags];
    tag.extend(synchsafe(body.len() + 20));
    tag.extend(body);
    tag.extend([0; 20]);
    tag
}

/// `bytes` without the ID3 tag they may begin with.
fn after_id3(bytes: &[u8]) -> &[u8] {
    if !bytes.starts_with(b"ID3") {
        return bytes;
    }
    let size = bytes[6..10]
        .iter()
        .fold(0, |size, byte| (size << 7) | usize::from(*byte));
    &bytes[10 + size..]
}

/// The sound of `silence.mp3`, without its tag.
pub(super) fn sound() -> &'static [u8] {
    after_id3(SOUNDS[0].1)
}

/// Whether `bytes` have `part` in them.
pub(super) fn has(bytes: &[u8], part: &[u8]) -> bool {
    bytes.windows(part.len()).any(|window| window == part)
}

#[test]
fn everything_else_in_the_tags_stays() {
    let dir = Dir::new("cover-tags");
    let long = [b'x'; 300];
    let back = [b"\0image/png\0\x04back\0".as_slice(), &long].concat();
    let old = [b"\0image/png\0\x03\0".as_slice(), &long].concat();
    // An own text, a program's own bytes, one that newer versions have, one nobody knows, and the back of the cover.
    let frames = |major| {
        vec![
            frame(major, "TXXX", b"\0MOOD\0calm"),
            frame(major, "PRIV", b"org.example\0\x01\xff\xe2\0\xff\0\x02"),
            frame(major, "TSOA", b"\0Album, The"),
            frame(major, "XQZ1", &long),
            frame(major, "APIC", &back),
        ]
    };
    for major in [3, 4] {
        let mut all = frames(major);
        all.insert(2, frame(major, "APIC", &old));
        let song = dir.file(&format!("{major}.mp3"), [&tag(major, 0, &all), sound()].concat());
        let one = cover(CoverKind::Png, 30);
        set_cover(&song, Some(&one)).unwrap();
        let bytes = fs::read(&song).unwrap();
        assert_eq!(bytes[3], major);
        for frame in frames(major) {
            assert!(has(&bytes, &frame), "{major}: {}", String::from_utf8_lossy(&frame[..4]));
        }
        assert!(!has(&bytes, &all[2]), "the old cover");
        assert_eq!(pictures(&song).first().map(|one| one.0), Some(PictureType::CoverFront));
        set_cover(&song, None).unwrap();
        let bytes = fs::read(&song).unwrap();
        let (kept, taken) = (&frames(major)[..4], &frames(major)[4]);
        assert!(kept.iter().all(|frame| has(&bytes, frame)) && !has(&bytes, taken));
    }
    // The oldest version has names of three letters, and pictures in a frame of another name.
    let old = [frame(2, "TT2", b"\0Old"), frame(2, "PIC", b"\0PNG\x03\0xyz")];
    let song = dir.file("2.mp3", [&tag(2, 0, &old), sound()].concat());
    let one = cover(CoverKind::Jpeg, 30);
    set_cover(&song, Some(&one)).unwrap();
    assert!(has(&fs::read(&song).unwrap(), &old[0]) && !has(&fs::read(&song).unwrap(), &old[1]));
    assert_eq!(pictures(&song)[0].1, one.bytes);
}

#[test]
fn tags_without_false_starts_are_read_and_written() {
    let dir = Dir::new("cover-unsync");
    // In these, a zero follows each byte of ones, so that no player takes them for sound.
    let whole = tag(3, 0x80, &[frame(3, "TXXX", b"\0A\0b")]);
    let mut whole = whole;
    let at = whole.len() - 20;
    // The frame says how long its body is without that zero.
    let private = [b"PRIV\0\0\0\x05\0\0o\0".as_slice(), &[0xff, 0, 0xe0, 7]].concat();
    whole.splice(at..at, private.iter().copied());
    let size = synchsafe(whole.len() - 10);
    whole[6..10].copy_from_slice(&size);
    let one = cover(CoverKind::Jpeg, 200);
    let song = dir.file("3.mp3", [&whole, sound()].concat());
    set_cover(&song, Some(&one)).unwrap();
    assert_eq!(pictures(&song)[0].1, one.bytes);
    assert!(has(&fs::read(&song).unwrap(), b"o\0\xff\xe0\x07") || has(&fs::read(&song).unwrap(), b"o\0\xff\0\xe0\x07"));

    let mut private = frame(4, "PRIV", &[b'o', 0, 0xff, 0, 0xe0, 7]);
    private[9] = 2;
    let song = dir.file(
        "4.mp3",
        [&tag(4, 0x80, std::slice::from_ref(&private)), sound()].concat(),
    );
    set_cover(&song, Some(&one)).unwrap();
    assert_eq!(pictures(&song)[0].1, one.bytes);
    assert!(has(&fs::read(&song).unwrap(), &private));
}

#[test]
fn a_tag_that_would_lose_something_is_left_alone() {
    let dir = Dir::new("cover-damaged");
    // Its second frame says it is longer than the tag.
    let damaged = [frame(3, "TIT2", b"\0A"), b"TPE1\0\0\x7f\0\0\0\0B".to_vec()];
    let bytes = [&tag(3, 0, &damaged), sound()].concat();
    let song = dir.file("a.mp3", &bytes);
    assert!(set_cover(&song, Some(&cover(CoverKind::Png, 9))).is_err());
    assert_eq!(fs::read(&song).unwrap(), bytes);
    assert_eq!(names(&dir), ["a.mp3"]);
}

/// The bytes of the chunk `id` in a file of chunks.
fn chunk(bytes: &[u8], id: &[u8], size: fn([u8; 4]) -> u32) -> Vec<u8> {
    let mut at = 12;
    loop {
        let long = size(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
        if &bytes[at..at + 4] == id {
            return bytes[at + 8..at + 8 + long].to_vec();
        }
        at += 8 + long + long % 2;
    }
}

/// What is in the pages of an Ogg file that have sound.
fn ogg_sound(bytes: &[u8]) -> Vec<u8> {
    let (mut sound, mut at) = (Vec::new(), 0);
    while at < bytes.len() {
        assert_eq!(&bytes[at..at + 4], b"OggS");
        let segments = usize::from(bytes[at + 26]);
        let body = at + 27 + segments;
        let long: usize = bytes[at + 27..body].iter().map(|one| usize::from(*one)).sum();
        // Where it is in the sound: nowhere yet, or in the middle of a long tag.
        if ![[0; 8], [0xff; 8]].contains(bytes[at + 6..at + 14].as_array().unwrap()) {
            sound.extend(&bytes[body..body + long]);
        }
        at = body + long;
    }
    sound
}

/// The sound in a song's bytes.
pub(super) fn sound_of(name: &str, bytes: &[u8]) -> Vec<u8> {
    let find = |id: &[u8]| bytes.windows(4).position(|window| window == id).unwrap();
    match name.rsplit('.').next().unwrap() {
        "mp3" | "aac" => after_id3(bytes).to_vec(),
        "wav" => chunk(bytes, b"data", u32::from_le_bytes),
        "aiff" => chunk(bytes, b"SSND", u32::from_be_bytes),
        "flac" => {
            let mut at = 4;
            loop {
                let long = bytes[at + 1..at + 4]
                    .iter()
                    .fold(0, |long, byte| (long << 8) | usize::from(*byte));
                let last = bytes[at] & 0x80 != 0;
                at += 4 + long;
                if last {
                    return bytes[at..].to_vec();
                }
            }
        }
        "m4a" => {
            // From where the file says that its first piece of sound is.
            let table = find(b"stco");
            let first = u32::from_be_bytes(bytes[table + 12..table + 16].try_into().unwrap()) as usize;
            let data = find(b"mdat");
            assert_eq!(first, data + 4, "it points at the sound");
            let long = u32::from_be_bytes(bytes[data - 4..data].try_into().unwrap()) as usize;
            bytes[first..data - 4 + long].to_vec()
        }
        _ => ogg_sound(bytes),
    }
}

#[test]
fn the_sound_stays_the_same() {
    let dir = Dir::new("cover-sound");
    for song in songs(&dir) {
        let name = song.file_name().unwrap().to_str().unwrap();
        let before = sound_of(name, &fs::read(&song).unwrap());
        assert_ne!(before.len(), 0);
        set_cover(&song, Some(&cover(CoverKind::Jpeg, 400))).unwrap();
        assert!(sound_of(name, &fs::read(&song).unwrap()) == before, "{name}");
        set_cover(&song, None).unwrap();
        if name == "a.wav" {
            // Nothing is left of the tag.
            assert!(fs::read(&song).unwrap() == wav());
        } else {
            assert!(sound_of(name, &fs::read(&song).unwrap()) == before, "{name}");
        }
    }
}

#[test]
fn removing_takes_every_picture() {
    let dir = Dir::new("cover-none");
    for song in songs(&dir) {
        set_cover(&song, Some(&cover(CoverKind::Jpeg, 20))).unwrap();
        set_cover(&song, None).unwrap();
        assert_eq!(pictures(&song), [], "{}", song.display());
    }
    // A FLAC file without any comments, whose only tag is the picture.
    let bytes = SOUNDS[1].1;
    let mut bare = b"fLaC\x80".to_vec();
    bare.extend(&bytes[5..8 + 34]);
    bare.extend(sound_of("a.flac", bytes));
    let song = dir.file("bare.flac", bare);
    set_cover(&song, Some(&cover(CoverKind::Png, 20))).unwrap();
    assert_eq!(pictures(&song).len(), 1);
    set_cover(&song, None).unwrap();
    assert_eq!(pictures(&song), []);
}

#[test]
fn a_failed_write_leaves_the_file_and_no_copy() {
    let dir = Dir::new("cover-failed");
    let one = cover(CoverKind::Jpeg, 50);
    // Another program has it open, and lets nobody replace it.
    let song = dir.file("held/a.mp3", SOUNDS[0].1);
    let held = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .open(&song)
        .unwrap();
    assert!(set_cover(&song, Some(&one)).is_err());
    drop(held);
    assert_eq!(fs::read(&song).unwrap(), SOUNDS[0].1);
    assert_eq!(names(&dir.join("held")), ["a.mp3"]);

    let song = dir.file("closed/a.mp3", SOUNDS[0].1);
    let folder = dir.join("closed");
    let icacls = |args: &[&str]| {
        Command::new("icacls")
            .arg(&folder)
            .args(args)
            .output()
            .unwrap()
            .status
            .success()
    };
    assert!(icacls(&["/deny", "*S-1-1-0:(WD)"]));
    let failed = set_cover(&song, Some(&one));
    assert!(icacls(&["/remove:d", "*S-1-1-0"]));
    assert!(failed.is_err());
    assert_eq!(fs::read(&song).unwrap(), SOUNDS[0].1);
    assert_eq!(names(&folder), ["a.mp3"]);

    // One that can't be written to is refused too.
    let song = dir.file("protected/a.mp3", SOUNDS[0].1);
    let protect = |on| {
        let mut rights = fs::metadata(&song).unwrap().permissions();
        rights.set_readonly(on);
        fs::set_permissions(&song, rights).unwrap();
    };
    protect(true);
    assert!(set_cover(&song, Some(&one)).is_err());
    assert_eq!(fs::read(&song).unwrap(), SOUNDS[0].1);
    assert_eq!(names(&dir.join("protected")), ["a.mp3"]);
    protect(false);
}

#[test]
fn the_date_it_was_made_and_its_streams_stay() {
    let dir = Dir::new("cover-streams");
    let song = dir.file("a.mp3", SOUNDS[0].1);
    let stream = dir.join("a.mp3:Zone.Identifier");
    fs::write(&stream, "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
    assert!(Command::new("attrib").arg("+h").arg(&song).status().unwrap().success());
    let made = fs::metadata(&song).unwrap().creation_time();
    std::thread::sleep(std::time::Duration::from_millis(30));
    set_cover(&song, Some(&cover(CoverKind::Jpeg, 50))).unwrap();
    let now = fs::metadata(&song).unwrap();
    assert_eq!(now.creation_time(), made);
    assert_ne!(now.file_attributes() & FILE_ATTRIBUTE_HIDDEN.0, 0);
    assert_eq!(fs::read_to_string(&stream).unwrap(), "[ZoneTransfer]\r\nZoneId=3\r\n");
}

#[test]
fn a_picture_that_is_none_is_refused() {
    let dir = Dir::new("cover-picture");
    let none = dir.file("a.png", "no picture");
    assert!(matches!(picture(&none), Err(PictureError::Unreadable)));
    let large = dir.file("b.png", vec![0; 10 * 1024 * 1024 + 1]);
    assert!(matches!(picture(&large), Err(PictureError::OverLimit(10_485_760))));
    assert!(matches!(picture(&dir.join("gone.png")), Err(PictureError::Io(_))));
    // What is in it counts, and not its name.
    let jpeg = cover(CoverKind::Jpeg, 20);
    let named = dir.file("c.png", &jpeg.bytes);
    assert_eq!(picture(&named).unwrap(), jpeg);
    let small = jpeg.preview(10).unwrap();
    assert_eq!((small.width, small.height, small.rgba.len()), (10, 10, 400));
    let mut bmp = Vec::new();
    RgbImage::new(5, 5)
        .write_to(&mut Cursor::new(&mut bmp), ImageFormat::Bmp)
        .unwrap();
    let made = picture(&dir.file("d.bmp", bmp)).unwrap();
    assert_eq!(made.kind, CoverKind::Png);
    assert_eq!(image::guess_format(&made.bytes).unwrap(), ImageFormat::Png);
}

#[test]
fn a_file_that_is_no_song_is_told_as_one() {
    let dir = Dir::new("cover-no-song");
    let wav = wav();
    let cut = SOUNDS.iter().map(|(name, bytes)| (*name, &bytes[..30]));
    let others = [("a.mp3", b"no song".as_slice()), ("a.m4a", b""), ("a.wav", &wav[..30])];
    for (name, bytes) in cut.chain(others) {
        let path = dir.file(name, bytes);
        let error = set_cover(&path, Some(&cover(CoverKind::Png, 9))).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData, "{name}: {error}");
        assert_eq!(fs::read(&path).unwrap(), bytes);
        fs::remove_file(&path).unwrap();
        assert_eq!(names(&dir), [""; 0]);
    }
}

#[test]
fn a_song_without_a_cover_isnt_written_when_covers_go() {
    let dir = Dir::new("cover-stays");
    for song in songs(&dir) {
        set_cover(&song, None).unwrap();
        let long_ago = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
        let file = fs::File::options().write(true).open(&song).unwrap();
        file.set_modified(long_ago).unwrap();
        drop(file);
        set_cover(&song, None).unwrap();
        let when = fs::metadata(&song).unwrap().modified().unwrap();
        assert_eq!(when, long_ago, "{}", song.display());
    }
}
