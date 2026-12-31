//! Books for Amazon's readers: MOBI, AZW, AZW3 and PRC. Each is a file of records, the first of which says what the others
//! are. The text is one long web page, cut into records and packed; the pictures have a record each.
//!
//! A file can have the same book in it twice, for the old readers and for the new ones (KF8), which is the one that is
//! read. The newest format, KFX, is another one altogether and isn't read.

use super::super::Error;
use super::super::markdown::Markdown;
use super::huffman::Huffman;
use super::{About, INSIDE, chapter, index, is_only, page};
use glint_model::num::usize_from_u64;
use std::borrow::Cow;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

/// More of a book's text isn't read: that is as much as thirty novels have.
const MOST_TEXT: usize = 32 << 20;
/// A record isn't larger than this. A picture can be.
const MOST_RECORD: u64 = 64 << 20;
/// What stands for a record there is none of.
const NONE: usize = 0xFFFF_FFFF;
/// What the address of a picture begins with, before the number of its record.
const PICTURE: &str = "picture/";
/// The kinds of things that are said of a book.
const AUTHOR: usize = 100;
const NEW_BEGINS: usize = 121;
const COVER: usize = 201;
const TITLE: usize = 503;

/// The two bytes of `bytes` at `at` as a number.
pub(super) fn short(bytes: &[u8], at: usize) -> Option<usize> {
    let two = bytes.get(at..)?.first_chunk()?;
    Some(u16::from_be_bytes(*two).into())
}

/// The four bytes of `bytes` at `at` as a number.
pub(super) fn long(bytes: &[u8], at: usize) -> Option<usize> {
    let four = bytes.get(at..)?.first_chunk()?;
    usize::try_from(u32::from_be_bytes(*four)).ok()
}

/// A file of records.
struct Records {
    file: File,
    /// Where each begins, and where the last one ends.
    places: Vec<u64>,
    /// What the file says it is.
    kind: [u8; 8],
    name: Vec<u8>,
}

impl Records {
    /// # Errors
    ///
    /// When the file at `path` can't be read, or isn't one of records.
    fn open(path: &Path) -> Result<Self, Error> {
        /// What is before the list of the records.
        const START: usize = 78;
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        let mut start = Vec::new();
        (&mut file).take(START as u64).read_to_end(&mut start)?;
        let kind = start.get(60..).and_then(<[u8]>::first_chunk).ok_or(Error::NoBook)?;
        if ![b"BOOKMOBI", b"TEXtREAd"].contains(&kind) {
            return Err(Error::NoBook);
        }
        let count = short(&start, 76).ok_or(Error::NoBook)?;
        let mut list = Vec::new();
        (&mut file).take(count as u64 * 8).read_to_end(&mut list)?;
        let (list, _) = list.as_chunks::<8>();
        let mut places: Vec<_> = list
            .iter()
            .map(|[a, b, c, d, ..]| u64::from(u32::from_be_bytes([*a, *b, *c, *d])).min(size))
            .collect();
        places.push(size);
        let name = start.get(..32).unwrap_or_default();
        Ok(Self {
            kind: *kind,
            name: name.iter().copied().take_while(|byte| *byte != 0).collect(),
            file,
            places,
        })
    }

    /// The record number `at`.
    ///
    /// # Errors
    ///
    /// When there is no such record, or it can't be read.
    fn read(&mut self, at: usize) -> Result<Vec<u8>, Error> {
        let (Some(start), Some(end)) = (self.places.get(at), self.places.get(at.saturating_add(1))) else {
            return Err(Error::NoBook);
        };
        let size = end.checked_sub(*start).ok_or(Error::NoBook)?;
        if size > MOST_RECORD {
            return Err(io::Error::from(io::ErrorKind::FileTooLarge).into());
        }
        self.file.seek(SeekFrom::Start(*start))?;
        let mut record = Vec::with_capacity(usize_from_u64(size));
        (&mut self.file).take(size).read_to_end(&mut record)?;
        Ok(record)
    }
}

/// What the first record of a book says.
struct Header {
    /// The record it is. All others are counted from there, but the pictures are not.
    at: usize,
    record: Vec<u8>,
    /// The first picture of the file.
    pictures: usize,
}

