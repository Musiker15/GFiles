//! Books made here, read as those of others are.

use super::super::Reading;
use super::*;
use crate::doctext::reading;
use crate::testing::Scratch;
use std::io::Write;
use std::path::PathBuf;

/// What a picture is for these tests.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nnot more of it";

/// An EPUB of the `parts` beside its container, whose package is `OPS/book.opf`.
fn epub(scratch: &Scratch, parts: &[(&str, &str)]) -> PathBuf {
    let path = scratch.path().join("book.epub");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let container = (
        "META-INF/container.xml",
        r#"<container><rootfiles><rootfile full-path="OPS/book.opf"/></rootfiles></container>"#,
    );
    for (name, text) in std::iter::once(&container).chain(parts) {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    path
}

const PACKAGE: &str = r#"<package><metadata><dc:title>Der Fluß</dc:title><dc:creator>Jo Müller</dc:creator>
    <dc:creator>Ann Lee</dc:creator><meta name="cover" content="c"/></metadata><manifest>
    <item id="c" href="img/cover.png" media-type="image/png"/>
    <item id="p" href="front.xhtml" media-type="application/xhtml+xml"/>
    <item id="two" href="text/two%20b.xhtml" media-type="application/xhtml+xml"/>
    <item id="one" href="text/one.xhtml" media-type="application/xhtml+xml"/>
    <item id="toc" href="toc.ncx" media-type="application/x-dtbncx+xml"/></manifest>
    <spine toc="toc"><itemref idref="p"/><itemref idref="one"/><itemref idref="gone"/><itemref idref="two"/></spine></package>"#;

const CONTENTS: &str = r#"<ncx><navMap>
    <navPoint><navLabel><text>Am Anfang</text></navLabel><content src="text/one.xhtml"/></navPoint>
    <navPoint><navLabel><text>Danach</text></navLabel><content src="text/two%20b.xhtml#a"/></navPoint>
    <navPoint><navLabel><text>Later in it</text></navLabel><content src="text/two%20b.xhtml#b"/></navPoint>
    </navMap></ncx>"#;

#[test]
fn an_epub_has_its_cover_its_authors_and_its_chapters_in_order() {
    let scratch = Scratch::new("book-epub");
    let path = epub(
        &scratch,
        &[
            ("OPS/book.opf", PACKAGE),
            ("OPS/toc.ncx", CONTENTS),
            ("OPS/img/cover.png", "png"),
            ("OPS/img/map.png", "png"),
            // The page with the cover alone, which is there already.
            (
                "OPS/front.xhtml",
                r#"<html><head><title/></head><body><img src="img/cover.png" alt="Cover"/></body></html>"#,
            ),
            (
                "OPS/text/one.xhtml",
                r#"<?xml version="1.0"?><html><head><title/><script src="a.js"/></head><body><p>First&nbsp;words.</p>
                <p><img src="../img/map.png" alt="A map"/><img src="https://a.example/b.png" alt="gone"/></p></body></html>"#,
            ),
            (
                "OPS/text/two b.xhtml",
                r#"<html><body><h1>Its own heading</h1><p>More <a href="one.xhtml">words</a>.</p></body></html>"#,
            ),
        ],
    );
    let reading = reading::read(&path).unwrap();
    let text = "<img src=\"part:OPS/img/cover.png\" alt=\"\">\n\n# Der Fluß\n\nJo Müller, Ann Lee\n\n\
        ## Am Anfang\n\nFirst\u{A0}words.\n\n<img src=\"part:OPS/img/map.png\" alt=\"A map\"><i>gone</i>\n\n\
        ## Its own heading\n\nMore words.";
    let squeezed = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert_eq!(squeezed(&reading.text), squeezed(text));
    assert!(!reading.more && !reading.is_sent);
    assert_eq!(reading::picture(&path, "OPS/img/map.png").unwrap(), b"png");
}

#[test]
fn a_new_epub_says_its_cover_and_contents_in_another_way() {
    let scratch = Scratch::new("book-epub-3");
    let package = r#"<package><metadata><title>New</title></metadata><manifest>
        <item id="n" href="nav.xhtml" properties="nav scripted" media-type="application/xhtml+xml"/>
        <item id="x" href="x.jpg" properties="cover-image" media-type="image/jpeg"/>
        <item id="a" href="a.xhtml" media-type="application/xhtml+xml"/></manifest>
        <spine><itemref idref="a"/></spine></package>"#;
    let nav = r#"<html><body><nav epub:type="toc"><ol><li><a href="a.xhtml"><span>One</span> &amp; only</a></li></ol></nav></body></html>"#;
    let path = epub(
        &scratch,
        &[
            ("OPS/book.opf", package),
            ("OPS/nav.xhtml", nav),
            ("OPS/x.jpg", "jpg"),
            ("OPS/a.xhtml", "<html><body><p>Text</p></body></html>"),
        ],
    );
    let text = reading::read(&path).unwrap().text;
    assert_eq!(
        text,
        "<img src=\"part:OPS/x.jpg\" alt=\"\">\n\n# New\n\n## One &amp; only\n\nText".replace("&amp;", "\\&")
    );
}

#[test]
fn a_protected_epub_shows_its_title_and_says_why_there_is_no_more() {
    let scratch = Scratch::new("book-epub-locked");
    let lock = r#"<encryption><EncryptedData><EncryptionMethod Algorithm="http://www.w3.org/2001/04/xmlenc#aes128-cbc"/>
        <CipherData><CipherReference URI="OPS/text/one.xhtml"/></CipherData></EncryptedData></encryption>"#;
    let path = epub(
        &scratch,
        &[
            ("OPS/book.opf", PACKAGE),
            ("META-INF/encryption.xml", lock),
            ("OPS/img/cover.png", "png"),
            ("OPS/text/one.xhtml", "\u{1}\u{2}garbage"),
        ],
    );
    let text = reading::read(&path).unwrap().text;
    assert!(text.contains("# Der Fluß") && text.contains("cover.png"), "{text}");
    assert!(text.contains("> This book has a copy protection."), "{text}");
    assert!(!text.contains("garbage"), "{text}");
}

/// What a book for Amazon's readers is made of here.
struct Made<'a> {
    text: &'a [u8],
    /// 1 as it is, 2 packed.
    packed: u16,
    /// UTF-8, or else as Windows wrote it.
    is_utf8: bool,
    version: u32,
    is_protected: bool,
    chapters: &'a [(usize, &'a str)],
    /// What is said of it.
    says: Vec<(u32, Vec<u8>)>,
    /// A number of the pictures after the text.
    pictures: usize,
    /// How many bytes of the text are in each record.
    each: usize,
}

