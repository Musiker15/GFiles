//! Changes to archives of every kind: what is in them after, and that a change that fails leaves them as they were.

use super::super::compress::testing::{mark, pack};
use super::super::extract::testing::Scratch;
use super::super::unlock::unlock;
use super::*;
use crate::archive::Error as ArchiveError;
use crate::archive::codec::Codec;
use crate::archive::tar::testing::{header, tar_of};
use glint_model::archives::CompressFormat;
use glint_model::marks::lines::read_beside;
use std::io::{Read as _, Write as _};

/// Every format that can be changed, by the ending of its name.
const FORMATS: [&str; 8] = ["zip", "7z", "tar", "tar.gz", "tar.xz", "tar.bz2", "tar.zst", "tar.lz4"];

/// Makes `change` to `archive`, with no Cancel and no progress.
///
/// # Errors
///
/// As [`super::change`].
fn make(archive: &Path, change: &Change) -> Result<Changed, ArchiveError> {
    super::change(archive, change, &AtomicBool::new(false), &|_, _| {})
}

fn put(paths: &[PathBuf], folder: &str, taken: Taken) -> Change {
    Change::Put {
        paths: paths.to_vec(),
        folder: folder.into(),
        taken,
    }
}

fn delete(paths: &[&str]) -> Change {
    Change::Delete(paths.iter().map(ToString::to_string).collect())
}

fn rename(path: &str, name: &str) -> Change {
    Change::Rename {
        path: path.into(),
        name: name.into(),
    }
}

/// What is in `archive` by its paths: the text of a file, and None for a folder.
fn read(archive: &Path) -> BTreeMap<String, Option<String>> {
    let opened = open(archive, &AtomicBool::new(false)).unwrap();
    let files: Vec<usize> = (0..opened.entries.len()).filter(|&i| !opened.entries[i].dir).collect();
    let mut texts = HashMap::new();
    let unread = opened.source.read_each(
        archive,
        &files,
        &mut |i, reader| {
            let mut text = String::new();
            reader.read_to_string(&mut text).unwrap();
            texts.insert(i, text);
            true
        },
        &mut |_| true,
    );
    assert_eq!(unread.len(), 0, "{unread:?}");
    let named = opened.entries.iter().enumerate();
    named
        .map(|(i, entry)| (joined(&clean_path(&entry.path)), texts.remove(&i)))
        .collect()
}

/// `read`'s answer, as a test writes it: a folder ends with "/", and a file has its text after "=".
fn listed(archive: &Path) -> Vec<String> {
    read(archive)
        .into_iter()
        .map(|(path, text)| text.map_or_else(|| format!("{path}/"), |text| format!("{path}={text}")))
        .collect()
}

/// A folder with "a.txt", "docs/b.txt", "docs/deep/c.txt" and "docs/größe.txt", each with its name in it.
fn sources(dir: &Path) -> Vec<PathBuf> {
    let from = dir.join("from");
    fs::create_dir_all(from.join("docs").join("deep")).unwrap();
    for name in ["a.txt", "docs/b.txt", "docs/deep/c.txt", "docs/größe.txt"] {
        fs::write(from.join(name), name).unwrap();
    }
    vec![from.join("a.txt"), from.join("docs")]
}

/// An archive of [`sources`] in each of [`FORMATS`].
fn archives(dir: &Path) -> Vec<PathBuf> {
    let from = sources(dir);
    let tar = dir.join("plain.tar.gz");
    let none = AtomicBool::new(false);
    pack(&from, &tar, CompressFormat::TarGz, None, &none, &|_, _| {}).unwrap();
    let mut plain = Vec::new();
    Codec::Gz
        .decoder(std::io::BufReader::new(File::open(&tar).unwrap()))
        .read_to_end(&mut plain)
        .unwrap();
    fs::remove_file(&tar).unwrap();
    let made = FORMATS.map(|format| {
        let path = dir.join(format!("bundle.{format}"));
        match format {
            "zip" => pack(&from, &path, CompressFormat::Zip, None, &none, &|_, _| {})
                .map(|_| ())
                .unwrap(),
            "7z" => pack(&from, &path, CompressFormat::SevenZ, None, &none, &|_, _| {})
                .map(|_| ())
                .unwrap(),
            _ => fs::write(&path, compressed(format, &plain)).unwrap(),
        }
        path
    });
    made.to_vec()
}

/// `plain` compressed as a file with the ending `format` is.
fn compressed(format: &str, plain: &[u8]) -> Vec<u8> {
    match format {
        "tar" => plain.to_vec(),
        "tar.gz" => {
            let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            gz.write_all(plain).unwrap();
            gz.finish().unwrap()
        }
        "tar.xz" => {
            let mut xz = lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::with_preset(1)).unwrap();
            xz.write_all(plain).unwrap();
            xz.finish().unwrap()
        }
        "tar.bz2" => {
            let mut bz2 = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::fast());
            bz2.write_all(plain).unwrap();
            bz2.finish().unwrap()
        }
        "tar.zst" => ruzstd::encoding::compress_to_vec(plain, ruzstd::encoding::CompressionLevel::Fastest),
        "tar.lz4" => {
            let mut lz4 = lz4_flex::frame::FrameEncoder::new(Vec::new());
            lz4.write_all(plain).unwrap();
            lz4.finish().unwrap()
        }
        _ => panic!("no such format: {format}"),
    }
}

/// How many files are in `dir`, for one left behind to be seen.
fn count(dir: &Path) -> usize {
    fs::read_dir(dir).unwrap().count()
}

#[test]
fn files_and_folders_are_deleted_renamed_and_made_in_every_format() {
    let dir = Scratch::new("change-all");
    for archive in archives(&dir) {
        let before = count(&dir);
        let format = |archive: &Path| open(archive, &AtomicBool::new(false)).unwrap().format;
        let was = format(&archive);
        make(&archive, &delete(&["a.txt", "DOCS\\deep"])).unwrap();
        assert_eq!(
            listed(&archive),
            ["docs/", "docs/b.txt=docs/b.txt", "docs/größe.txt=docs/größe.txt"],
            "{archive:?}"
        );
        let renamed = make(&archive, &rename("docs", "Bücher")).unwrap();
        assert_eq!(renamed.made, ["Bücher"]);
        let renamed = make(&archive, &rename("Bücher\\größe.txt", "size.txt")).unwrap();
        assert_eq!(renamed.made, ["Bücher\\size.txt"]);
        let folder = |name: &str| Change::NewFolder {
            folder: "Bücher".into(),
            name: name.into(),
        };
        assert_eq!(make(&archive, &folder("New")).unwrap().made, ["Bücher\\New"]);
        assert_eq!(make(&archive, &folder("new")).unwrap().made, ["Bücher\\new (2)"]);
        assert_eq!(
            listed(&archive),
            [
                "Bücher/",
                "Bücher/New/",
                "Bücher/b.txt=docs/b.txt",
                "Bücher/new (2)/",
                "Bücher/size.txt=docs/größe.txt"
            ],
            "{archive:?}"
        );
        assert_eq!(format(&archive), was, "compressed as it was");
        assert_eq!(count(&dir), before, "nothing is left beside {archive:?}");
    }
}

