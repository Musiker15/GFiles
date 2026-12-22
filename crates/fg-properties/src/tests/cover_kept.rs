//! That a new cover takes nothing else out of a song's tags, however they were written, and that a song is never taken
//! for lost when it isn't.

use super::Dir;
use super::cover::{SOUNDS, cover, frame, has, names, pictures, sound, sound_of, tag};
use crate::cover::{Copied, rewrite, settle};
use crate::{CoverKind, set_cover};
use ogg_pager::{Packets, Page};
use std::fs;
use std::io::{self, Cursor, Write as _};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_UNABLE_TO_MOVE_REPLACEMENT};

/// A frame of version 4 with a size of eight bits in each byte, as iTunes wrote it.
fn itunes(id: &str, body: &[u8]) -> Vec<u8> {
    let size = u32::try_from(body.len()).unwrap().to_be_bytes();
    [id.as_bytes(), &size, &[0, 0], body].concat()
}

#[test]
fn sizes_that_can_be_read_in_two_ways_lose_no_frame() {
    let dir = Dir::new("cover-itunes");
    // Read as seven bits in each byte, its size ends at a zero within it.
    let mut program = b"\0application/x\0a\0b\0".to_vec();
    program.resize(0x0122, 0);
    program.extend([7; 0x20]);
    let program = &program[..0x0132];
    let bodies: [(&str, &[u8]); 4] = [
        ("TIT2", b"\0Title"),
        ("GEOB", program),
        ("TALB", b"\0Album"),
        ("TPE1", b"\0Artist"),
    ];
    let frames: Vec<Vec<u8>> = bodies.iter().map(|(id, body)| itunes(id, body)).collect();
    let song = dir.file("a.mp3", [&tag(4, 0, &frames), sound()].concat());
    let one = cover(CoverKind::Jpeg, 30);
    set_cover(&song, Some(&one)).unwrap();
    let bytes = fs::read(&song).unwrap();
    for (id, body) in bodies {
        assert!(has(&bytes, &frame(4, id, body)), "{id}");
    }
    assert_eq!(pictures(&song)[0].1, one.bytes);
}

#[test]
fn something_after_the_padding_is_not_dropped() {
    let dir = Dir::new("cover-padding");
    for major in [2, 3, 4] {
        let title = if major == 2 { "TT2" } else { "TIT2" };
        let mut whole = tag(major, 0, &[frame(major, title, b"\0Title")]);
        // The padding is not all zero.
        let last = whole.len() - 3;
        whole[last] = b'x';
        let bytes = [&whole, sound()].concat();
        let song = dir.file("a.mp3", &bytes);
        let error = set_cover(&song, Some(&cover(CoverKind::Png, 9))).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{major}");
        assert!(fs::read(&song).unwrap() == bytes, "{major}");
    }
}

/// Comments as FLAC and Ogg files have them.
fn comments(all: &[&[u8]]) -> Vec<u8> {
    let long = |bytes: &[u8]| u32::try_from(bytes.len()).unwrap().to_le_bytes();
    let vendor = b"r\xe9f";
    let mut whole = [&long(vendor), vendor.as_slice()].concat();
    whole.extend(u32::try_from(all.len()).unwrap().to_le_bytes());
    for one in all {
        whole.extend(long(one));
        whole.extend(*one);
    }
    whole
}

/// Ones that aren't as they should be: in an old code page, without a value, without a name, with a strange name.
const ODD: [&[u8]; 6] = [
    b"TITLE=Silence",
    b"ARTIST=M\xf6tley",
    b"COMMENT=",
    b"nothing",
    "GR\u{d6}SSE=1".as_bytes(),
    b"title=Again",
];

/// `silence.flac` with these comments, and what is in `more` as blocks before its sound.
fn flac(all: &[&[u8]], more: &[(u8, &[u8])]) -> Vec<u8> {
    let bytes = SOUNDS[1].1;
    let mut whole = bytes[..8 + 34].to_vec();
    let comments = comments(all);
    let blocks = std::iter::once((4, comments.as_slice())).chain(more.iter().copied());
    for (kind, block) in blocks {
        whole.push(kind);
        whole.extend(&u32::try_from(block.len()).unwrap().to_be_bytes()[1..]);
        whole.extend(block);
    }
    whole.extend(b"\x81\0\0\0");
    whole.extend(sound_of("a.flac", bytes));
    whole
}

