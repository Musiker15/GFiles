//! When, where and with what a photo was taken, as Exif data for the picture made of it. Windows' codecs hand out only
//! the pixels of a phone's or a camera's photo, so what it says of itself is read and written anew.

use nom_exif::{EntryValue, IfdIndex, IfdKind, MediaParser, MediaSource, Rational};
use std::path::Path;

/// What a photo says about its maker, its camera and its day, by the numbers of the Exif standard. What describes the
/// pixels (their size, how they lie in the file, a thumbnail) isn't true of another file, and which way up it is has
/// been seen to.
const MAIN: &[u16] = &[0x010e, 0x010f, 0x0110, 0x0131, 0x0132, 0x013b, 0x8298];
/// The same of the camera's part.
const CAMERA: &[u16] = &[
    0x829a, 0x829d, 0x8822, 0x8827, 0x8830, 0x8831, 0x8832, 0x9003, 0x9004, 0x9010, 0x9011, 0x9012, 0x9201, 0x9202,
    0x9203, 0x9204, 0x9205, 0x9206, 0x9207, 0x9208, 0x9209, 0x920a, 0x9290, 0x9291, 0x9292, 0xa402, 0xa403, 0xa404,
    0xa405, 0xa406, 0xa432, 0xa433, 0xa434,
];
/// The last number of the place's part.
const LAST_OF_PLACE: u16 = 0x1f;
/// Where the entries of the camera and of the place are.
const TO_CAMERA: u16 = 0x8769;
const TO_PLACE: u16 = 0x8825;

/// The kinds of values, by the numbers of the Exif standard.
const BYTE: u16 = 1;
const TEXT: u16 = 2;
const SHORT: u16 = 3;
const LONG: u16 = 4;
const RATIONAL: u16 = 5;
const UNDEFINED: u16 = 7;
const SIGNED_LONG: u16 = 9;
const SIGNED_RATIONAL: u16 = 10;

/// One entry: its number, its kind, how many values it has, and those.
struct Entry {
    tag: u16,
    kind: u16,
    count: usize,
    bytes: Vec<u8>,
}

/// What the photo at `path` says of itself. None when that is nothing, or can't be read.
pub(crate) fn of(path: &Path) -> Option<Vec<u8>> {
    let exif: nom_exif::Exif = MediaParser::new()
        .parse_exif(MediaSource::open(path).ok()?)
        .ok()?
        .into();
    let mut parts = [Vec::new(), Vec::new(), Vec::new()];
    for entry in exif.entries().filter(|entry| entry.ifd() == IfdIndex::MAIN) {
        let tag = entry.tag().code();
        let part = match entry.ifd_kind() {
            // A raw photo has the camera's entries among the main ones at times.
            IfdKind::Tiff if MAIN.contains(&tag) => 0,
            IfdKind::Tiff | IfdKind::Exif if CAMERA.contains(&tag) => 1,
            IfdKind::Gps if tag <= LAST_OF_PLACE => 2,
            _ => continue,
        };
        if let Some(entry) = Entry::of(tag, entry.value())
            && !parts[part].iter().any(|other: &Entry| other.tag == tag)
        {
            parts[part].push(entry);
        }
    }
    let [main, camera, place] = parts;
    (!main.is_empty() || !camera.is_empty() || !place.is_empty())
        .then(|| written(main, camera, place))
        .flatten()
}

impl Entry {
    /// None for a kind of value that none of those kept has.
    fn of(tag: u16, value: &EntryValue) -> Option<Self> {
        let signed = |all: &[Rational<i32>]| -> Vec<u8> {
            all.iter()
                .flat_map(|one| [one.numerator().to_le_bytes(), one.denominator().to_le_bytes()])
                .flatten()
                .collect()
        };
        let unsigned = |all: &[Rational<u32>]| -> Vec<u8> {
            all.iter()
                .flat_map(|one| [one.numerator().to_le_bytes(), one.denominator().to_le_bytes()])
                .flatten()
                .collect()
        };
        let (kind, count, bytes) = match value {
            EntryValue::Text(text) => return Some(Self::text(tag, text)),
            EntryValue::DateTime(when) => return Some(Self::text(tag, &when.format(DAY).to_string())),
            EntryValue::NaiveDateTime(when) => return Some(Self::text(tag, &when.format(DAY).to_string())),
            EntryValue::U8(one) => (BYTE, 1, vec![*one]),
            EntryValue::U8Array(all) => (BYTE, all.len(), all.clone()),
            EntryValue::U16(one) => (SHORT, 1, one.to_le_bytes().to_vec()),
            EntryValue::U16Array(all) => (SHORT, all.len(), all.iter().flat_map(|one| one.to_le_bytes()).collect()),
            EntryValue::U32(one) => (LONG, 1, one.to_le_bytes().to_vec()),
            EntryValue::U32Array(all) => (LONG, all.len(), all.iter().flat_map(|one| one.to_le_bytes()).collect()),
            EntryValue::I32(one) => (SIGNED_LONG, 1, one.to_le_bytes().to_vec()),
            EntryValue::URational(one) => (RATIONAL, 1, unsigned(std::slice::from_ref(one))),
            EntryValue::URationalArray(all) => (RATIONAL, all.len(), unsigned(all)),
            EntryValue::IRational(one) => (SIGNED_RATIONAL, 1, signed(std::slice::from_ref(one))),
            EntryValue::IRationalArray(all) => (SIGNED_RATIONAL, all.len(), signed(all)),
            EntryValue::Undefined(all) => (UNDEFINED, all.len(), all.clone()),
            _ => return None,
        };
        Some(Self {
            tag,
            kind,
            count,
            bytes,
        })
    }