#[test]
fn files_go_into_a_folder_of_every_format_by_what_is_said_of_taken_names() {
    let dir = Scratch::new("change-put");
    let archives = archives(&dir);
    let new = dir.join("new");
    fs::create_dir_all(new.join("deep")).unwrap();
    fs::write(new.join("b.txt"), "new b").unwrap();
    fs::write(new.join("deep").join("c.txt"), "new c").unwrap();
    fs::write(new.join("deep").join("d.txt"), "new d").unwrap();
    let paths = [new.join("b.txt"), new.join("deep")];
    for archive in archives {
        assert_eq!(
            taken_names(&archive, "docs", &paths).unwrap(),
            ["docs\\b.txt", "docs\\deep\\c.txt"],
            "{archive:?}"
        );
        make(&archive, &put(&paths, "docs", Taken::Skip)).unwrap();
        let all = read(&archive);
        assert_eq!(all["docs/b.txt"].as_deref(), Some("docs/b.txt"), "skipped");
        assert_eq!(all["docs/deep/d.txt"].as_deref(), Some("new d"), "what is free goes in");
        assert_eq!(all.len(), 7);

        make(&archive, &put(&paths, "docs", Taken::Replace)).unwrap();
        let all = read(&archive);
        assert_eq!(all["docs/b.txt"].as_deref(), Some("new b"));
        assert_eq!(all["docs/deep/c.txt"].as_deref(), Some("new c"));
        assert_eq!(
            all["docs/größe.txt"].as_deref(),
            Some("docs/größe.txt"),
            "the rest stays"
        );
        assert_eq!(all.len(), 7, "folders are merged");

        let both = make(&archive, &put(&paths, "docs", Taken::KeepBoth)).unwrap();
        assert_eq!(both.made, ["docs\\b (2).txt", "docs\\deep (2)"]);
        let all = read(&archive);
        assert_eq!(all["docs/deep (2)/c.txt"].as_deref(), Some("new c"));
        assert_eq!(all.len(), 11);
    }
    assert_eq!(
        fs::read_to_string(new.join("b.txt")).unwrap(),
        "new b",
        "the originals stay"
    );
}

#[test]
fn only_a_newer_file_replaces_an_older_one() {
    let dir = Scratch::new("change-newer");
    let archives = archives(&dir);
    let file = dir.join("a.txt");
    let set = |seconds: i64| {
        fs::write(&file, "other").unwrap();
        let now = SystemTime::now();
        let ago = std::time::Duration::from_secs(seconds.unsigned_abs());
        let at = if seconds < 0 { now - ago } else { now + ago };
        File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(at)
            .unwrap();
    };
    for archive in archives {
        set(-3600);
        make(&archive, &put(std::slice::from_ref(&file), "", Taken::ReplaceOlder)).unwrap();
        assert_eq!(
            read(&archive)["a.txt"].as_deref(),
            Some("a.txt"),
            "{archive:?}: the older stays out"
        );
        set(3600);
        make(&archive, &put(std::slice::from_ref(&file), "", Taken::ReplaceOlder)).unwrap();
        assert_eq!(
            read(&archive)["a.txt"].as_deref(),
            Some("other"),
            "{archive:?}: the newer goes in"
        );
    }
}

#[test]
fn a_file_never_takes_a_folders_place_nor_a_folder_a_files() {
    let dir = Scratch::new("change-kinds");
    let archives = archives(&dir);
    let new = dir.join("new");
    fs::create_dir_all(new.join("a.txt").join("in")).unwrap();
    fs::write(new.join("a.txt").join("in").join("x"), "x").unwrap();
    fs::write(new.join("docs"), "a file").unwrap();
    fs::write(new.join("free"), "free").unwrap();
    let paths = ["a.txt", "docs", "free"].map(|name| new.join(name));
    for archive in archives {
        let changed = make(&archive, &put(&paths, "", Taken::Replace)).unwrap();
        let left: Vec<&str> = changed.skipped.iter().map(|left| left.path.as_str()).collect();
        assert_eq!(left, [into_text(&paths[0]), into_text(&paths[1])], "{archive:?}");
        let all = read(&archive);
        assert_eq!(all["a.txt"].as_deref(), Some("a.txt"));
        assert_eq!(all["docs"], None);
        assert_eq!(all["free"].as_deref(), Some("free"));
        assert_eq!(all.len(), 7);
    }
}

#[test]
fn two_new_files_of_one_name_both_go_in() {
    let dir = Scratch::new("change-twins");
    for name in ["one", "two"] {
        fs::create_dir(dir.join(name)).unwrap();
        fs::write(dir.join(name).join("x.txt"), name).unwrap();
    }
    let paths = [dir.join("one").join("x.txt"), dir.join("two").join("x.txt")];
    for archive in archives(&dir) {
        make(&archive, &put(&paths, "docs", Taken::Replace)).unwrap();
        let all = read(&archive);
        assert_eq!(all["docs/x.txt"].as_deref(), Some("one"), "{archive:?}");
        assert_eq!(all["docs/x (2).txt"].as_deref(), Some("two"), "{archive:?}");
    }
}

#[test]
fn a_name_that_is_taken_or_that_windows_refuses_is_no_new_name() {
    let dir = Scratch::new("change-names");
    for archive in archives(&dir) {
        let before = fs::read(&archive).unwrap();
        for bad in ["", "x/y", "x\\y", "nul", "what?", "dot.", ".."] {
            let result = make(&archive, &rename("a.txt", bad));
            assert!(
                matches!(result, Err(ArchiveError::Add(Error::BadName))),
                "{bad}: {result:?}"
            );
        }
        let taken = make(&archive, &rename("a.txt", "DOCS"));
        assert!(
            matches!(taken, Err(ArchiveError::Add(Error::NameTaken(_)))),
            "{taken:?}"
        );
        for gone in [rename("b.txt", "c.txt"), delete(&["a.txt", "gone"]), delete(&[""])] {
            let result = make(&archive, &gone);
            assert!(
                matches!(result, Err(ArchiveError::Failure(Failure::NotFound))),
                "{gone:?}: {result:?}"
            );
        }
        assert_eq!(fs::read(&archive).unwrap(), before, "{archive:?}");
        // Only the case of the letters is new.
        make(&archive, &rename("a.txt", "A.TXT")).unwrap();
        assert_eq!(read(&archive)["A.TXT"].as_deref(), Some("a.txt"));
    }
}

/// A zip from another program can have files in a folder that has no entry of its own.
#[test]
fn a_folder_that_was_there_only_through_its_files_stays_when_they_go() {
    let dir = Scratch::new("change-implied");
    let zip = dir.join("bundle.zip");
    let mut writer = zip::ZipWriter::new(File::create(&zip).unwrap());
    for name in ["a/b/one.txt", "a/b/two.txt", "z.txt"] {
        writer
            .start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(name.as_bytes()).unwrap();
    }
    writer.finish().unwrap();
    make(&zip, &delete(&["a\\b\\one.txt"])).unwrap();
    assert_eq!(listed(&zip), ["a/b/two.txt=a/b/two.txt", "z.txt=z.txt"]);
    make(&zip, &delete(&["a\\b\\two.txt"])).unwrap();
    assert_eq!(listed(&zip), ["a/b/", "z.txt=z.txt"]);
    make(&zip, &delete(&["a\\b", "z.txt"])).unwrap();
    assert_eq!(listed(&zip), ["a/"]);
    make(&zip, &delete(&["a"])).unwrap();
    assert_eq!(listed(&zip), [""; 0], "an empty archive is one still");
}

