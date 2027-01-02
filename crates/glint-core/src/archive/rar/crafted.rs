//! Archives that no RAR would make, or none that is still to be had: made here byte by byte, or by an old one's rules.

use super::super::copies::Purpose;
use super::super::tests::copy;
use super::reader::tests::next_volume;
use super::*;
use glint_win::security::secret::Secret;

/// A number as RAR 5 writes it: seven bits to a byte, the lowest first.
fn number(mut value: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    while value > 0x7f {
        bytes.push(0x80 | u8::try_from(value & 0x7f).unwrap());
        value >>= 7;
    }
    bytes.push(u8::try_from(value).unwrap());
    bytes
}

/// A block of the kind `kind` with `flags` of its own beside those that say what it has.
fn block(kind: u64, flags: u64, body: &[u8], extra: &[u8], data: &[u8]) -> Vec<u8> {
    let has = |what: &[u8], flag: u64| if what.is_empty() { 0 } else { flag };
    let mut header = number(kind);
    header.extend(number(flags | has(extra, 1) | has(data, 2)));
    if !extra.is_empty() {
        header.extend(number(extra.len() as u64));
    }
    if !data.is_empty() {
        header.extend(number(data.len() as u64));
    }
    header.extend(body);
    header.extend(extra);
    let mut whole = number(header.len() as u64);
    whole.extend(header);
    let mut block = crc32fast::hash(&whole).to_le_bytes().to_vec();
    block.extend(whole);
    block.extend(data);
    block
}

/// A stored file of a RAR 5 archive.
struct File<'a> {
    name: &'a str,
    data: &'a [u8],
    /// The block's own flags: 8 for one that goes on from the volume before, 16 for one that goes on in the next.
    flags: u64,
    extra: Vec<u8>,
    attributes: u64,
    /// How it is packed: 0 for not at all.
    method: u64,
}

impl<'a> File<'a> {
    fn new(name: &'a str, data: &'a [u8]) -> Self {
        File {
            name,
            data,
            flags: 0,
            extra: Vec::new(),
            attributes: 0x20,
            method: 0,
        }
    }

    fn block(&self) -> Vec<u8> {
        // It has a checksum.
        let mut body = number(4);
        body.extend(number(self.data.len() as u64));
        body.extend(number(self.attributes));
        body.extend(crc32fast::hash(self.data).to_le_bytes());
        body.extend(number(self.method));
        // Made on Windows.
        body.extend(number(0));
        body.extend(number(self.name.len() as u64));
        body.extend(self.name.as_bytes());
        block(2, self.flags, &body, &self.extra, self.data)
    }
}

/// A record in the extra part of a file's header.
fn record(kind: u64, body: &[u8]) -> Vec<u8> {
    let mut inside = number(kind);
    inside.extend(body);
    let mut record = number(inside.len() as u64);
    record.extend(inside);
    record
}

/// A record with where a link of this kind points.
fn link(kind: u64, target: &str) -> Vec<u8> {
    let mut body = number(kind);
    body.extend(number(0));
    body.extend(number(target.len() as u64));
    body.extend(target.as_bytes());
    record(5, &body)
}

/// A record with when the file was changed, in Windows' time.
fn changed(filetime: u64) -> Vec<u8> {
    let mut body = number(2);
    body.extend(filetime.to_le_bytes());
    record(3, &body)
}