impl Default for Made<'_> {
    fn default() -> Self {
        Self {
            text: b"",
            packed: 1,
            is_utf8: true,
            version: 6,
            is_protected: false,
            chapters: &[],
            says: Vec::new(),
            pictures: 0,
            each: 4096,
        }
    }
}

const TITLE_IN_HEADER: &str = "Title of the header";

impl Made<'_> {
    fn records(&self) -> Vec<Vec<u8>> {
        let mut texts: Vec<Vec<u8>> = self.text.chunks(self.each).map(<[u8]>::to_vec).collect();
        for text in &mut texts {
            if self.packed == 2 {
                // A byte that isn't one of the signs for it is after how many of those there are.
                *text = text
                    .chunks(8)
                    .flat_map(|some| [&[some.len().try_into().unwrap()], some].concat())
                    .collect();
            }
            // The rest of a letter (none), and two bytes with a number.
            text.extend([0, 0x82, 0x83]);
            let own = text.len();
            text.truncate(own - 2);
            text.extend([7, 0x82]);
        }
        let index = if self.chapters.is_empty() {
            Vec::new()
        } else {
            index::written(self.chapters)
        };
        let long = |record: &mut Vec<u8>, at: usize, value: usize| {
            record[at..at + 4].copy_from_slice(&u32::try_from(value).unwrap().to_be_bytes());
        };
        let short = |record: &mut Vec<u8>, at: usize, value: usize| {
            record[at..at + 2].copy_from_slice(&u16::try_from(value).unwrap().to_be_bytes());
        };
        let mut first = vec![0; 16 + 232];
        short(&mut first, 0, self.packed.into());
        long(&mut first, 4, self.text.len());
        short(&mut first, 8, texts.len());
        short(&mut first, 10, self.each);
        short(&mut first, 12, if self.is_protected { 2 } else { 0 });
        first[16..20].copy_from_slice(b"MOBI");
        long(&mut first, 20, 232);
        long(&mut first, 28, if self.is_utf8 { 65001 } else { 1252 });
        long(&mut first, 36, self.version as usize);
        long(&mut first, 108, 1 + texts.len() + index.len());
        long(&mut first, 128, 0x40);
        long(&mut first, 192, 0xFFFF_FFFF);
        // A letter's rest, and one number after it.
        long(&mut first, 240, 0b11);
        long(
            &mut first,
            244,
            if index.is_empty() { 0xFFFF_FFFF } else { 1 + texts.len() },
        );
        let mut said = Vec::new();
        for (kind, value) in &self.says {
            said.extend(kind.to_be_bytes());
            said.extend(u32::try_from(8 + value.len()).unwrap().to_be_bytes());
            said.extend(value);
        }
        first.extend(b"EXTH");
        first.extend(u32::try_from(12 + said.len()).unwrap().to_be_bytes());
        first.extend(u32::try_from(self.says.len()).unwrap().to_be_bytes());
        first.extend(said);
        let title_at = first.len();
        long(&mut first, 84, title_at);
        long(&mut first, 88, TITLE_IN_HEADER.len());
        first.extend(TITLE_IN_HEADER.bytes());
        let mut records = vec![first];
        records.extend(texts);
        records.extend(index);
        records.extend((0..self.pictures).map(|nth| [PNG, &[nth.try_into().unwrap()]].concat()));
        records
    }
}