#[test]
fn a_change_behind_a_password_stays_behind_it() {
    let dir = Scratch::new("change-password");
    let from = sources(&dir);
    let new = dir.join("new.txt");
    fs::write(&new, "new").unwrap();
    for (name, format, hidden) in [
        ("bundle.zip", CompressFormat::Zip, false),
        ("bundle.7z", CompressFormat::SevenZ, true),
    ] {
        let archive = dir.join(name);
        let none = AtomicBool::new(false);
        pack(&from, &archive, format, Some("secret"), &none, &|_, _| {}).unwrap();
        let before = fs::read(&archive).unwrap();
        // The password isn't known yet.
        let result = make(&archive, &put(std::slice::from_ref(&new), "docs", Taken::Replace));
        assert!(
            matches!(result, Err(ArchiveError::Failure(Failure::EncryptedList(_)))),
            "{name}: {result:?}"
        );
        assert_eq!(fs::read(&archive).unwrap(), before);
        let at = if hidden {
            into_text(&archive)
        } else {
            format!("{}\\a.txt", into_text(&archive))
        };
        unlock(&at, "secret").unwrap();
        make(&archive, &put(std::slice::from_ref(&new), "docs", Taken::Replace)).unwrap();
        make(&archive, &delete(&["docs\\b.txt"])).unwrap();
        make(&archive, &rename("docs", "papers")).unwrap();
        assert_eq!(
            listed(&archive),
            [
                "a.txt=a.txt",
                "papers/",
                "papers/deep/",
                "papers/deep/c.txt=docs/deep/c.txt",
                "papers/größe.txt=docs/größe.txt",
                "papers/new.txt=new"
            ],
            "{name}"
        );
        let format = if hidden { Format::SevenZ } else { Format::Zip };
        match Source::open(&archive, format, &Scan::new(0), None) {
            Ok((source, entries, _)) => {
                assert!(!hidden, "{name} tells its names");
                for (i, entry) in entries.iter().enumerate().filter(|(_, entry)| !entry.dir) {
                    assert!(source.encrypted(i), "{} can be read by anyone", entry.path);
                }
            }
            Err(failure) => assert!(hidden, "{name}: {failure:?}"),
        }
    }
}

/// Files in one block behind a password, whose names anyone can read, as 7-Zip packs them.
#[test]
fn a_file_goes_out_of_a_locked_block_and_the_rest_stays_locked() {
    let dir = Scratch::new("change-locked-block");
    let archive = dir.join("bundle.7z");
    let mut seven = sevenz_rust2::ArchiveWriter::new(File::create(&archive).unwrap()).unwrap();
    seven.set_encrypt_header(false);
    seven.set_content_methods(vec![
        sevenz_rust2::encoder_options::AesEncoderOptions::new("secret".into()).into(),
        sevenz_rust2::encoder_options::Lzma2Options::from_level(1).into(),
    ]);
    let (entries, readers) = ["a.txt", "docs/b.txt", "docs/c.txt"]
        .map(|name| {
            let reader = sevenz_rust2::SourceReader::new(name.as_bytes());
            (sevenz_rust2::ArchiveEntry::new_file(name), reader)
        })
        .into_iter()
        .unzip();
    seven.push_archive_entries(entries, readers).unwrap();
    seven.finish().unwrap();
    unlock(&format!("{}\\a.txt", into_text(&archive)), "secret").unwrap();
    make(&archive, &delete(&["docs\\b.txt"])).unwrap();
    assert_eq!(listed(&archive), ["a.txt=a.txt", "docs/c.txt=docs/c.txt"]);
    assert_eq!(open_to_all(&archive), Vec::<String>::new());
}

/// The files with something in them that `archive` gives out without a password.
fn open_to_all(archive: &Path) -> Vec<String> {
    let format = Format::claimed(&into_text(archive)).unwrap().0;
    let (source, entries, _) = Source::open(archive, format, &Scan::new(0), None).unwrap();
    let files = entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| !entry.dir && entry.size > 0);
    files
        .filter(|(i, _)| !source.encrypted(*i))
        .map(|(_, entry)| entry.path.clone())
        .collect()
}

/// Nothing in an empty archive says that it had a password, and the marks of a file tell what it is about.
#[test]
fn a_locked_archive_that_was_emptied_locks_what_comes_next_and_its_marks() {
    let dir = Scratch::new("change-emptied");
    let new = dir.join("new.txt");
    fs::write(&new, "new").unwrap();
    mark(&new, Some("Red"), &["private"], None);
    for format in [CompressFormat::Zip, CompressFormat::SevenZ] {
        let archive = dir.join(format!("bundle.{}", format.ext()));
        let old = dir.join("old.txt");
        fs::write(&old, "old").unwrap();
        let none = AtomicBool::new(false);
        pack(&[old], &archive, format, Some("secret"), &none, &|_, _| {}).unwrap();
        // The names of a 7z are hidden, and stay so.
        for at in [into_text(&archive), format!("{}\\old.txt", into_text(&archive))] {
            let _ = unlock(&at, "secret");
        }
        make(&archive, &delete(&["old.txt"])).unwrap();
        make(&archive, &put(std::slice::from_ref(&new), "", Taken::NotAsked)).unwrap();
        assert_eq!(read(&archive).len(), 2, "the file and its marks");
        if format == CompressFormat::Zip {
            assert_eq!(open_to_all(&archive), Vec::<String>::new());
        } else {
            let result = Source::open(&archive, Format::SevenZ, &Scan::new(0), None);
            assert!(matches!(result, Err(Failure::EncryptedList(_) | Failure::Encrypted)));
        }
    }
}

/// Each change writes the whole archive from what it read, so the later of two would take the other's back.
#[test]
fn of_two_changes_at_once_neither_is_lost() {
    let dir = Scratch::new("change-at-once");
    for round in 0..10 {
        let archive = dir.join(format!("bundle{round}.zip"));
        write(&archive, &[("a.txt", "a")]);
        let names: Vec<String> = (0..4).map(|n| format!("new{round}-{n}.txt")).collect();
        let start = std::sync::Barrier::new(names.len());
        std::thread::scope(|scope| {
            for name in &names {
                let new = dir.join(name);
                fs::write(&new, name).unwrap();
                let (start, archive) = (&start, &archive);
                scope.spawn(move || {
                    start.wait();
                    make(archive, &put(&[new], "", Taken::NotAsked)).unwrap();
                });
            }
        });
        let all = read(&archive);
        assert!(names.iter().all(|name| all.contains_key(name)), "{all:?}");
    }
}

#[test]
fn a_change_that_waits_for_another_can_be_cancelled() {
    let dir = Scratch::new("change-waits");
    let archive = dir.join("bundle.zip");
    write(&archive, &[("a.txt", "a")]);
    let _other = Turn::wait(&archive, &AtomicBool::new(false)).unwrap();
    let cancel = AtomicBool::new(false);
    let result = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| change(&archive, &delete(&["a.txt"]), &cancel, &|_, _| {}));
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!waiting.is_finished(), "it waits");
        cancel.store(true, Ordering::Relaxed);
        waiting.join().unwrap()
    });
    assert!(
        matches!(result, Err(ArchiveError::Compress(CompressError::Cancelled))),
        "{result:?}"
    );
}