impl Header {
    fn long(&self, at: usize) -> Option<usize> {
        // What is after the end of a short header is text.
        let end = self.length().map_or(16, |length| 16 + length);
        long(&self.record, at).filter(|_| at + 4 <= end)
    }

    /// How long the part is that a plain text for these readers doesn't have.
    fn length(&self) -> Option<usize> {
        (self.record.get(16..20)? == b"MOBI")
            .then(|| long(&self.record, 20))
            .flatten()
    }

    fn is_protected(&self) -> bool {
        short(&self.record, 12) != Some(0)
    }

    /// Whether it is one for the new readers.
    fn is_new(&self) -> bool {
        self.long(36) == Some(8)
    }

    fn read_text(&self, bytes: &[u8]) -> String {
        let encoding = match self.long(28) {
            Some(65001) => encoding_rs::UTF_8,
            _ => encoding_rs::WINDOWS_1252,
        };
        encoding.decode_without_bom_handling(bytes).0.into_owned()
    }

    /// What is said of the book, each with its kind.
    fn says(&self) -> Vec<(usize, &[u8])> {
        let mut all = Vec::new();
        let list = || {
            let has_some = self.long(128)? & 0x40 != 0;
            let list = self.record.get(16 + self.length()?..)?;
            (has_some && list.starts_with(b"EXTH")).then_some(list)
        };
        let Some(list) = list() else { return all };
        let mut at = 12;
        for _ in 0..long(list, 8).unwrap_or_default() {
            let (Some(kind), Some(length)) = (long(list, at), long(list, at + 4)) else {
                break;
            };
            let Some(said) = list.get(at + 8..at.saturating_add(length)) else {
                break;
            };
            all.push((kind, said));
            at += length;
        }
        all
    }

    fn says_number(&self, kind: usize) -> Option<usize> {
        let said = self.says().into_iter().find(|(of, _)| *of == kind)?;
        long(said.1, 0).filter(|number| *number != NONE)
    }

    /// The address of the picture `nth`, which is counted from 0.
    fn picture(&self, nth: usize, records: &Records) -> Option<String> {
        let at = self.pictures.checked_add(nth)?;
        (self.pictures != NONE && at + 1 < records.places.len()).then(|| format!("{PICTURE}{at}"))
    }

    fn about(&self, records: &Records) -> About {
        let says = self.says();
        let texts = |kind| {
            says.iter()
                .filter(move |(of, _)| *of == kind)
                .map(|(_, said)| self.read_text(said))
        };
        let full_name = || {
            let (at, length) = (self.long(84)?, self.long(88)?);
            Some(self.read_text(self.record.get(at..at.checked_add(length)?)?))
        };
        let title = texts(TITLE)
            .next()
            .or_else(full_name)
            .filter(|title| !title.trim().is_empty());
        About {
            title: title.unwrap_or_else(|| self.read_text(&records.name).replace('_', " ")),
            authors: texts(AUTHOR).collect(),
            cover: self.says_number(COVER).and_then(|nth| self.picture(nth, records)),
            is_protected: self.is_protected(),
        }
    }

    /// The text, unpacked, and whether there is more of it than is read.
    ///
    /// # Errors
    ///
    /// When it is damaged, or packed in a way that isn't known.
    fn text(&self, records: &mut Records) -> Result<(Vec<u8>, bool), Error> {
        let packed = short(&self.record, 0).ok_or(Error::NoBook)?;
        let huffman = if packed == 17480 {
            let (first, count) = (self.long(112).ok_or(Error::NoBook)?, self.long(116).unwrap_or_default());
            let first = self.at.checked_add(first).ok_or(Error::NoBook)?;
            let codes = records.read(first)?;
            let count = count.min(records.places.len());
            let phrases = (1..count)
                .map(|nth| records.read(first + nth))
                .collect::<Result<Vec<_>, _>>()?;
            Some(Huffman::read(&codes, &phrases)?)
        } else {
            None
        };
        // What follows the text in each record, which the text doesn't end with.
        let after = self.long(240).unwrap_or_default() & 0xFFFF;
        let mut text = Vec::new();
        for nth in 1..=short(&self.record, 8).ok_or(Error::NoBook)? {
            if text.len() >= MOST_TEXT {
                return Ok((text, true));
            }
            let Ok(record) = records.read(self.at + nth) else {
                // The rest was cut off. What there is of it is shown.
                return Ok((text, true));
            };
            let record = without_what_follows(&record, after);
            match (packed, &huffman) {
                (1, _) => text.extend_from_slice(record),
                (2, _) => unpack(record, &mut text),
                (_, Some(huffman)) => huffman.unpack(record, &mut text, MOST_TEXT)?,
                _ => return Err(Error::NoBook),
            }
        }
        Ok((text, false))
    }