/// A folder for one test, gone when it is dropped.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("glint-rar-crafted-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    /// An archive of `files`.
    fn archive(&self, files: &[File]) -> PathBuf {
        let mut bytes = b"Rar!\x1a\x07\x01\x00".to_vec();
        bytes.extend(block(1, 0, &number(0), &[], &[]));
        for file in files {
            bytes.extend(file.block());
        }
        bytes.extend(block(5, 0, &number(0), &[], &[]));
        let path = self.0.join("crafted.rar");
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn kept(password: &str) -> Arc<Kept> {
    Arc::new(Kept::new(Secret::new(password).unwrap(), String::new()))
}

/// What reading a file gives: its bytes, or why it can't be read.
type Read1 = (String, Result<Vec<u8>, String>);

/// Every file of the archive at `path`, read in one pass.
fn read_all(path: &Path, password: Option<&str>) -> Vec<Read1> {
    let password = password.map(kept);
    let (source, items) = open(path, 1000, password.as_ref()).unwrap();
    let files: Vec<usize> = (0..items.len()).filter(|&n| !items[n].dir).collect();
    let mut read: Vec<(usize, Result<Vec<u8>, String>)> = Vec::new();
    let failed = source.read_each(
        &files,
        &mut |item, from| {
            let mut bytes = Vec::new();
            let done = from.read_to_end(&mut bytes);
            read.push((item, done.map(|_| bytes).map_err(|why| why.to_string())));
            true
        },
        &mut |_| true,
    );
    read.extend(failed.into_iter().map(|(item, why)| (item, Err(why.to_string()))));
    read.sort_by_key(|(item, _)| *item);
    read.into_iter()
        .map(|(item, what)| (items[item].path.clone(), what))
        .collect()
}

fn whole(name: &str, data: &[u8]) -> Read1 {
    (name.into(), Ok(data.to_vec()))
}

/// Whether `read` is the file `name`, which failed with something that says `why`.
fn failed(read: &Read1, name: &str, why: &str) -> bool {
    read.0 == name && read.1.as_ref().is_err_and(|error| error.contains(why))
}

#[test]
fn a_link_that_cannot_be_read_does_not_take_the_files_after_it_along() {
    let folder = Folder::new("links");
    let mut nowhere = File::new("nowhere", b"");
    nowhere.extra = link(1, "");
    let mut odd = File::new("odd", b"");
    odd.extra = link(9, "a.txt");
    let files = [File::new("a.txt", b"a"), nowhere, odd, File::new("b.txt", b"bb")];
    let read = read_all(&folder.archive(&files), None);
    assert_eq!(read.first(), Some(&whole("a.txt", b"a")), "{read:?}");
    assert!(read[1..3].iter().all(|(_, what)| what.is_ok() || what.is_err()));
    assert!(failed(&read[2], "odd", "link"), "{read:?}");
    assert_eq!(read.last(), Some(&whole("b.txt", b"bb")), "{read:?}");
}

#[test]
fn a_file_whose_next_part_is_another_file_fails_alone() {
    let folder = Folder::new("torn");
    let torn = |name| File {
        flags: 16,
        ..File::new(name, b"part")
    };
    let files = [
        File::new("zero", b"before"),
        torn("one"),
        torn("two"),
        File::new("three", b"whole"),
        torn("four"),
    ];
    let read = read_all(&folder.archive(&files), None);
    assert_eq!(read.len(), 5);
    assert_eq!(read[0], whole("zero", b"before"));
    for (read, name) in read[1..].iter().zip(["one", "two"]) {
        assert!(failed(read, name, "goes on"), "{read:?}");
    }
    assert_eq!(read[3], whole("three", b"whole"));
    assert!(read[4].1.is_err(), "it goes on in a volume that isn't there");
}

#[test]
fn a_date_after_all_dates_is_no_reason_to_fail() {
    let folder = Folder::new("dates");
    let mut late = File::new("late.txt", b"late");
    late.extra = changed(u64::MAX);
    let mut known = File::new("known.txt", b"known");
    // 2020-01-01, 00:00 UTC.
    known.extra = changed(132_223_104_000_000_000);
    known.attributes = 0x21;
    let path = folder.archive(&[late, known]);
    let (_, items) = open(&path, 10, None).unwrap();
    assert!(items[0].modified <= 253_402_300_799_999, "{}", items[0].modified);
    assert_eq!((items[1].modified, items[1].attrs), (1_577_836_800_000, 0x21));
    let inside = path.join("late.txt");
    let copied = copy(inside.to_str().unwrap(), Purpose::Preview).unwrap();
    assert_eq!(std::fs::read(copied).unwrap(), b"late");
}

#[test]
fn a_name_cannot_bring_separators_of_windows() {
    let folder = Folder::new("names");
    let path = folder.archive(&[File::new("a\\b/c.txt", b"x")]);
    let (_, items) = open(&path, 10, None).unwrap();
    assert_eq!(items[0].path, "a_b\\c.txt");
}

/// Another reader took such names for unsafe ones, and left the files out.
#[test]
fn names_in_any_script_are_read() {
    let folder = Folder::new("scripts");
    let names = ["\u{4e2d}\u{6587}.txt", "\u{4e2d}\u{6587}/inside.txt", "gr\u{fc}n.txt"];
    let read = read_all(&folder.archive(&names.map(|name| File::new(name, b"x"))), None);
    assert_eq!(read, names.map(|name| whole(&name.replace('/', "\\"), b"x")));
}

#[test]
fn a_dictionary_larger_than_any_read_is_said_to_be_that() {
    let folder = Folder::new("dictionary");
    let mut large = File::new("large.bin", b"no such data");
    // The newer method, at its fastest, with 8 GB.
    large.method = 1 | (1 << 7) | (16 << 10);
    let read = read_all(&folder.archive(&[large, File::new("b.txt", b"b")]), None);
    assert!(failed(&read[0], "large.bin", "RAR (8 GB)"), "{read:?}");
    assert_eq!(read[1], whole("b.txt", b"b"));
}

#[test]
fn a_damaged_archive_lists_what_it_still_holds() {
    let folder = Folder::new("damaged");
    let files = ["one", "two", "three"].map(|name| File::new(name, b"data"));
    let path = folder.archive(&files);
    let mut bytes = std::fs::read(&path).unwrap();
    let at = bytes.windows(3).position(|name| name == b"two").unwrap();
    bytes[at] = b'x';
    std::fs::write(&path, bytes).unwrap();
    let read = read_all(&path, None);
    assert_eq!(read.first(), Some(&whole("one", b"data")), "{read:?}");
    assert_eq!(read.last(), Some(&whole("three", b"data")), "{read:?}");
}

/// Two volumes with a password, of which `sub\big.bin` is in both.
#[test]
fn a_locked_set_reads_whole_and_without_its_first_volume() {
    let folder = Folder::new("locked");
    let names = ["set.part1.rar", "set.part2.rar"].map(|name| folder.0.join(name));
    std::fs::write(&names[0], include_bytes!("../fixtures/rar5-locked-volumes.part1.rar")).unwrap();
    std::fs::write(&names[1], include_bytes!("../fixtures/rar5-locked-volumes.part2.rar")).unwrap();
    let read = read_all(&names[0], Some("password"));
    assert!(read.iter().all(|(_, what)| what.is_ok()), "{read:?}");
    let big = read.iter().find(|(name, _)| name == "sub\\big.bin").unwrap();
    assert_eq!(big.1.as_ref().unwrap().len(), 4000);

    std::fs::remove_file(&names[0]).unwrap();
    let read = read_all(&names[1], Some("password"));
    assert!(
        failed(&read[0], "sub\\big.bin", "in the volume before this one"),
        "{read:?}"
    );
    assert_eq!(
        read[1..],
        [whole("z1.txt", b"one after\n"), whole("z2.txt", b"another\n")]
    );
    // The one that a password can't open doesn't ask for it.
    let (source, _) = open(&names[1], 10, None).unwrap();
    assert!(!source.problem(0).unwrap().wants_password());
    assert!(source.problem(1).unwrap().wants_password());
}

#[test]
fn the_volumes_of_a_set_end_where_their_names_do() {
    let next = |first: &str, read: usize| next_volume(Path::new(first), read);
    assert_eq!(next("C:\\x.rar", 1), Some("C:\\x.r00".into()));
    assert_eq!(next("C:\\x.rar", 900), Some("C:\\x.z99".into()));
    assert_eq!(next("C:\\x.rar", 901), None);
    let odd = |ending: &str| Path::new("C:\\").join(crate::testing::name_with("set", 0xD800, ending));
    assert_eq!(next_volume(&odd(".part1.rar"), 1), Some(odd(".part2.rar")));
    assert_eq!(next_volume(&odd(".rar"), 2), Some(odd(".r01")));
}

/// Before RAR 3, a password was in the code page of Windows, or in that of DOS.
#[test]
fn an_old_archive_opens_with_a_password_beyond_ascii() {
    use glint_win::locale::{ansi_code_page, in_code_page, oem_code_page};
    let folder = Folder::new("old");
    let password = "schl\u{fc}ssel";
    // Packed on DOS, and on Windows.
    for (host, page) in [(0, oem_code_page()), (2, ansi_code_page())] {
        let mut old = rars::builder::Builder::new(rars::ArchiveVersion::Rar20).password(in_code_page(password, page));
        old.add_bytes(b"old.txt".to_vec(), b"long ago".to_vec(), None, None)
            .unwrap();
        let mut bytes = old.to_bytes().unwrap();
        // The writer only knows DOS. The file's header is the last one but for the end's: it says where it is by its kind,
        // its size and its checksum.
        let at = (0..bytes.len() - 32)
            .find(|&at| {
                let size = usize::from(u16::from_le_bytes([bytes[at + 5], bytes[at + 6]]));
                bytes[at + 2] == 0x74
                    && bytes
                        .get(at + 2..at + size)
                        .is_some_and(|header| bytes[at..at + 2] == sum(header))
            })
            .unwrap();
        let size = usize::from(u16::from_le_bytes([bytes[at + 5], bytes[at + 6]]));
        bytes[at + 15] = host;
        let sum = sum(&bytes[at + 2..at + size]);
        bytes[at..at + 2].copy_from_slice(&sum);
        let path = folder.0.join("old.rar");
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(
            read_all(&path, Some(password)),
            [whole("old.txt", b"long ago")],
            "{host}"
        );
        assert!(read_all(&path, Some("schluessel"))[0].1.is_err());
    }
}

/// The checksum of an old header.
fn sum(header: &[u8]) -> [u8; 2] {
    let [low, high, ..] = crc32fast::hash(header).to_le_bytes();
    [low, high]
}

/// An archive whose end is missing, as after a download that broke off, says so: what is taken for whole can be deleted.
fn cut_off(test: &str, at: impl Fn(&[u8]) -> usize) {
    let folder = Folder::new(test);
    let data = b"data of a file, and more of it";
    let files = ["one", "two", "three"].map(|name| File::new(name, data));
    let path = folder.archive(&files);
    let bytes = std::fs::read(&path).unwrap();
    std::fs::write(&path, &bytes[..at(&bytes)]).unwrap();
    let made = crate::archive::staging::extract_beside(
        path.to_str().unwrap(),
        &std::sync::atomic::AtomicBool::new(false),
        &crate::host::ipc::Channel::new(|_| Ok(())),
    );
    if let Ok(made) = made {
        let out: Vec<_> = std::fs::read_dir(&made.folder)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name())
            .collect();
        assert!(!made.skipped.is_empty(), "only {out:?} came out, and nothing is said");
    }
}

fn place_of(bytes: &[u8], name: &[u8]) -> usize {
    bytes.windows(name.len()).position(|found| found == name).unwrap()
}

#[test]
fn an_archive_cut_in_a_header_isnt_whole() {
    cut_off("cut-header", |bytes| place_of(bytes, b"two"));
}

#[test]
fn an_archive_cut_in_a_files_data_isnt_whole() {
    cut_off("cut-data", |bytes| place_of(bytes, b"two") + 10);
}

#[test]
fn an_archive_cut_between_two_files_isnt_whole() {
    cut_off("cut-between", |bytes| place_of(bytes, b"two") + 3 + 30);
}