/// Nobody was asked, as no file's name was taken: whether a folder of the name is there says nothing about that.
#[test]
fn a_folder_goes_into_the_one_of_its_name_when_nobody_had_to_be_asked() {
    let dir = Scratch::new("change-merge");
    let photos = dir.join("photos");
    fs::create_dir(&photos).unwrap();
    for (name, text) in [("p2.jpg", "new"), ("P3.jpg", "new")] {
        fs::write(photos.join(name), text).unwrap();
    }
    for archive in ["bundle.zip", "bundle.7z", "bundle.tar"].map(|name| dir.join(name)) {
        // One file came there after the look at the names.
        write(
            &archive,
            &[("photos/p1.jpg", "old"), ("photos/p3.jpg", "old"), ("file", "old")],
        );
        make(&archive, &put(std::slice::from_ref(&photos), "", Taken::NotAsked)).unwrap();
        let all = read(&archive);
        assert_eq!(all["photos/p2.jpg"].as_deref(), Some("new"), "{all:?}");
        assert_eq!(
            all["photos/p3.jpg"].as_deref(),
            Some("old"),
            "nothing is replaced unasked"
        );
        assert_eq!(all["photos/P3 (2).jpg"].as_deref(), Some("new"));
        assert!(!all.keys().any(|path| path.starts_with("photos (2)")), "{all:?}");
    }
}

#[test]
fn the_last_file_goes_out_of_every_format() {
    let dir = Scratch::new("change-last");
    let new = dir.join("new.txt");
    fs::write(&new, "new").unwrap();
    for archive in archives(&dir) {
        make(&archive, &delete(&["a.txt", "docs"])).unwrap();
        assert!(read(&archive).is_empty(), "{archive:?}");
        make(&archive, &put(std::slice::from_ref(&new), "", Taken::NotAsked)).unwrap();
        assert_eq!(listed(&archive), ["new.txt=new"], "{archive:?}");
    }
    // Zeros under another name are no tar.
    let zeros = dir.join("zeros.gz");
    fs::write(&zeros, compressed("tar.gz", &[0; 10240])).unwrap();
    assert!(matches!(
        super::super::stream::kind_of(&zeros, false),
        Some(super::super::stream::Kind::Single(Codec::Gz))
    ));
}

/// What packs LZMA and Implode in detail is said by two flags, without which other programs can't read the entry.
#[test]
fn a_zip_entry_keeps_the_flags_of_how_it_is_packed() {
    let dir = Scratch::new("change-flags");
    let archive = dir.join("bundle.zip");
    write(&archive, &[("a.txt", "a"), ("b.txt", "b"), ("c.txt", "c")]);
    let flags = |archive: &Path| -> Vec<(u16, u16)> {
        let bytes = fs::read(archive).unwrap();
        let at = |at: u64| {
            u16::from_le_bytes([
                bytes[usize::try_from(at).unwrap()],
                bytes[usize::try_from(at).unwrap() + 1],
            ])
        };
        let mut zip = zip::ZipArchive::new(File::open(archive).unwrap()).unwrap();
        (0..zip.len())
            .map(|i| {
                let entry = zip.by_index_raw(i).unwrap();
                (at(entry.header_start() + 6), at(entry.central_header_start() + 8))
            })
            .collect()
    };
    let mut bytes = fs::read(&archive).unwrap();
    let places: Vec<(u64, u64)> = {
        let mut zip = zip::ZipArchive::new(File::open(&archive).unwrap()).unwrap();
        (0..3)
            .map(|i| {
                let entry = zip.by_index_raw(i).unwrap();
                (entry.header_start(), entry.central_header_start())
            })
            .collect()
    };
    for (i, set) in [(1, 2), (2, 6)] {
        bytes[usize::try_from(places[i].0).unwrap() + 6] |= set;
        bytes[usize::try_from(places[i].1).unwrap() + 8] |= set;
    }
    fs::write(&archive, bytes).unwrap();
    make(&archive, &rename("c.txt", "größe.txt")).unwrap();
    // The last has a name in UTF-8, which has a flag of its own.
    assert_eq!(flags(&archive), [(0, 0), (2, 2), (0x806, 0x806)]);
    make(&archive, &delete(&["a.txt"])).unwrap();
    assert_eq!(flags(&archive), [(2, 2), (0x806, 0x806)]);
    assert_eq!(listed(&archive), ["b.txt=b", "größe.txt=c"]);
}

/// The window shows nothing of it, so nobody would know that it went.
#[test]
fn an_archive_with_something_before_or_behind_it_is_left_alone() {
    let dir = Scratch::new("change-more");
    let (zip, tar) = (dir.join("bundle.zip"), dir.join("bundle.tar"));
    write(&zip, &[("a.txt", "a"), ("b.txt", "b")]);
    write(&tar, &[("a.txt", "a"), ("b.txt", "b")]);
    let program = [b"MZ a program that unpacks it".as_slice(), &fs::read(&zip).unwrap()].concat();
    let two = [fs::read(&tar).unwrap(), fs::read(&tar).unwrap()].concat();
    let one_zip = fs::read(&zip).unwrap();
    // The end of a zip with nothing in it.
    let none = [b"PK\x05\x06".as_slice(), &[0; 18]].concat();
    for (archive, bytes) in [
        (dir.join("two.zip"), [one_zip.clone(), one_zip.clone()].concat()),
        (dir.join("behind.zip"), [&one_zip, b"more".as_slice()].concat()),
        (
            dir.join("entry.zip"),
            [b"PK\x03\x04 is no entry".as_slice(), &one_zip].concat(),
        ),
        (zip, program),
        (tar.clone(), two),
        (dir.join("two.tar.gz"), {
            let one = fs::read(&tar).unwrap();
            compressed("tar.gz", &[one.clone(), one].concat())
        }),
    ] {
        fs::write(&archive, &bytes).unwrap();
        let result = make(&archive, &delete(&["a.txt"]));
        assert!(
            matches!(result, Err(ArchiveError::Add(Error::MoreThanShown))),
            "{archive:?}: {result:?}"
        );
        assert_eq!(fs::read(&archive).unwrap(), bytes);
    }
    let new = dir.join("new.txt");
    fs::write(&new, "new").unwrap();
    let put = put(std::slice::from_ref(&new), "", Taken::NotAsked);
    let hidden = dir.join("hidden.zip");
    fs::write(&hidden, [one_zip.clone(), none.clone()].concat()).unwrap();
    let result = make(&hidden, &put);
    assert!(
        matches!(result, Err(ArchiveError::Add(Error::MoreThanShown))),
        "{result:?}"
    );
    // Nothing is lost of one that is empty, that was once in parts, or that has a comment.
    let commented = {
        let mut bytes = one_zip.clone();
        let at = bytes.len() - 2;
        bytes[at] = 7;
        [bytes, b"comment".to_vec()].concat()
    };
    for (name, bytes, files) in [
        ("empty.zip", none, 1),
        ("parts.zip", [b"PK\x07\x08".as_slice(), &one_zip].concat(), 3),
        ("temporary.zip", [b"PK00".as_slice(), &one_zip].concat(), 3),
        ("commented.zip", commented, 3),
    ] {
        let archive = dir.join(name);
        fs::write(&archive, bytes).unwrap();
        make(&archive, &put).unwrap();
        assert_eq!(read(&archive).len(), files, "{name}");
    }
}