    /// The page of a book for the new readers, without the styles and drawings that are after it.
    fn page_alone(&self, records: &mut Records, text: &mut Vec<u8>) {
        let mut end = || {
            let parts = self.long(192).filter(|at| *at != NONE)?;
            let parts = records.read(self.at.checked_add(parts)?).ok()?;
            parts.starts_with(b"FDST").then(|| long(&parts, 16)).flatten()
        };
        if self.is_new()
            && let Some(end) = end()
        {
            text.truncate(end);
        }
    }
}

/// `record` without what follows its text: numbers for the readers, whose kinds `after` has a bit for each.
fn without_what_follows(record: &[u8], after: usize) -> &[u8] {
    let mut text = record;
    for _ in 0..(after >> 1).count_ones() {
        // How long one is stands at its end, seven bits in each byte, and the first of them has the eighth.
        let mut length = 0_usize;
        for byte in text.iter().skip(text.len().saturating_sub(4)) {
            if byte & 0x80 != 0 {
                length = 0;
            }
            length = (length << 7) | usize::from(byte & 0x7F);
        }
        text = text.get(..text.len().saturating_sub(length)).unwrap_or_default();
    }
    if after & 1 != 0
        && let Some(last) = text.last()
    {
        // The rest of a letter that the next record has too.
        let length = usize::from(last & 3) + 1;
        text = text.get(..text.len().saturating_sub(length)).unwrap_or_default();
    }
    text
}

/// Unpacks a record as most are packed: what comes again is said by how far back it is.
fn unpack(packed: &[u8], into: &mut Vec<u8>) {
    let start = into.len();
    let mut bytes = packed.iter().copied();
    while let Some(byte) = bytes.next() {
        match byte {
            1..=8 => into.extend(bytes.by_ref().take(byte.into())),
            0 | 9..=0x7F => into.push(byte),
            0x80..=0xBF => {
                let pair = (usize::from(byte) << 8) | usize::from(bytes.next().unwrap_or_default());
                let (back, length) = ((pair >> 3) & 0x7FF, (pair & 7) + 3);
                for _ in 0..length {
                    let from = into.len().checked_sub(back).filter(|from| *from >= start);
                    let Some(again) = from.and_then(|from| into.get(from)).copied() else {
                        break;
                    };
                    into.push(again);
                }
            }
            0xC0..=0xFF => into.extend([b' ', byte ^ 0x80]),
        }
    }
}

/// Opens the book: the one for the new readers when there are two.
///
/// # Errors
///
/// When the file can't be read, or isn't such a book.
fn open(path: &Path) -> Result<(Records, Header), Error> {
    let mut records = Records::open(path)?;
    let record = records.read(0)?;
    let mut header = Header {
        at: 0,
        record,
        pictures: NONE,
    };
    header.pictures = header.long(108).unwrap_or(NONE);
    if let Some(at) = header.says_number(NEW_BEGINS)
        && at > 0
        && records.read(at - 1).is_ok_and(|before| before.starts_with(b"BOUNDARY"))
        && let Ok(record) = records.read(at)
    {
        let new = Header {
            at,
            record,
            pictures: header.pictures,
        };
        if new.is_new() {
            header = new;
        }
    }
    Ok((records, header))
}