#[test]
fn odd_comments_stay_in_flac() {
    let dir = Dir::new("cover-odd-flac");
    let program: (u8, &[u8]) = (2, b"abcdwhat a program keeps");
    let song = dir.file("a.flac", flac(&ODD, &[program]));
    let before = fs::read(&song).unwrap();
    for wanted in [Some(cover(CoverKind::Jpeg, 60)), Some(cover(CoverKind::Png, 20)), None] {
        set_cover(&song, wanted.as_ref()).unwrap();
        let bytes = fs::read(&song).unwrap();
        assert!(has(&bytes, &comments(&ODD)) && has(&bytes, program.1));
        assert_eq!(pictures(&song).len(), usize::from(wanted.is_some()));
        assert!(sound_of("a.flac", &bytes) == sound_of("a.flac", &before));
    }
    assert!(fs::read(&song).unwrap() == before, "it is what it was without a cover");
}

/// A picture as a comment has it, which is its back (4).
const BACK: &[u8] = b"METADATA_BLOCK_PICTURE=AAAABAAAAAlpbWFnZS9wbmcAAAAAAAAAAQAAAAEAAAAYAAAAAAAAAAN4eXo=";
/// And as one from before there were blocks has it, which says nothing of what it shows.
const OLD: [&[u8]; 2] = [
    b"COVERARTMIME=image/png",
    b"COVERART=iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJ",
];

#[test]
fn pictures_among_the_comments_are_taken_or_kept() {
    let dir = Dir::new("cover-comments");
    let all = [ODD[0], OLD[0], BACK, OLD[1], ODD[1]];
    let song = dir.file("a.flac", flac(&all, &[]));
    set_cover(&song, Some(&cover(CoverKind::Jpeg, 20))).unwrap();
    let bytes = fs::read(&song).unwrap();
    assert!(has(&bytes, &comments(&[ODD[0], BACK, ODD[1]])));
    set_cover(&song, None).unwrap();
    assert!(has(&fs::read(&song).unwrap(), &comments(&[ODD[0], ODD[1]])));
    assert_eq!(pictures(&song), []);
}

#[test]
fn a_flac_with_an_id3_tag_before_it_keeps_that() {
    let dir = Dir::new("cover-id3-flac");
    let before = tag(3, 0, &[frame(3, "TXXX", b"\0A\0b")]);
    let song = dir.file("a.flac", [&before, SOUNDS[1].1].concat());
    set_cover(&song, Some(&cover(CoverKind::Jpeg, 20))).unwrap();
    let bytes = fs::read(&song).unwrap();
    assert!(bytes.starts_with(&before) && has(&bytes, &comments_of_silence()));
}

fn comments_of_silence() -> Vec<u8> {
    let bytes = SOUNDS[1].1;
    bytes[8 + 34 + 4..8 + 34 + 4 + 31].to_vec()
}

/// The pages of an Ogg file, each with a sum that is right.
fn pages(bytes: &[u8]) -> Vec<Page> {
    let mut bytes = Cursor::new(bytes);
    let mut pages = Vec::new();
    while let Ok(mut page) = Page::read(&mut bytes) {
        let sum = page.header().checksum();
        page.gen_crc();
        assert_eq!(page.header().checksum(), sum);
        pages.push(page);
    }
    assert_eq!(bytes.position(), bytes.get_ref().len() as u64);
    pages
}

/// The Ogg file `bytes` with `packet` as the one with its comments.
fn ogg(bytes: &[u8], count: isize, packet: Vec<u8>) -> Vec<u8> {
    let serial = pages(bytes)[0].header().stream_serial;
    let mut from = Cursor::new(bytes);
    let (mut packets, rest) = Packets::read_count(&mut from, count).unwrap();
    assert!(rest.is_none());
    packets.set(1, packet);
    let mut whole = Vec::new();
    let mut next = packets.write_to(&mut whole, serial, 0, 2).unwrap();
    while let Ok(mut page) = Page::read(&mut from) {
        page.header_mut().sequence_number = u32::try_from(next).unwrap();
        page.gen_crc();
        whole.extend(page.as_bytes());
        next += 1;
    }
    whole
}