/// A pipe isn't shown in the window, but it is in its folder.
#[test]
fn what_a_tar_has_that_isnt_shown_goes_and_moves_with_its_folder() {
    let dir = Scratch::new("change-fifo");
    let archive = dir.join("bundle.tar");
    let whole = tar_of(&[
        (&header("run/a.txt", b'0', 1, ""), b"a"),
        (&header("run/pipe", b'6', 0, ""), b""),
        (&header("dev/null", b'3', 0, ""), b""),
        (&header("dev/b.txt", b'0', 1, ""), b"b"),
        (&header("c.txt", b'0', 1, ""), b"c"),
    ]);
    fs::write(&archive, whole).unwrap();
    make(&archive, &rename("run", "ran")).unwrap();
    make(&archive, &delete(&["dev"])).unwrap();
    let mut tar = ::tar::Archive::new(File::open(&archive).unwrap());
    let names: Vec<String> = tar
        .entries()
        .unwrap()
        .map(|entry| into_text(&*entry.unwrap().path().unwrap()))
        .collect();
    assert_eq!(names, ["ran/a.txt", "ran/pipe", "c.txt"]);
}

/// What an extended header says besides the name stays, and so does what one says for all that follows.
#[test]
fn a_tar_keeps_what_its_extended_headers_say() {
    let dir = Scratch::new("change-pax");
    let archive = dir.join("bundle.tar");
    let line = |text: &str| -> Vec<u8> {
        let len = (text.len() + 2..text.len() + 9)
            .find(|len| len.to_string().len() + 1 + text.len() + 1 == *len)
            .unwrap();
        format!("{len} {text}\n").into_bytes()
    };
    let all = line("comment=for all");
    let one = [line("path=long name.txt"), line("SCHILY.xattr.user.note=mine")].concat();
    let mut old = header("name.txt", b'0', 1, "");
    old[345..351].copy_from_slice(b"prefix");
    let old = crate::archive::tar::testing::summed(old);
    let whole = tar_of(&[
        (&header("global", b'g', all.len() as u64, ""), &all),
        (&header("extended", b'x', one.len() as u64, ""), &one),
        (&header("short.txt", b'0', 1, ""), b"a"),
        (&old, b"b"),
    ]);
    fs::write(&archive, whole).unwrap();
    make(&archive, &rename("long name.txt", "new.txt")).unwrap();
    make(&archive, &rename("prefix\\name.txt", "other.txt")).unwrap();
    assert_eq!(listed(&archive), ["new.txt=a", "prefix/other.txt=b"]);
    let bytes = fs::read(&archive).unwrap();
    let has = |text: &str| bytes.windows(text.len()).any(|at| at == text.as_bytes());
    assert!(has("comment=for all") && has("SCHILY.xattr.user.note=mine"));
    assert!(!has("long name.txt"), "the old name is nowhere");
}

/// It can be read when the change is planned and not any more when it is packed, and then neither would be there.
#[test]
fn a_file_that_was_to_replace_one_has_to_be_there_in_the_end() {
    let file = PathBuf::from("C:\\x\\a.txt");
    let plan = Plan {
        edits: vec![Edit::Drop],
        folders: Vec::new(),
        items: Vec::new(),
        marks: MarksEntries::new(),
        whole: Vec::new(),
        replacing: HashSet::from([file.clone()]),
    };
    let left = |path: &Path| Skipped {
        path: into_text(path),
        reason: "in use".into(),
    };
    assert!(plan.check_replaced(&[left(Path::new("C:\\x\\b.txt"))]).is_ok());
    let lost = plan.check_replaced(&[left(&file)]);
    assert!(matches!(lost, Err(CompressError::NoneRead(_))), "{lost:?}");
}

#[test]
fn a_file_is_newer_only_by_more_than_a_zip_can_tell() {
    let dir = Scratch::new("change-newer");
    let path = dir.join("a.txt");
    let file = File::create(&path).unwrap();
    for (later, newer) in [(0, false), (1500, false), (2500, true)] {
        let at = SystemTime::UNIX_EPOCH + std::time::Duration::from_millis(1_600_000_000_000 + later);
        file.set_modified(at).unwrap();
        assert_eq!(is_newer(&path, 1_600_000_000_000), newer, "{later} ms");
    }
}

/// Cancelled while the new archive is read back, when all of it is written: the old one stays all the same.
#[test]
fn a_cancel_is_heard_to_the_last() {
    let dir = Scratch::new("change-cancel-late");
    for archive in archives(&dir) {
        let bytes = fs::read(&archive).unwrap();
        let (cancel, sure) = (AtomicBool::new(true), AtomicBool::new(false));
        let opened = open(&archive, &sure).unwrap();
        let plan = Plan {
            edits: Vec::new(),
            folders: Vec::new(),
            items: Vec::new(),
            marks: MarksEntries::new(),
            whole: Vec::new(),
            replacing: HashSet::new(),
        };
        let read = reads_back(&archive, &opened, &plan, &[], &cancel);
        assert!(
            matches!(read, Err(WriteError::Pack(CompressError::Cancelled))),
            "{read:?}"
        );
        assert!(reads_back(&archive, &opened, &plan, &[], &sure).is_ok());
        assert_eq!(fs::read(&archive).unwrap(), bytes);
    }
}

/// A new archive in which a file that was locked can be read by anyone is none to put in the old one's place.
#[test]
fn a_new_archive_that_gives_out_what_was_locked_is_refused() {
    let dir = Scratch::new("change-given-out");
    let (old, new) = (dir.join("old.zip"), dir.join("new.zip"));
    let file = dir.join("a.txt");
    fs::write(&file, "secret").unwrap();
    let none = AtomicBool::new(false);
    for (path, password) in [(&old, Some("secret")), (&new, None)] {
        pack(
            std::slice::from_ref(&file),
            path,
            CompressFormat::Zip,
            password,
            &none,
            &|_, _| {},
        )
        .unwrap();
    }
    unlock(&format!("{}\\a.txt", into_text(&old)), "secret").unwrap();
    let opened = open(&old, &none).unwrap();
    let plan = Plan {
        edits: vec![Edit::Keep],
        folders: Vec::new(),
        items: Vec::new(),
        marks: MarksEntries::new(),
        whole: Vec::new(),
        replacing: HashSet::new(),
    };
    assert!(reads_back(&old, &opened, &plan, &[], &none).is_ok());
    assert!(reads_back(&new, &opened, &plan, &[], &none).is_err());
}