    fn text(tag: u16, text: &str) -> Self {
        let mut bytes = text.as_bytes().to_vec();
        bytes.push(0);
        Self {
            tag,
            kind: TEXT,
            count: bytes.len(),
            bytes,
        }
    }

    /// One that says where another part begins.
    fn to(tag: u16, at: u32) -> Self {
        Self {
            tag,
            kind: LONG,
            count: 1,
            bytes: at.to_le_bytes().to_vec(),
        }
    }
}

/// How a day is written.
const DAY: &str = "%Y:%m:%d %H:%M:%S";

/// The three parts one after the other. None when they are larger than Exif data can be.
fn written(mut main: Vec<Entry>, mut camera: Vec<Entry>, mut place: Vec<Entry>) -> Option<Vec<u8>> {
    const HEAD: &[u8] = b"II\x2a\0\x08\0\0\0";
    // As long with the right places in them as with these.
    let links = [(TO_CAMERA, &camera), (TO_PLACE, &place)].map(|(tag, part)| (!part.is_empty()).then_some(tag));
    main.extend(links.into_iter().flatten().map(|tag| Entry::to(tag, 0)));
    let camera_at = HEAD.len() + part(&mut main, 0)?.len();
    let camera = if camera.is_empty() {
        Vec::new()
    } else {
        part(&mut camera, camera_at)?
    };
    let place_at = camera_at + camera.len();
    let place = if place.is_empty() {
        Vec::new()
    } else {
        part(&mut place, place_at)?
    };
    for entry in &mut main {
        let at = match entry.tag {
            TO_CAMERA => camera_at,
            TO_PLACE => place_at,
            _ => continue,
        };
        *entry = Entry::to(entry.tag, u32::try_from(at).ok()?);
    }
    let all = [HEAD, &part(&mut main, HEAD.len())?, &camera, &place].concat();
    // A JPEG has 64 KB for them, less its own words.
    (all.len() < 65_000).then_some(all)
}

/// `entries` as a part that begins at `at`: a table in the order of their numbers, then the values that don't fit in it.
fn part(entries: &mut [Entry], at: usize) -> Option<Vec<u8>> {
    entries.sort_by_key(|entry| entry.tag);
    let mut table = u16::try_from(entries.len()).ok()?.to_le_bytes().to_vec();
    let mut values: Vec<u8> = Vec::new();
    let values_at = at + 2 + entries.len() * 12 + 4;
    for entry in entries {
        table.extend(entry.tag.to_le_bytes());
        table.extend(entry.kind.to_le_bytes());
        table.extend(u32::try_from(entry.count).ok()?.to_le_bytes());
        if entry.bytes.len() <= 4 {
            let mut own = [0; 4];
            own[..entry.bytes.len()].copy_from_slice(&entry.bytes);
            table.extend(own);
        } else {
            table.extend(u32::try_from(values_at + values.len()).ok()?.to_le_bytes());
            values.extend(&entry.bytes);
            // Each begins at an even place.
            values.resize(values.len().next_multiple_of(2), 0);
        }
    }
    table.extend([0; 4]);
    table.extend(values);
    Some(table)
}

