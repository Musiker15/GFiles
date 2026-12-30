//! A mail as Outlook saves it (`.msg`, MS-OXMSG): a compound file with a stream for each property, and a storage for each
//! person it is for and for each file it has with it.

use super::{MOST, Mail, Part, Person, Piece, is_shown, mail_name, name_of};
use crate::doctext::Error;
use cfb::CompoundFile;
use encoding_rs::Encoding;
use std::fs::File;
use std::io::{self, Cursor, Read, Seek, Write};
use std::path::{Path, PathBuf};

/// The numbers of the properties that are read.
mod id {
    pub(super) const SUBJECT: u16 = 0x0037;
    pub(super) const SUBMITTED: u16 = 0x0039;
    pub(super) const DELIVERED: u16 = 0x0E06;
    /// For whom it was sent, by name, by address, and by the address of the web.
    pub(super) const FROM: [u16; 3] = [0x0042, 0x0065, 0x5D02];
    /// Who sent it.
    pub(super) const SENDER: [u16; 3] = [0x0C1A, 0x0C1F, 0x5D01];
    pub(super) const TO: u16 = 0x0E04;
    pub(super) const COPIES: u16 = 0x0E03;
    pub(super) const TEXT: u16 = 0x1000;
    pub(super) const FORMATTED: u16 = 0x1009;
    pub(super) const HTML: u16 = 0x1013;
    /// Those of its text, and of its HTML.
    pub(super) const CODE_PAGES: [u16; 2] = [0x3FFD, 0x3FDE];
    pub(super) const KIND_OF_RECIPIENT: u16 = 0x0C15;
    pub(super) const NAME: u16 = 0x3001;
    pub(super) const ADDRESS: u16 = 0x3003;
    pub(super) const WEB_ADDRESS: u16 = 0x39FE;
    pub(super) const DATA: u16 = 0x3701;
    pub(super) const SHORT_NAME: u16 = 0x3704;
    pub(super) const LONG_NAME: u16 = 0x3707;
    pub(super) const CONTENT_ID: u16 = 0x3712;
    pub(super) const MIME: u16 = 0x370E;
}

const PROPERTIES: &str = "__properties_version1.0";
const NAMES: &str = "__nameid_version1.0";
/// No property is longer than this. A file that is sent along isn't read with the mail.
const LONGEST: u64 = 32 << 20;

/// Reads the mail at `path`.
///
/// # Errors
///
/// When its file can't be read, or isn't one of Outlook's.
pub(super) fn read(path: &Path) -> Result<Mail, Error> {
    let mut file = open(path)?;
    let top = Folder::new(&mut file, PathBuf::from("/"), 32, [None; 2]);
    if top.numbers.is_empty() && !file.exists(top.path.join(NAMES)) {
        return Err(Error::NoMail);
    }
    let mut mail = Mail {
        subject: top.text(&mut file, id::SUBJECT),
        sent: [id::SUBMITTED, id::DELIVERED]
            .into_iter()
            .find_map(|date| top.date(date)),
        ..Mail::default()
    };
    mail.from = [id::FROM, id::SENDER]
        .into_iter()
        .map(|[name, address, web]| person(&top, &mut file, name, web, address))
        .find(|one| *one != Person::default())
        .into_iter()
        .collect();
    for path in storages(&file, "__recip_version1.0_#") {
        let of = Folder::new(&mut file, path, 8, top.pages);
        let one = person(&of, &mut file, id::NAME, id::WEB_ADDRESS, id::ADDRESS);
        match of.number(id::KIND_OF_RECIPIENT) {
            // One that was hidden from the others is seen in the mail of who wrote it.
            Some(2 | 3) => mail.copies.push(one),
            _ => mail.to.push(one),
        }
    }
    // A mail that wasn't sent yet may have the names alone.
    for (people, names) in [(&mut mail.to, id::TO), (&mut mail.copies, id::COPIES)] {
        if people.is_empty() {
            let name = top.text(&mut file, names);
            people.extend((!name.is_empty()).then(|| Person {
                name,
                ..Person::default()
            }));
        }
    }
    let html = top.html(&mut file);
    mail.body.push(if html.trim().is_empty() {
        let text = top.text(&mut file, id::TEXT);
        let formatted = top.path.join(stream_of(id::FORMATTED, "0102"));
        mail.is_formatted = text.trim().is_empty() && file.is_stream(formatted);
        Piece::Text(text)
    } else {
        Piece::Html(html)
    });
    for (nth, path) in storages(&file, "__attach_version1.0_#").into_iter().enumerate() {
        mail.parts.push(sent_along(&mut file, path, nth, top.pages));
    }
    Ok(mail)
}