#[test]
fn marks_go_with_what_is_deleted_and_follow_what_is_renamed() {
    let dir = Scratch::new("change-marks");
    let from = dir.join("from");
    fs::create_dir_all(from.join("docs")).unwrap();
    let head = "{\"glint-marks\":1}\n";
    let line = |name: &str| format!("{{\"name\":\"{name}\",\"label\":\"Red\"}}\n");
    fs::write(from.join("docs").join("b.txt"), "b").unwrap();
    fs::write(from.join("docs").join("c.txt"), "c").unwrap();
    for archive in ["bundle.zip", "bundle.7z", "bundle.tar"].map(|name| dir.join(name)) {
        // Written by hand, as Compress takes no sidecar from the disk.
        let marks = format!("{head}{}a line of a newer GFiles\n{}", line("b.txt"), line("c.txt"));
        let entries: [(&str, &str); 3] = [("docs/b.txt", "b"), ("docs/c.txt", "c"), ("docs/.glint-marks", &marks)];
        write(&archive, &entries);
        let left = |archive: &Path| {
            let beside = read_beside(read(archive)["docs/.glint-marks"].as_deref().unwrap());
            let names: Vec<String> = beside.lines.iter().map(|line| line.name.clone()).collect();
            (names, beside.unread.len())
        };
        make(&archive, &rename("docs\\b.txt", "new.txt")).unwrap();
        assert_eq!(
            left(&archive),
            (vec!["c.txt".into(), "new.txt".into()], 1),
            "{archive:?}"
        );
        make(&archive, &delete(&["docs\\c.txt"])).unwrap();
        assert_eq!(left(&archive), (vec!["new.txt".into()], 1), "{archive:?}");
        // The line that can't be read is kept, though no other is left.
        make(&archive, &delete(&["docs\\new.txt"])).unwrap();
        assert_eq!(left(&archive), (Vec::new(), 1), "{archive:?}");
    }
}

/// Writes `entries` into a new archive at `path`, of the kind its name says.
fn write(path: &Path, entries: &[(&str, &str)]) {
    let kind = path.extension().unwrap_or_default();
    let file = File::create(path).unwrap();
    if kind == "zip" {
        let mut zip = zip::ZipWriter::new(file);
        for (name, text) in entries {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    } else if kind == "7z" {
        // All in one block, as 7-Zip packs them.
        let mut seven = sevenz_rust2::ArchiveWriter::new(file).unwrap();
        let (listed, readers) = entries
            .iter()
            .map(|(name, text)| {
                let reader = sevenz_rust2::SourceReader::new(text.as_bytes());
                (sevenz_rust2::ArchiveEntry::new_file(name), reader)
            })
            .unzip();
        seven.push_archive_entries(listed, readers).unwrap();
        seven.finish().unwrap();
    } else {
        let mut tar = ::tar::Builder::new(file);
        for (name, text) in entries {
            let mut header = ::tar::Header::new_gnu();
            header.set_size(text.len() as u64);
            header.set_mode(0o640);
            tar.append_data(&mut header, name, text.as_bytes()).unwrap();
        }
        tar.into_inner().unwrap();
    }
}

#[test]
fn a_solid_7z_keeps_the_rest_of_its_block_together() {
    let dir = Scratch::new("change-solid");
    let archive = dir.join("bundle.7z");
    let texts: Vec<(String, String)> = (0..50).map(|i| (format!("f{i:02}.txt"), "word ".repeat(i))).collect();
    let entries: Vec<(&str, &str)> = texts
        .iter()
        .map(|(name, text)| (name.as_str(), text.as_str()))
        .collect();
    // The first is empty, which has no place in the block.
    write(&archive, &entries[1..]);
    make(&archive, &delete(&["f07.txt", "f30.txt"])).unwrap();
    let all = read(&archive);
    assert_eq!(all.len(), 47);
    assert!(texts[1..].iter().all(|(name, text)| match name.as_str() {
        "f07.txt" | "f30.txt" => !all.contains_key(name),
        _ => all[name].as_ref() == Some(text),
    }));
    let seven = sevenz_rust2::Archive::open(&archive).unwrap();
    assert_eq!(seven.blocks.len(), 1);
}

/// What a tar can say that no other archive can: links, who a file belongs to, and names in headers of their own.
#[test]
fn a_tar_keeps_its_links_rights_and_long_names() {
    let dir = Scratch::new("change-tar");
    let archive = dir.join("bundle.tar");
    let long = format!("deep/{}/{}.txt", "folder".repeat(20), "name".repeat(20));
    let mut tar = ::tar::Builder::new(File::create(&archive).unwrap());
    let mut head = |name: &str, kind: ::tar::EntryType, link: Option<&str>, text: &str| {
        let mut header = ::tar::Header::new_gnu();
        header.set_entry_type(kind);
        header.set_size(text.len() as u64);
        header.set_mode(0o751);
        header.set_uid(1234);
        header.set_username("someone").unwrap();
        header.set_mtime(1_000_000_000);
        if let Some(link) = link {
            tar.append_link(&mut header, name, link).unwrap();
        } else {
            tar.append_data(&mut header, name, text.as_bytes()).unwrap();
        }
    };
    head("run.sh", ::tar::EntryType::Regular, None, "echo");
    head("same.sh", ::tar::EntryType::Link, Some("run.sh"), "");
    head("soft.sh", ::tar::EntryType::Symlink, Some("run.sh"), "");
    head(&long, ::tar::EntryType::Regular, None, "long");
    head("gone.txt", ::tar::EntryType::Regular, None, "gone");
    tar.into_inner().unwrap();

    make(&archive, &delete(&["gone.txt"])).unwrap();
    make(&archive, &rename("run.sh", "start.sh")).unwrap();
    make(&archive, &rename("deep", "tief")).unwrap();
    let linked = make(&archive, &delete(&["start.sh"]));
    assert!(
        matches!(linked, Err(ArchiveError::Add(Error::LinkedTo(_)))),
        "{linked:?}"
    );

    // Read by the tar package, as another program would.
    let mut tar = ::tar::Archive::new(File::open(&archive).unwrap());
    let mut found = Vec::new();
    for entry in tar.entries().unwrap() {
        let mut entry = entry.unwrap();
        let mut text = String::new();
        entry.read_to_string(&mut text).unwrap();
        assert_eq!(entry.header().mode().unwrap(), 0o751);
        assert_eq!(entry.header().uid().unwrap(), 1234);
        assert_eq!(entry.header().username().unwrap(), Some("someone"));
        assert_eq!(entry.header().mtime().unwrap(), 1_000_000_000);
        let link = entry.link_name().unwrap().map(|link| into_text(&*link));
        found.push((into_text(&*entry.path().unwrap()), link, text));
    }
    let some = |link: &str| Some(link.to_string());
    assert_eq!(
        found,
        [
            ("start.sh".into(), None, "echo".into()),
            ("same.sh".into(), some("start.sh"), String::new()),
            ("soft.sh".into(), some("run.sh"), String::new()),
            (long.replacen("deep", "tief", 1), None, "long".into()),
        ]
    );
}

#[test]
fn a_damaged_tar_is_left_as_it_was() {
    let dir = Scratch::new("change-tar-damaged");
    let archive = dir.join("bundle.tar");
    // The second file is cut short.
    let whole = tar_of(&[
        (&header("a.txt", b'0', 1, ""), b"a"),
        (&header("b.txt", b'0', 2000, ""), &[b'b'; 2000]),
    ]);
    let cut = &whole[..2048];
    fs::write(&archive, cut).unwrap();
    let result = make(&archive, &delete(&["a.txt"]));
    assert!(matches!(result, Err(ArchiveError::Failure(_))), "{result:?}");
    assert_eq!(fs::read(&archive).unwrap(), cut);
    assert_eq!(count(&dir), 1);
}

#[test]
fn a_file_that_cant_be_read_replaces_nothing() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let dir = Scratch::new("change-unread");
    let archives = archives(&dir);
    let file = dir.join("a.txt");
    fs::write(&file, "new").unwrap();
    // Open for this test alone, as a program may hold it.
    let _held = File::options().read(true).share_mode(0).open(&file).unwrap();
    for archive in archives {
        let before = fs::read(&archive).unwrap();
        let changed = make(&archive, &put(std::slice::from_ref(&file), "", Taken::Replace)).unwrap();
        assert_eq!(changed.skipped.len(), 1, "{changed:?}");
        assert_eq!(fs::read(&archive).unwrap(), before, "{archive:?}");
    }
}