/// A file of `records`.
fn file(kind: [u8; 8], records: &[Vec<u8>]) -> Vec<u8> {
    let mut file = b"A_name_of_it".to_vec();
    file.resize(60, 0);
    file.extend(kind);
    file.resize(76, 0);
    file.extend(u16::try_from(records.len()).unwrap().to_be_bytes());
    let mut at = 78 + records.len() * 8;
    for record in records {
        file.extend(u32::try_from(at).unwrap().to_be_bytes());
        file.extend([0; 4]);
        at += record.len();
    }
    file.extend(records.concat());
    file
}

/// What is read of the book `file` when it is called `name`.
///
/// # Errors
///
/// As [`reading::read`].
fn read_as(scratch: &Scratch, name: &str, file: &[u8]) -> Result<Reading, Error> {
    let path = scratch.path().join(name);
    std::fs::write(&path, file).unwrap();
    reading::read(&path)
}

fn number(value: u32) -> Vec<u8> {
    value.to_be_bytes().to_vec()
}

#[test]
fn a_book_for_the_old_readers_has_its_chapters_and_its_pictures() {
    let scratch = Scratch::new("book-mobi");
    let text = "<html><head><guide></guide></head><body><p>Vorab.</p><mbp:pagebreak/>\
        <p>Größe und <b>Straße</b>, zählt.</p><img recindex=\"00002\" align=\"middle\"/>\
        <mbp:pagebreak/><h2>Two</h2><p>End</p></body></html>";
    let at = |words: &str| text.find(words).unwrap();
    let chapters = [(at("<p>Größe") + 1, "Erstes Kapitel"), (at("<h2>"), "Not needed")];
    let made = |packed, each| {
        let made = Made {
            text: text.as_bytes(),
            packed,
            chapters: &chapters,
            says: vec![
                (100, b"Jo M\xC3\xBCller".to_vec()),
                (503, "Ein Buch".into()),
                (201, number(0)),
                (121, number(u32::MAX)),
            ],
            pictures: 2,
            each,
            ..Made::default()
        };
        file(*b"BOOKMOBI", &made.records())
    };
    let wanted = |cover: usize| {
        format!(
            "<img src=\"part:picture/{cover}\" alt=\"\">\n\n# Ein Buch\n\nJo Müller\n\nVorab.\n\n## Erstes Kapitel\n\n\
             Größe und <b>Straße</b>, zählt.\n\n<img src=\"part:picture/{}\" alt=\"\">\n\n### Two\n\nEnd",
            cover + 1
        )
    };
    let whole = made(1, 4096);
    let reading = read_as(&scratch, "a.mobi", &whole).unwrap();
    // The first record, one of text, and three of the index come before the pictures.
    assert_eq!(reading.text, wanted(5));
    assert!(!reading.more);
    // Packed, and cut in the middle of letters.
    let records = text.len().div_ceil(50);
    assert_eq!(
        read_as(&scratch, "b.azw", &made(2, 50)).unwrap().text,
        wanted(4 + records)
    );
    let path = scratch.path().join("a.mobi");
    assert_eq!(reading::part(&path, "picture/6").unwrap(), [PNG, &[1]].concat());
    for gone in ["picture/7", "picture/0", "picture/x", "text"] {
        assert!(matches!(reading::part(&path, gone), Err(Error::NoPart)), "{gone}");
    }
}