/// Writes the book at `path` into `markdown`.
///
/// # Errors
///
/// When it can't be read, or isn't such a book.
pub(super) fn read(path: &Path, markdown: &mut Markdown) -> Result<(), Error> {
    let (mut records, header) = open(path)?;
    let about = header.about(&records);
    about.write(markdown);
    if about.is_protected {
        return Ok(());
    }
    let (mut text, goes_on) = header.text(&mut records)?;
    header.page_alone(&mut records, &mut text);
    if records.kind == *b"TEXtREAd" && !text.trim_ascii_start().starts_with(b"<") {
        write_plain(&header.read_text(&text), markdown);
    } else {
        let names = header.long(244).filter(|at| *at != NONE).and_then(|at| {
            let first = header.at.checked_add(at)?;
            index::chapters(first, &mut |at| records.read(at).ok())
        });
        let cover = about.cover.as_ref().map(|cover| format!("{INSIDE}{cover}"));
        for (name, chapter_text) in cut(&text, &names.unwrap_or_default()) {
            if markdown.is_full() {
                break;
            }
            let html = header.read_text(chapter_text);
            let written = page(&html, header.is_new(), &mut |address| {
                let nth = number_of(address)?.checked_sub(1)?;
                Some(format!("{INSIDE}{}", header.picture(nth, &records)?))
            });
            if !cover.as_ref().is_some_and(|cover| is_only(&written, cover)) {
                chapter(written, name.map(|name| header.read_text(name)).as_deref(), markdown);
            }
        }
    }
    if goes_on {
        markdown.goes_on();
    }
    Ok(())
}

/// Which picture `address` is, counted from 1: a number in the old books, and in the new ones one written with 32 digits.
fn number_of(address: &str) -> Option<usize> {
    if let Some(embedded) = address.strip_prefix("kindle:embed:") {
        let digits = embedded.split('?').next()?;
        return usize::from_str_radix(digits, 32).ok();
    }
    address.parse().ok()
}

/// `text` cut where the `chapters` begin, each with its name. What is before the first has none.
fn cut<'a>(text: &'a [u8], chapters: &'a [index::Chapter]) -> Vec<(Option<&'a [u8]>, &'a [u8])> {
    let mut parts: Vec<(Option<&[u8]>, &[u8])> = Vec::new();
    let (mut start, mut last, mut name) = (0, 0, None);
    for (begins, next) in chapters {
        // It can be said to begin in the middle of a tag.
        let from = begins.saturating_sub(LONGEST_TAG).max(last);
        let before = text.get(from..*begins).unwrap_or_default();
        let sign = before.iter().rposition(|byte| matches!(byte, b'<' | b'>'));
        let opened = sign.filter(|at| before.get(*at) == Some(&b'<'));
        let begins = opened.map_or(*begins, |at| from + at);
        if begins >= text.len() {
            break;
        }
        // Of several that begin at one place, the first is the outermost.
        if begins <= last && name.is_some() {
            continue;
        }
        let with_its_tags = with_what_it_is_in(text, begins, last);
        parts.push((name, text.get(start..with_its_tags).unwrap_or_default()));
        (start, last, name) = (with_its_tags, begins, Some(&**next));
    }
    parts.push((name, text.get(start..).unwrap_or_default()));
    parts
}

/// No tag is taken to be longer.
const LONGEST_TAG: usize = 4096;
/// A chapter's beginning is in no more tags than this.
const MOST_TAGS: usize = 16;

/// Where the tags begin that are opened right before `begins`: a chapter can be said to begin inside its own heading. None
/// before `least` is looked at, where the chapter before it begins.
fn with_what_it_is_in(text: &[u8], mut begins: usize, least: usize) -> usize {
    for _ in 0..MOST_TAGS {
        let from = begins.saturating_sub(LONGEST_TAG).max(least);
        let before = text.get(from..begins).unwrap_or_default().trim_ascii_end();
        // A comment can have tags in it.
        if !before.ends_with(b">") || before.ends_with(b"/>") || before.ends_with(b"-->") {
            break;
        }
        let Some(at) = before.iter().rposition(|byte| *byte == b'<') else {
            break;
        };
        let tag = before.get(at + 1..).unwrap_or_default();
        let name = tag.iter().take_while(|byte| byte.is_ascii_alphanumeric()).count();
        let name = tag.get(..name).unwrap_or_default().to_ascii_lowercase();
        // What is closed there, and what never has anything in it.
        if name.is_empty() || matches!(&*name, b"br" | b"hr" | b"img" | b"mbp" | b"wbr" | b"body" | b"html") {
            break;
        }
        begins = from + at;
    }
    begins
}