#[test]
fn a_cancelled_change_leaves_every_format_as_it_was() {
    let dir = Scratch::new("change-cancel");
    let archives = archives(&dir);
    let before = count(&dir);
    for archive in archives {
        let bytes = fs::read(&archive).unwrap();
        for change in [delete(&["a.txt"]), put(&[dir.join("from")], "", Taken::Replace)] {
            let result = super::change(&archive, &change, &AtomicBool::new(true), &|_, _| {});
            assert!(
                matches!(result, Err(ArchiveError::Compress(CompressError::Cancelled))),
                "{archive:?}: {result:?}"
            );
        }
        assert_eq!(fs::read(&archive).unwrap(), bytes);
        assert_eq!(count(&dir), before);
    }
}

#[test]
fn a_document_that_is_a_zip_inside_is_not_changed() {
    let dir = Scratch::new("change-docx");
    for name in ["letter.docx", "tool.jar", "app.apk"] {
        let path = dir.join(name);
        let zip = dir.join("made.zip");
        write(&zip, &[("a.txt", "a"), ("b.txt", "b")]);
        fs::rename(&zip, &path).unwrap();
        let before = fs::read(&path).unwrap();
        let result = make(&path, &delete(&["a.txt"]));
        assert!(
            matches!(result, Err(ArchiveError::Add(Error::Unsupported(_)))),
            "{name}: {result:?}"
        );
        assert_eq!(fs::read(&path).unwrap(), before);
    }
}

/// Two entries of one name, as `tar -r` leaves them: both go, or the older one would come out again.
#[test]
fn entries_of_one_name_go_together() {
    let dir = Scratch::new("change-shadowed");
    let archive = dir.join("bundle.tar");
    let entries = [
        ("./a.txt", "old"),
        ("a.txt", "new"),
        ("b\\c.txt", "c"),
        ("b/d.txt", "d"),
    ];
    write(&archive, &entries);
    make(&archive, &rename("a.txt", "z.txt")).unwrap();
    let entries = open(&archive, &AtomicBool::new(false)).unwrap().entries;
    assert_eq!(entries.iter().filter(|entry| entry.path == "z.txt").count(), 2);
    make(&archive, &delete(&["z.txt"])).unwrap();
    let left: Vec<String> = read(&archive).into_keys().collect();
    assert_eq!(left.len(), 2, "{left:?}");
}

/// The window shows one of them, so the other would go unseen.
#[test]
fn files_spelled_alike_are_left_to_a_program_that_can_tell_them_apart() {
    let dir = Scratch::new("change-spelled");
    for name in ["bundle.tar", "bundle.zip"] {
        let archive = dir.join(name);
        write(
            &archive,
            &[("src/Makefile", "one"), ("src/makefile", "two"), ("src/b.txt", "b")],
        );
        let before = fs::read(&archive).unwrap();
        for change in [delete(&["src\\makefile"]), rename("src\\Makefile", "GNUmakefile")] {
            let result = make(&archive, &change);
            assert!(
                matches!(result, Err(ArchiveError::Add(Error::SpelledAlike(_)))),
                "{result:?}"
            );
        }
        assert_eq!(fs::read(&archive).unwrap(), before);
        // With their folder they stay two, and go.
        make(&archive, &rename("src", "lib")).unwrap();
        let all = read(&archive);
        assert_eq!(all["lib/Makefile"].as_deref(), Some("one"));
        assert_eq!(all["lib/makefile"].as_deref(), Some("two"));
        make(&archive, &delete(&["lib\\b.txt"])).unwrap();
        make(&archive, &delete(&["lib"])).unwrap();
        assert!(read(&archive).is_empty(), "{name}");
    }
    // Folders spelled alike come together, but not two files that would then have one name.
    let archive = dir.join("folders.zip");
    write(&archive, &[("Src/a.txt", "one"), ("src/b.txt", "two")]);
    make(&archive, &rename("src", "lib")).unwrap();
    assert_eq!(
        read(&archive).into_keys().collect::<Vec<_>>(),
        ["lib/a.txt", "lib/b.txt"]
    );
    write(&archive, &[("Src/a.txt", "one"), ("src/a.txt", "two")]);
    let result = make(&archive, &rename("src", "lib"));
    assert!(
        matches!(result, Err(ArchiveError::Add(Error::SpelledAlike(_)))),
        "{result:?}"
    );
}

/// The last look before the old archive goes: a new one that lacks an entry, has one too many or one of another size is
/// none to put in its place.
#[test]
fn a_new_archive_that_isnt_what_was_planned_is_refused() {
    let dir = Scratch::new("change-refused");
    let old = dir.join("old.zip");
    write(&old, &[("a.txt", "one"), ("b.txt", "two")]);
    let opened = open(&old, &AtomicBool::new(false)).unwrap();
    let plan = Plan {
        edits: vec![Edit::Keep, Edit::Rename("c.txt".into())],
        folders: vec!["new".into()],
        items: Vec::new(),
        marks: MarksEntries::new(),
        whole: Vec::new(),
        replacing: HashSet::new(),
    };
    let new = dir.join("new.zip");
    let passes = |entries: &[(&str, &str)]| {
        write(&new, entries);
        reads_back(&new, &opened, &plan, &[], &AtomicBool::new(false)).is_ok()
    };
    let right = [("a.txt", "one"), ("c.txt", "two"), ("new/", "")];
    assert!(passes(&right));
    assert!(!passes(&right[..2]), "the folder is missing");
    assert!(!passes(&[right[0], right[2]]), "a file is missing");
    assert!(!passes(&[right[0], ("b.txt", "two"), right[2]]), "the old name");
    assert!(
        !passes(&[right[0], ("c.txt", "cut"), right[2], ("d.txt", "")]),
        "one too many"
    );
    assert!(
        !passes(&[right[0], ("c.txt", "tw"), right[2]]),
        "a file that was cut short"
    );
    fs::write(&new, "no archive").unwrap();
    assert!(reads_back(&new, &opened, &plan, &[], &AtomicBool::new(false)).is_err());
}