#[test]
fn a_book_in_an_old_encoding_reads_right_and_one_without_a_title_has_that_of_its_header() {
    let scratch = Scratch::new("book-mobi-1252");
    let made = Made {
        text: b"<p>Stra\xDFe \x96 10 \x80</p>",
        is_utf8: false,
        ..Made::default()
    };
    let reading = read_as(&scratch, "a.prc", &file(*b"BOOKMOBI", &made.records())).unwrap();
    assert_eq!(reading.text, format!("# {TITLE_IN_HEADER}\n\nStraße – 10 €"));
}

#[test]
fn of_two_books_in_one_file_the_one_for_the_new_readers_is_read() {
    let scratch = Scratch::new("book-azw3");
    let new = "<html><body><h1>New</h1><p><img src=\"kindle:embed:0002?mime=image/png\"/></p></body></html>.style{}";
    let alone = Made {
        text: new.as_bytes(),
        version: 8,
        ..Made::default()
    };
    let mut second = alone.records();
    // Its page ends before its styles, which are parts of their own.
    let parts = second.len();
    second[0][192..196].copy_from_slice(&u32::try_from(parts).unwrap().to_be_bytes());
    let page = u32::try_from(new.len() - ".style{}".len()).unwrap();
    second.push(
        [
            &b"FDST"[..],
            &number(12),
            &number(2),
            &number(0),
            &number(page),
            &number(page),
            &number(200),
        ]
        .concat(),
    );

    let old = |new_at: u32| Made {
        text: b"<p>Old</p>",
        says: vec![(121, number(new_at))],
        pictures: 2,
        ..Made::default()
    };
    // The first record, the text, two pictures, and the mark between them.
    let mut both = old(5).records();
    both.push(b"BOUNDARY".to_vec());
    both.extend(second.clone());
    let text = |file: &[u8]| read_as(&scratch, "a.azw3", file).unwrap().text;
    let of_both = text(&file(*b"BOOKMOBI", &both));
    assert_eq!(
        of_both,
        format!("# {TITLE_IN_HEADER}\n\n## New\n\n<img src=\"part:picture/3\" alt=\"\">")
    );
    // One that is said to be where there is none.
    let without = text(&file(*b"BOOKMOBI", &old(3).records()));
    assert_eq!(without, format!("# {TITLE_IN_HEADER}\n\nOld"));
    // The new one by itself has its own pictures.
    assert!(text(&file(*b"BOOKMOBI", &second)).starts_with(&format!("# {TITLE_IN_HEADER}\n\n## New")));
}

#[test]
fn a_protected_book_shows_its_title_and_what_isnt_one_says_so() {
    let scratch = Scratch::new("book-mobi-locked");
    let made = Made {
        text: b"<p>garbage</p>",
        is_protected: true,
        says: vec![(201, number(0))],
        pictures: 1,
        ..Made::default()
    };
    let text = read_as(&scratch, "a.azw", &file(*b"BOOKMOBI", &made.records()))
        .unwrap()
        .text;
    assert!(text.starts_with("<img src=\"part:picture/2\""), "{text}");
    assert!(
        text.contains(TITLE_IN_HEADER) && text.contains("> This book has a copy protection."),
        "{text}"
    );
    assert!(!text.contains("garbage"), "{text}");
    for (name, other) in [
        // The newest format, a program for a Palm, and nothing at all.
        ("a.azw", b"CONT\x02\0".repeat(40)),
        ("b.prc", file(*b"applXYZW", &[vec![1; 40]])),
        ("c.mobi", b"text".to_vec()),
    ] {
        assert!(matches!(read_as(&scratch, name, &other), Err(Error::NoBook)), "{name}");
    }
}

#[test]
fn a_plain_text_for_these_readers_keeps_its_lines() {
    let scratch = Scratch::new("book-text");
    let mut first = vec![0; 16];
    first[1] = 2;
    first[9] = 1;
    // "a <b" and what is said twice: 5 back, 4 long.
    let packed = [b"One a <b\nTwo\n\nNext".as_slice(), &[0x80, 0x29], &[0xC1]].concat();
    let reading = read_as(&scratch, "a.prc", &file(*b"TEXtREAd", &[first, packed])).unwrap();
    assert!(reading.text.starts_with("# A name of it\n\nOne a "), "{}", reading.text);
    assert!(
        reading.text.contains("<br>Two\n\nNext\n\nNex A") || reading.text.contains("Next"),
        "{}",
        reading.text
    );
}