#[test]
fn odd_comments_stay_in_ogg() {
    let dir = Dir::new("cover-odd-ogg");
    let vorbis = [b"\x03vorbis".as_slice(), &comments(&ODD), &[1]].concat();
    // What comes after the comments of Opus is another program's.
    let opus = [b"OpusTags".as_slice(), &comments(&ODD), b"\x01kept"].concat();
    for (name, bytes, count, packet) in [("a.ogg", SOUNDS[3].1, 3, vorbis), ("a.opus", SOUNDS[4].1, 2, opus)] {
        let before = ogg(bytes, count, packet.clone());
        let song = dir.file(name, &before);
        for wanted in [Some(cover(CoverKind::Jpeg, 300)), Some(cover(CoverKind::Png, 20)), None] {
            set_cover(&song, wanted.as_ref()).unwrap();
            let bytes = fs::read(&song).unwrap();
            let (packets, _) = Packets::read_count(&mut Cursor::new(&bytes), count).unwrap();
            let now = packets.get(1).unwrap();
            let end = if name == "a.ogg" { 1 } else { 5 };
            for one in ODD {
                assert!(has(now, one), "{name}: {}", String::from_utf8_lossy(one));
            }
            assert!(now.ends_with(&packet[packet.len() - end..]), "{name}");
            assert_eq!(now == packet, wanted.is_none(), "{name}");
            assert_eq!(pictures(&song).len(), usize::from(wanted.is_some()), "{name}");
            for (at, page) in pages(&bytes).iter().enumerate() {
                assert_eq!(page.header().sequence_number as usize, at, "{name}");
            }
            assert!(sound_of(name, &bytes) == sound_of(name, &before), "{name}");
        }
        assert!(
            fs::read(&song).unwrap() == before,
            "{name}: it is what it was without a cover"
        );
    }
}

#[test]
fn two_songs_at_once_in_one_ogg_are_left_alone() {
    let dir = Dir::new("cover-two-oggs");
    let long = [b"LYRICS=".as_slice(), &vec![b'a'; 200_000]].concat();
    let packet = [b"\x03vorbis".as_slice(), &comments(&[&long]), &[1]].concat();
    let whole = ogg(SOUNDS[3].1, 3, packet);
    // Before the comments, and in the middle of them.
    for at in [1, 3] {
        let mut all = pages(&whole);
        let mut other = pages(SOUNDS[4].1).swap_remove(0);
        other.gen_crc();
        all.insert(at, other);
        let bytes: Vec<u8> = all.iter().flat_map(Page::as_bytes).collect();
        let song = dir.file("a.ogg", &bytes);
        assert!(set_cover(&song, Some(&cover(CoverKind::Png, 9))).is_err(), "{at}");
        assert!(fs::read(&song).unwrap() == bytes, "{at}");
    }
}

/// `silence.m4a` with `more` at the end of its tags.
fn m4a(more: &[u8]) -> Vec<u8> {
    const END: usize = 805;
    let mut bytes = SOUNDS[2].1.to_vec();
    let grown = u32::try_from(more.len()).unwrap();
    let table = bytes.windows(4).position(|window| window == b"stco").unwrap() + 12;
    // The atoms that it is in, and where the sound is.
    for at in [28, 713, 721, 766, table] {
        let number = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) + grown;
        bytes[at..at + 4].copy_from_slice(&number.to_be_bytes());
    }
    bytes.splice(END..END, more.iter().copied());
    bytes
}

fn atom(name: [u8; 4], body: &[u8]) -> Vec<u8> {
    let size = u32::try_from(body.len() + 8).unwrap().to_be_bytes();
    [&size, name.as_slice(), body].concat()
}

/// The value of an atom, of the type `kind`.
fn data(kind: u8, value: &[u8]) -> Vec<u8> {
    atom(*b"data", &[&[0, 0, 0, kind, 0, 0, 0, 0], value].concat())
}

#[test]
fn each_picture_of_an_m4a_but_the_first_stays() {
    let dir = Dir::new("cover-m4a");
    let more = [
        atom(
            *b"covr",
            &[data(14, b"\x89PNG first"), data(14, b"\x89PNG second")].concat(),
        ),
        atom(*b"tmpo", &data(21, &[0, 120])),
        atom(*b"covr", &data(13, b"\xff\xd8\xff third")),
        atom(*b"XYZ1", &data(0, b"nobody knows it")),
    ];
    let song = dir.file("a.m4a", m4a(&more.concat()));
    let one = cover(CoverKind::Jpeg, 30);
    set_cover(&song, Some(&one)).unwrap();
    let found: Vec<Vec<u8>> = pictures(&song).into_iter().map(|(_, bytes)| bytes).collect();
    let wanted = [one.bytes.as_slice(), b"\x89PNG second", b"\xff\xd8\xff third"];
    assert_eq!(found, wanted);
    assert!(has(&fs::read(&song).unwrap(), &more[3]));
}

#[test]
fn an_m4a_that_would_lose_something_is_left_alone() {
    let dir = Dir::new("cover-m4a-odd");
    // A free one without a name, which can't be read.
    let bytes = m4a(&atom(*b"----", &data(1, b"no name")));
    let song = dir.file("a.m4a", &bytes);
    let done = set_cover(&song, Some(&cover(CoverKind::Jpeg, 30)));
    let now = fs::read(&song).unwrap();
    assert!(if done.is_ok() {
        has(&now, b"no name")
    } else {
        now == bytes
    });
}