/// Changes copies of the archives in `GFILES_CHANGE`, in which the folder `Quellen` or `names` is, and says how long
/// that took. The password of those that have one is "geheim". The archives stay, for other programs to open them.
#[test]
#[ignore = "a measurement, run by hand"]
fn measure_changing_archives() {
    let folder = PathBuf::from(std::env::var_os("GFILES_CHANGE").unwrap());
    let new = folder.join("neu.txt");
    fs::write(&new, "neu äöü").unwrap();
    let mut archives: Vec<PathBuf> = fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    archives.retain(|path| glint_model::archives::is_changeable(&into_text(path)));
    for archive in archives {
        // Hidden names need the password first, and of others it is a file that does.
        let _ = unlock(&into_text(&archive), "geheim");
        let listed = read_names(&archive);
        let top = listed.first().unwrap().split('/').next().unwrap().to_owned();
        let victim = listed.iter().find(|name| !name.ends_with('/')).unwrap().clone();
        unlock(
            &format!("{}\\{}", into_text(&archive), victim.replace('/', "\\")),
            "geheim",
        )
        .unwrap();
        for (what, change) in [
            ("put", put(std::slice::from_ref(&new), &top, Taken::Replace)),
            ("delete", delete(&[&victim])),
            (
                "new folder",
                Change::NewFolder {
                    folder: top.clone(),
                    name: "Ordner ü".into(),
                },
            ),
            ("rename", rename(&top, "umbenannt")),
        ] {
            let started = std::time::Instant::now();
            make(&archive, &change).unwrap();
            println!(
                "{}: {what} {:.2} s",
                into_text(&archive),
                started.elapsed().as_secs_f64()
            );
        }
        println!("  gone: {victim}");
    }
}

/// The paths in `archive` as they are written, a folder's with a slash at its end.
fn read_names(archive: &Path) -> Vec<String> {
    let opened = open(archive, &AtomicBool::new(false)).unwrap();
    opened
        .entries
        .iter()
        .map(|entry| format!("{}{}", entry.path, if entry.dir { "/" } else { "" }))
        .collect()
}

/// Both have one name in the window, and only one of them would be asked about.
#[test]
fn files_that_only_the_archive_can_tell_apart_are_neither_replaced_nor_changed_alone() {
    let dir = Scratch::new("change-alike");
    let new = dir.join("README");
    fs::write(&new, "new").unwrap();
    let new = std::slice::from_ref(&new);
    for name in ["bundle.tar", "bundle.zip"] {
        let archive = dir.join(name);
        write(
            &archive,
            &[
                ("README", "one"),
                ("readme", "two"),
                ("s/x?.txt", "3"),
                ("s/x*.txt", "4"),
            ],
        );
        let before = fs::read(&archive).unwrap();
        for change in [
            put(new, "", Taken::Replace),
            put(new, "", Taken::ReplaceOlder),
            delete(&["s\\x_.txt"]),
            rename("s\\x_.txt", "y.txt"),
            rename("s", "t"),
        ] {
            let result = make(&archive, &change);
            assert!(
                matches!(result, Err(ArchiveError::Add(Error::SpelledAlike(_)))),
                "{change:?}: {result:?}"
            );
        }
        assert_eq!(fs::read(&archive).unwrap(), before);
        make(&archive, &put(new, "", Taken::Skip)).unwrap();
        assert_eq!(fs::read(&archive).unwrap(), before, "nothing went in");
        make(&archive, &put(new, "", Taken::KeepBoth)).unwrap();
        assert_eq!(read(&archive)["README (2)"].as_deref(), Some("new"));
    }
}

#[test]
fn a_number_given_unasked_is_no_name_of_another_file_that_goes_in() {
    let dir = Scratch::new("change-numbers");
    let (folder, file) = (dir.join("f"), dir.join("sub"));
    fs::create_dir(&folder).unwrap();
    for (name, text) in [("a.txt", "one"), ("a (2).txt", "two")] {
        fs::write(folder.join(name), text).unwrap();
    }
    fs::write(&file, "a file").unwrap();
    for archive in ["bundle.zip", "bundle.7z", "bundle.tar"].map(|name| dir.join(name)) {
        write(&archive, &[("f/a.txt", "old"), ("sub/b.txt", "old")]);
        make(&archive, &put(&[folder.clone(), file.clone()], "", Taken::NotAsked)).unwrap();
        assert_eq!(
            listed(&archive),
            [
                "f/a (2).txt=two",
                "f/a (3).txt=one",
                "f/a.txt=old",
                "sub (2)=a file",
                "sub/b.txt=old"
            ],
            "{archive:?}"
        );
    }
}

/// 7z encrypts no empty file, so once only such are left nothing says that there was a password.
#[test]
fn what_comes_to_empty_files_of_a_locked_7z_is_locked() {
    let dir = Scratch::new("change-empty-files");
    let archive = dir.join("bundle.7z");
    let mut seven = sevenz_rust2::ArchiveWriter::new(File::create(&archive).unwrap()).unwrap();
    seven.set_encrypt_header(false);
    seven.set_content_methods(vec![
        sevenz_rust2::encoder_options::AesEncoderOptions::new("secret".into()).into(),
        sevenz_rust2::encoder_options::Lzma2Options::from_level(1).into(),
    ]);
    for (name, text) in [("a.txt", "a"), ("empty.txt", "")] {
        let entry = sevenz_rust2::ArchiveEntry::new_file(name);
        // An empty file has no data at all, as 7-Zip writes it.
        let data = (!text.is_empty()).then_some(text.as_bytes());
        seven.push_archive_entry(entry, data).unwrap();
    }
    seven.finish().unwrap();
    unlock(&format!("{}\\a.txt", into_text(&archive)), "secret").unwrap();
    make(&archive, &delete(&["a.txt"])).unwrap();
    let new = dir.join("new.txt");
    fs::write(&new, "new").unwrap();
    make(&archive, &put(&[new], "", Taken::NotAsked)).unwrap();
    assert_eq!(listed(&archive), ["empty.txt=", "new.txt=new"]);
    assert_eq!(open_to_all(&archive), Vec::<String>::new());
}

/// While another program swaps the archive, there is none for a moment.
#[test]
fn an_archive_that_is_gone_for_a_moment_is_waited_for() {
    let dir = Scratch::new("change-moment");
    let (archive, away) = (dir.join("bundle.zip"), dir.join("away"));
    write(&archive, &[("a.txt", "a"), ("b.txt", "b")]);
    fs::rename(&archive, &away).unwrap();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(60));
            fs::rename(&away, &archive).unwrap();
        });
        make(&archive, &delete(&["a.txt"])).unwrap();
    });
    assert_eq!(listed(&archive), ["b.txt=b"]);
}

#[test]
fn an_archive_has_one_turn_however_its_path_is_written() {
    let dir = Scratch::new("change-one-turn");
    let archive = dir.join("Bundle.zip");
    write(&archive, &[("a.txt", "a")]);
    fs::create_dir(dir.join("sub")).unwrap();
    let _held = Turn::wait(&archive, &AtomicBool::new(false)).unwrap();
    for other in [dir.join("bundle.ZIP"), dir.join("sub").join("..").join("Bundle.zip")] {
        // Cancelled as soon as it has to wait.
        assert!(Turn::wait(&other, &AtomicBool::new(true)).is_err(), "{other:?}");
    }
}

#[test]
fn a_cancel_is_heard_while_the_list_is_read_and_files_are_gathered() {
    let dir = Scratch::new("change-cancel-early");
    let cancel = AtomicBool::new(true);
    let from = sources(&dir);
    for archive in archives(&dir) {
        let opened = open(&archive, &cancel);
        assert!(matches!(opened, Err(ArchiveError::Compress(CompressError::Cancelled))));
        let entries = open(&archive, &AtomicBool::new(false)).unwrap().entries;
        let put = Draft::new(&entries).put(&from, "", Taken::Replace, &cancel);
        assert!(matches!(put, Err(ArchiveError::Compress(CompressError::Cancelled))));
    }
}