/// Writes `text`, which is a book of nothing but text.
fn write_plain(text: &str, markdown: &mut Markdown) {
    for paragraph in text.split("\n\n").map(|text| text.replace('\r', "")) {
        if markdown.is_full() {
            return;
        }
        let html = Cow::from(
            paragraph
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('\n', "<br>"),
        );
        chapter(page(&html, false, &mut |_| None), None, markdown);
    }
}

/// The picture that is `part` of the book at `path`.
///
/// # Errors
///
/// When the book can't be read, or has no such picture.
pub(super) fn picture(path: &Path, part: &str) -> Result<Vec<u8>, Error> {
    let mut records = Records::open(path)?;
    let at = part.strip_prefix(PICTURE).and_then(|at| at.parse().ok());
    let at = at.filter(|at| *at > 0).ok_or(Error::NoPart)?;
    records.read(at).map_err(|error| match error {
        Error::NoBook => Error::NoPart,
        error => error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the programs for it pack: letters as they are, a letter with the space before it, and what comes again.
    #[test]
    fn what_comes_again_and_a_space_before_a_letter_are_unpacked() {
        let mut packed = b"the".to_vec();
        packed.push(b'q' | 0x80);
        packed.extend(b"uick");
        packed.push(b't' | 0x80);
        packed.extend(b"he");
        // Six letters that are ten back, and four that are one back, which are there only as they are written.
        packed.extend([0x80, (10 << 3) | 3, 0x80, (1 << 3) | 1]);
        packed.extend([2, 0xC3, 0xBC]);
        let mut text = Vec::new();
        unpack(&packed, &mut text);
        assert_eq!(String::from_utf8(text).unwrap(), "the quick the quickkkkkü");
        // What would be before its beginning isn't there.
        let mut text = b"before ".to_vec();
        unpack(&[b'a', 0x80, 5 << 3], &mut text);
        assert_eq!(text, b"before a");
    }

    #[test]
    fn a_chapter_right_inside_another_has_its_own_part() {
        let text = b"<section id=1><section id=2><p>One</p>";
        let chapters = [
            (14, b"Part 1".to_vec()),
            (28, b"Chapter 1".to_vec()),
            (28, b"The same".to_vec()),
        ];
        let parts = cut(text, &chapters);
        let names: Vec<_> = parts.iter().filter_map(|(name, _)| *name).collect();
        assert_eq!(names, [&b"Part 1"[..], b"Chapter 1"]);
        assert_eq!(parts[1].1, b"<section id=1>", "each has its own text");
        assert_eq!(
            parts.iter().flat_map(|(_, text)| *text).copied().collect::<Vec<_>>(),
            text
        );
    }

    /// It is packed to almost nothing, and has as many chapters as there can be.
    #[test]
    fn a_book_of_nothing_but_tags_is_cut_soon() {
        let text = b"<b>".repeat(1 << 21);
        let chapters: Vec<_> = (0..10_000)
            .map(|nth| (text.len() - 3 * nth - 3, b"A".to_vec()))
            .collect();
        let start = std::time::Instant::now();
        cut(&text, &chapters);
        cut(&vec![b'a'; 1 << 22], &chapters);
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }

    #[test]
    fn a_chapter_takes_the_tags_along_that_it_is_in() {
        let begins = |text: &str| {
            let (before, after) = text.split_once('|').unwrap();
            let begins = with_what_it_is_in(format!("{before}{after}").as_bytes(), before.len(), 0);
            before.get(..begins).unwrap().to_owned()
        };
        assert_eq!(begins("<p>a</p> <div class='x'> <h1>|A</h1>"), "<p>a</p> ");
        for before in [
            "<p>a</p>",
            "<p>a",
            "<img src='a'>",
            "<br/>",
            "<mbp:pagebreak>",
            "<body>",
            "<!-- <b> -->",
            "",
        ] {
            assert_eq!(begins(&format!("{before}|<h1>A</h1>")), before);
        }
    }
}