/// lofty 0.26 panics on a picture among the comments that is shorter than the start of any.
#[test]
fn a_song_that_the_reader_fails_on_is_told_as_damaged() {
    let dir = Dir::new("cover-panic");
    let bytes = flac(&[ODD[0], b"COVERART=AAAA"], &[]);
    let song = dir.file("a.flac", &bytes);
    let error = set_cover(&song, Some(&cover(CoverKind::Jpeg, 30))).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert!(fs::read(&song).unwrap() == bytes);
    assert_eq!(names(&dir), ["a.flac"]);
}

#[test]
fn a_song_that_is_gone_meanwhile_does_not_come_back() {
    let dir = Dir::new("cover-gone");
    let song = dir.file("a.mp3", "old");
    let to = dir.join("b.mp3");
    let done = rewrite(&song, |mut copy, _| {
        copy.write_all(b"new")?;
        fs::rename(&song, &to)
    });
    assert_eq!(done.unwrap_err().kind(), io::ErrorKind::NotFound);
    assert_eq!(names(&dir), ["b.mp3"]);
    // Nor when it couldn't even be written.
    let done = rewrite(&to, |_, _| {
        fs::remove_file(&to)?;
        Err(io::ErrorKind::StorageFull.into())
    });
    assert_eq!(done.unwrap_err().kind(), io::ErrorKind::StorageFull);
    assert_eq!(names(&dir), [""; 0]);
}

#[test]
fn only_a_song_that_windows_lost_is_put_back() {
    let dir = Dir::new("cover-lost");
    let failed = |code: u32| Err(io::Error::from_raw_os_error(code.cast_signed()));
    let song = dir.join("a.mp3");
    let made = |bytes: &str| Copied::at(dir.file("copy.tmp", bytes));
    // Windows took the song away, and couldn't give the copy its name.
    settle(failed(ERROR_UNABLE_TO_MOVE_REPLACEMENT.0), made("new"), &song).unwrap();
    assert_eq!(
        (names(&dir), fs::read(&song).unwrap()),
        (vec!["a.mp3".into()], b"new".to_vec())
    );
    // Another one has the name by now. Both stay.
    settle(failed(ERROR_UNABLE_TO_MOVE_REPLACEMENT.0), made("newer"), &song).unwrap_err();
    assert_eq!(names(&dir), ["a.mp3", "copy.tmp"]);
    assert_eq!(fs::read(&song).unwrap(), b"new");
    // Any other failure leaves no copy, and no song where there was none.
    fs::remove_file(&song).unwrap();
    settle(failed(ERROR_ACCESS_DENIED.0), made("new"), &song).unwrap_err();
    assert_eq!(names(&dir), [""; 0]);
}

/// An APE tag with these items: the name of each, whether it is text, and its value.
fn ape(items: &[(&str, bool, &[u8])]) -> Vec<u8> {
    let mut all = Vec::new();
    for (name, is_text, value) in items {
        all.extend(u32::try_from(value.len()).unwrap().to_le_bytes());
        all.extend(if *is_text { [0; 4] } else { [2, 0, 0, 0] });
        all.extend(name.as_bytes());
        all.push(0);
        all.extend(*value);
    }
    let numbers = [2000, all.len() + 32, items.len(), 0].map(|number| u32::try_from(number).unwrap().to_le_bytes());
    [&all, b"APETAGEX".as_slice(), numbers.as_flattened(), &[0; 8]].concat()
}

#[test]
fn an_ape_tag_loses_its_cover_and_nothing_else() {
    let dir = Dir::new("cover-ape");
    let artist: (&str, bool, &[u8]) = ("Artist", true, b"One");
    let front: (&str, bool, &[u8]) = ("Cover Art (Front)", false, b"a.png\0\x89PNG old");
    let song = dir.file("a.mp3", [sound(), &ape(&[artist, front])].concat());
    set_cover(&song, None).unwrap();
    let bytes = fs::read(&song).unwrap();
    assert!(has(&bytes, b"Artist\0One") && !has(&bytes, b"PNG old"));
    // Of two with one name the library keeps the last.
    let bytes = [sound(), &ape(&[artist, front, ("Artist", true, b"Two")])].concat();
    let song = dir.file("b.mp3", &bytes);
    assert!(set_cover(&song, None).is_err());
    assert!(fs::read(&song).unwrap() == bytes);
}