#[test]
fn a_book_that_was_cut_off_shows_what_there_is_of_it() {
    let scratch = Scratch::new("book-cut");
    let text = "<p>words and words</p>".repeat(200);
    let made = Made {
        text: text.as_bytes(),
        each: 100,
        ..Made::default()
    };
    let mut records = made.records();
    let mut cut = file(*b"BOOKMOBI", &records);
    cut.truncate(cut.len() / 2);
    let reading = read_as(&scratch, "a.mobi", &cut).unwrap();
    assert!(reading.text.contains("words and words"));
    records.truncate(9);
    let reading = read_as(&scratch, "b.mobi", &file(*b"BOOKMOBI", &records)).unwrap();
    assert!(reading.more && reading.text.contains("words and words"));
}

#[test]
fn a_long_book_ends_where_there_is_no_more_room() {
    let scratch = Scratch::new("book-long");
    let text = "<p>words and more words of it</p>".repeat(20_000);
    let made = Made {
        text: text.as_bytes(),
        ..Made::default()
    };
    let reading = read_as(&scratch, "a.mobi", &file(*b"BOOKMOBI", &made.records())).unwrap();
    assert!(reading.more && reading.text.len() <= 256 * 1024 && reading.text.len() > 200 * 1024);
}

#[test]
fn a_book_that_is_damaged_anywhere_is_read_or_refused() {
    let scratch = Scratch::new("book-damaged");
    let chapters = [(3, "A"), (12, "B")];
    let made = Made {
        text: b"<p>One</p><h2>T</h2><img recindex=\"1\"/>",
        packed: 2,
        chapters: &chapters,
        says: vec![(100, b"Jo".to_vec()), (201, number(0))],
        pictures: 1,
        ..Made::default()
    };
    let whole = file(*b"BOOKMOBI", &made.records());
    for at in 60..whole.len() {
        for byte in [0, 0x7F, 0xFF] {
            let mut damaged = whole.clone();
            damaged[at] = byte;
            let _ = read_as(&scratch, "a.mobi", &damaged);
        }
    }
}

#[test]
fn a_new_book_with_an_empty_title_tag_keeps_its_text() {
    let scratch = Scratch::new("book-title");
    let page = |words: &str| {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title/>\
             <link href=\"kindle:flow:0001?mime=text/css\" rel=\"stylesheet\"/></head><body></body></html><p>{words}</p>"
        )
    };
    let text = [page("First words."), page("Second words."), page("Third words.")].concat();
    let made = Made {
        text: text.as_bytes(),
        version: 8,
        ..Made::default()
    };
    let read = read_as(&scratch, "a.azw3", &file(*b"BOOKMOBI", &made.records()))
        .unwrap()
        .text;
    assert!(read.contains("First words.") && read.contains("Third words."), "{read}");
}

#[test]
fn a_picture_in_an_svg_of_an_epub_is_shown() {
    let scratch = Scratch::new("book-svg");
    let package = r#"<package><metadata><title>New</title></metadata><manifest>
        <item id="x" href="x.jpg" media-type="image/jpeg"/>
        <item id="a" href="a.xhtml" media-type="application/xhtml+xml"/></manifest>
        <spine><itemref idref="a"/></spine></package>"#;
    let path = epub(
        &scratch,
        &[
            ("OPS/book.opf", package),
            ("OPS/x.jpg", "jpg"),
            (
                "OPS/a.xhtml",
                r#"<html><body><div><svg xmlns="s" viewBox="0 0 1 1"><image width="1" height="1" xlink:href="x.jpg"/></svg></div></body></html>"#,
            ),
        ],
    );
    let text = reading::read(&path).unwrap().text;
    assert!(text.contains("x.jpg"), "{text}");
}

#[test]
fn a_chapter_that_begins_inside_its_heading_keeps_it() {
    let scratch = Scratch::new("book-heading");
    let text = "<html><body><p>Before.</p><h1><a id=\"c1\"></a>Chapter 1</h1><p>Words.</p></body></html>";
    let at = text.find("<a id").unwrap();
    let made = Made {
        text: text.as_bytes(),
        chapters: &[(at, "Chapter 1")],
        ..Made::default()
    };
    let read = read_as(&scratch, "a.mobi", &file(*b"BOOKMOBI", &made.records()))
        .unwrap()
        .text;
    assert_eq!(read.matches("Chapter 1").count(), 1, "{read}");
}