/// `webp` with `facts` in it. None when it isn't a WebP of the kind FFmpeg writes.
pub(crate) fn in_webp(webp: &[u8], facts: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    const HAS_FACTS: u8 = 0x08;
    const HAS_ALPHA: u8 = 0x10;
    let chunks = webp.strip_prefix(b"RIFF")?.get(4..)?.strip_prefix(b"WEBP")?;
    let mut body = b"WEBP".to_vec();
    if chunks.starts_with(b"VP8X") {
        body.extend(chunks);
        *body.get_mut(4 + 8)? |= HAS_FACTS;
    } else {
        // The plain form has no room for more, so it gets the head of the other one. In a VP8L the bit after both
        // sizes says whether something is see-through.
        let clear = chunks.starts_with(b"VP8L") && chunks.get(12)? & 0x10 != 0;
        body.extend(b"VP8X\x0a\0\0\0");
        body.extend([HAS_FACTS | if clear { HAS_ALPHA } else { 0 }, 0, 0, 0]);
        for side in [width, height] {
            body.extend(&side.checked_sub(1)?.to_le_bytes()[..3]);
        }
        body.extend(chunks);
    }
    body.resize(body.len().next_multiple_of(2), 0);
    body.extend(b"EXIF");
    body.extend(u32::try_from(facts.len()).ok()?.to_le_bytes());
    body.extend(facts);
    body.resize(body.len().next_multiple_of(2), 0);
    let mut whole = b"RIFF".to_vec();
    whole.extend(u32::try_from(body.len()).ok()?.to_le_bytes());
    whole.extend(body);
    Some(whole)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pictures::testing::{jpeg, two_colors};
    use nom_exif::ExifTag;

    /// A photo that says all three.
    fn photo() -> Vec<u8> {
        let text = Entry::text;
        let thirds = |tag, numbers: [u32; 3]| {
            let bytes = numbers
                .into_iter()
                .flat_map(|number| [number, 1])
                .flat_map(u32::to_le_bytes)
                .collect();
            Entry {
                tag,
                kind: RATIONAL,
                count: 3,
                bytes,
            }
        };
        let main = vec![text(0x0110, "Größe 5"), text(0x010f, "Maker")];
        let camera = vec![text(0x9003, "2025:07:04 12:30:05")];
        let place = vec![
            text(1, "N"),
            thirds(2, [49, 27, 0]),
            text(3, "E"),
            thirds(4, [8, 36, 0]),
        ];
        written(main, camera, place).expect("little")
    }

    fn read(path: &Path) -> nom_exif::Exif {
        let source = MediaSource::open(path).expect("a picture");
        MediaParser::new().parse_exif(source).expect("Exif data").into()
    }

    #[test]
    fn day_place_and_camera_are_the_same_once_they_are_written_anew() {
        let folder = std::env::temp_dir().join(format!("fg-convert facts {}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let path = folder.join("photo.jpg");
        std::fs::write(&path, jpeg(&two_colors(8, 8), Some(photo()))).expect("it is written");
        let exif = read(&path);
        let anew = of(&path);
        std::fs::remove_dir_all(&folder).expect("it goes");
        assert_eq!(exif.get(ExifTag::Model).and_then(EntryValue::as_str), Some("Größe 5"));
        assert_eq!(anew, Some(photo()));
        let place = exif.gps_info().expect("a place");
        assert!((place.latitude_decimal().expect("one") - 49.45).abs() < 0.0001);
        assert!((place.longitude_decimal().expect("one") - 8.6).abs() < 0.0001);
    }

    #[test]
    fn a_plain_webp_gets_room_for_them() {
        let chunk = |name: &[u8], body: &[u8]| {
            let size = u32::try_from(body.len()).expect("small").to_le_bytes();
            [name, &size, body].concat()
        };
        let webp = |chunks: &[u8]| [b"RIFF\0\0\0\0WEBP".as_slice(), chunks].concat();
        let made = in_webp(&webp(&chunk(b"VP8 ", b"1234")), b"odd", 300, 2).expect("a WebP");
        let wanted = [
            chunk(b"VP8X", &[8, 0, 0, 0, 43, 1, 0, 1, 0, 0]),
            chunk(b"VP8 ", b"1234"),
            chunk(b"EXIF", b"odd"),
            vec![0],
        ];
        assert_eq!(made[12..], wanted.concat());
        assert_eq!(made[4..8], u32::try_from(made.len() - 8).expect("small").to_le_bytes());
        let clear = in_webp(
            &webp(&chunk(b"VP8X", &[0x10, 0, 0, 0, 9, 0, 0, 9, 0, 0])),
            b"even",
            10,
            10,
        )
        .expect("a WebP");
        assert_eq!(clear[20], 0x18);
        assert_eq!(in_webp(b"RIFF1234JUNK", b"x", 1, 1), None);
    }
}