/// The bytes of the part with this `key` of the mail at `path`, if it is called `name`.
///
/// # Errors
///
/// When its file can't be read.
pub(super) fn part(path: &Path, key: &str, name: &str) -> Result<Option<Vec<u8>>, Error> {
    let mut file = open(path)?;
    let at = key.parse::<usize>().ok();
    let Some(path) = at.and_then(|at| storages(&file, "__attach_version1.0_#").into_iter().nth(at)) else {
        return Ok(None);
    };
    let pages = Folder::new(&mut file, PathBuf::from("/"), 32, [None; 2]).pages;
    if sent_along(&mut file, path.clone(), at.unwrap_or_default(), pages).name != name {
        return Ok(None);
    }
    let mail = path.join(stream_of(id::DATA, "000D"));
    if file.is_storage(&mail) {
        return Ok(Some(as_a_file(&mut file, &mail)?));
    }
    let data = path.join(stream_of(id::DATA, "0102"));
    if !file.is_stream(&data) {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    file.open_stream(data)?.read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}

/// # Errors
///
/// When the file can't be read, or is no compound file.
fn open(path: &Path) -> Result<CompoundFile<File>, Error> {
    cfb::open(path).map_err(|error| match error.kind() {
        io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidInput => Error::NoMail,
        _ => error.into(),
    })
}

/// The storages at the top of the file whose names begin with `start`, in their order.
fn storages(file: &CompoundFile<File>, start: &str) -> Vec<PathBuf> {
    let mut found: Vec<_> = file
        .read_root_storage()
        .filter(|entry| entry.is_storage() && entry.name().starts_with(start))
        .map(|entry| entry.path().to_path_buf())
        .take(MOST)
        .collect();
    found.sort();
    found
}

fn stream_of(property: u16, kind: &str) -> String {
    format!("__substg1.0_{property:04X}{kind}")
}

fn person(of: &Folder, file: &mut CompoundFile<File>, name: u16, web: u16, address: u16) -> Person {
    let (name, web, address) = (of.text(file, name), of.text(file, web), of.text(file, address));
    // Exchange's own addresses say nothing to anyone.
    let address = if web.is_empty() && !address.starts_with('/') {
        address
    } else {
        web
    };
    Person { name, address }
}

/// The file sent along in the storage at `path`, the `nth` one.
fn sent_along(file: &mut CompoundFile<File>, path: PathBuf, nth: usize, pages: Pages) -> Part {
    let mail = path.join(stream_of(id::DATA, "000D"));
    let of = Folder::new(file, path, 8, pages);
    let mut is_named = true;
    let (name, size) = if file.is_storage(&mail) {
        let subject = Folder::new(file, mail.clone(), 24, pages).text(file, id::SUBJECT);
        let streams = file
            .walk_storage(&mail)
            .into_iter()
            .flatten()
            .filter(cfb::Entry::is_stream);
        (mail_name(&subject, "msg"), streams.map(|stream| stream.len()).sum())
    } else {
        let names = [id::LONG_NAME, id::SHORT_NAME, id::NAME];
        let name = names
            .into_iter()
            .map(|name| of.text(file, name))
            .find(|name| !name.is_empty());
        is_named = name.is_some();
        let data = file.entry(of.path.join(stream_of(id::DATA, "0102")));
        (
            name_of(&name.unwrap_or_default(), "file"),
            data.map_or(0, |data| data.len()),
        )
    };
    let content_id = of.text(file, id::CONTENT_ID);
    Part {
        key: nth.to_string(),
        name,
        size,
        id: (!content_id.is_empty()).then(|| content_id.trim_matches(['<', '>']).to_owned()),
        is_picture: of.text(file, id::MIME).strip_prefix("image/").is_some_and(is_shown),
        is_named,
    }
}

/// The mail in the storage at `path` of another one, as a file of its own.
///
/// # Errors
///
/// When it can't be read.
fn as_a_file(file: &mut CompoundFile<File>, path: &Path) -> io::Result<Vec<u8>> {
    let mut made = CompoundFile::create(Cursor::new(Vec::new()))?;
    let below: Vec<_> = file
        .walk_storage(path)?
        .map(|entry| (entry.path().to_path_buf(), entry.is_storage()))
        .collect();
    // What the numbers of some properties stand for is there once for all mails in the file.
    let names: Vec<_> = file
        .walk_storage(Path::new("/").join(NAMES))
        .into_iter()
        .flatten()
        .map(|entry| (entry.path().to_path_buf(), entry.is_storage()))
        .collect();
    let of_the_mail = below.iter().map(|(from, is_storage)| (path, from, *is_storage));
    let of_the_names = names
        .iter()
        .map(|(from, is_storage)| (Path::new("/"), from, *is_storage));
    for (base, from, is_storage) in of_the_mail.chain(of_the_names) {
        let Ok(name) = from.strip_prefix(base) else { continue };
        if name.as_os_str().is_empty() {
            continue;
        }
        let to = Path::new("/").join(name);
        if is_storage {
            made.create_storage_all(&to)?;
            continue;
        }
        let mut bytes = Vec::new();
        file.open_stream(from)?.read_to_end(&mut bytes)?;
        if name == Path::new(PROPERTIES) && bytes.len() >= 24 {
            // One on its own has eight bytes more before them.
            bytes.splice(24..24, [0; 8]);
        }
        made.create_stream(&to)?.write_all(&bytes)?;
    }
    made.flush()?;
    Ok(made.into_inner().into_inner())
}

/// A storage of the file with properties in it.
struct Folder {
    path: PathBuf,
    /// The properties that are numbers or dates, by their numbers.
    numbers: Vec<(u16, u64)>,
    pages: Pages,
}

/// The code pages of the text that isn't in Unicode, and of the HTML, where they are known.
type Pages = [Option<u64>; 2];

impl Folder {
    /// The one at `path`, whose list of properties begins after `head` bytes. Where it doesn't say which code pages it is in,
    /// those are `pages`.
    fn new<F: Read + Seek>(file: &mut CompoundFile<F>, path: PathBuf, head: usize, pages: Pages) -> Self {
        let list = bytes_of(file, &path.join(PROPERTIES)).unwrap_or_default();
        let entries = list.get(head..).unwrap_or_default().as_chunks::<16>().0;
        let number = |entry: &[u8; 16]| {
            let [_, _, low, high, _, _, _, _, value @ ..] = *entry;
            (u16::from_le_bytes([low, high]), u64::from_le_bytes(value))
        };
        let mut folder = Self {
            numbers: entries.iter().map(number).collect(),
            path,
            pages: [None; 2],
        };
        let [text, html] = id::CODE_PAGES.map(|page| folder.number(page));
        folder.pages = [text.or(html).or(pages[0]), html.or(text).or(pages[1])];
        folder
    }

    fn number(&self, property: u16) -> Option<u64> {
        let found = self.numbers.iter().find(|(number, _)| *number == property);
        found.map(|(_, value)| value & 0xFFFF_FFFF)
    }

    /// A date in milliseconds since 1970.
    fn date(&self, property: u16) -> Option<i64> {
        /// Between 1601, which Windows counts from in steps of 100 ns, and 1970.
        const BEFORE_1970: i64 = 11_644_473_600_000;
        let (_, value) = self.numbers.iter().find(|(number, _)| *number == property)?;
        let date = i64::try_from(value / 10_000).ok()? - BEFORE_1970;
        (date > 0).then_some(date)
    }

    /// A text, or nothing where there is none.
    fn text(&self, file: &mut CompoundFile<File>, property: u16) -> String {
        if let Some(bytes) = bytes_of(file, &self.path.join(stream_of(property, "001F"))) {
            return encoding_rs::UTF_16LE.decode_without_bom_handling(&bytes).0.into_owned();
        }
        let bytes = bytes_of(file, &self.path.join(stream_of(property, "001E")));
        bytes.map_or_else(String::new, |bytes| {
            encoding_of(self.pages[0])
                .decode_without_bom_handling(&bytes)
                .0
                .into_owned()
        })
    }

    fn html(&self, file: &mut CompoundFile<File>) -> String {
        match bytes_of(file, &self.path.join(stream_of(id::HTML, "0102"))) {
            Some(bytes) => encoding_of(self.pages[1]).decode(&bytes).0.into_owned(),
            None => self.text(file, id::HTML),
        }
    }
}

/// The encoding that Windows calls `page`.
fn encoding_of(page: Option<u64>) -> &'static Encoding {
    let name = match page {
        Some(65001) => "utf-8".to_owned(),
        Some(932) => "shift_jis".to_owned(),
        Some(936 | 20936) => "gbk".to_owned(),
        Some(949 | 51949) => "euc-kr".to_owned(),
        Some(950) => "big5".to_owned(),
        Some(20866) => "koi8-r".to_owned(),
        Some(21866) => "koi8-u".to_owned(),
        Some(50220..=50222) => "iso-2022-jp".to_owned(),
        Some(20932 | 51932) => "euc-jp".to_owned(),
        Some(54936) => "gb18030".to_owned(),
        Some(page @ (874 | 1250..=1258)) => format!("windows-{page}"),
        Some(page @ 28591..=28606) => format!("iso-8859-{}", page - 28590),
        _ => String::new(),
    };
    Encoding::for_label(name.as_bytes()).unwrap_or(encoding_rs::WINDOWS_1252)
}

/// What is in the stream at `path`. None where there is none, or it can't be read.
fn bytes_of<F: Read + Seek>(file: &mut CompoundFile<F>, path: &Path) -> Option<Vec<u8>> {
    if !file.is_stream(path) {
        return None;
    }
    let mut bytes = Vec::new();
    file.open_stream(path)
        .ok()?
        .take(LONGEST)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}
