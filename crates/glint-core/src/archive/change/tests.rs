//! Changes to archives of every kind: what is in them after, and that a change that fails leaves them as they were.

use super::super::add::testing::fixture;
use super::super::compress::testing::pack;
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

/// 7-Zip's own, whose files are in one block behind a password, and whose names anyone can read.
#[test]
fn a_file_goes_out_of_7_zips_locked_block() {
    let dir = Scratch::new("change-7zip");
    let archive = fixture("encrypted.7z", &dir);
    unlock(&format!("{}\\docs\\readme.txt", into_text(&archive)), "secret").unwrap();
    let before = read(&archive);
    make(&archive, &delete(&["docs\\readme.txt"])).unwrap();
    let after = read(&archive);
    assert_eq!(after.len(), before.len() - 1);
    assert!(after.iter().all(|(path, text)| before[path] == *text));
    let (source, entries, _) = Source::open(&archive, Format::SevenZ, &Scan::new(0), None).unwrap();
    let mut files = (0..entries.len()).filter(|&i| !entries[i].dir && entries[i].size > 0);
    assert!(files.all(|i| source.encrypted(i)));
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

/// Two entries that Windows would show as one: both go, or the hidden one would come out again.
#[test]
fn entries_whose_names_windows_takes_for_one_go_together() {
    let dir = Scratch::new("change-shadowed");
    let archive = dir.join("bundle.tar");
    write(
        &archive,
        &[
            ("./a.txt", "old"),
            ("A.txt", "new"),
            ("b\\c.txt", "c"),
            ("b/d.txt", "d"),
        ],
    );
    make(&archive, &delete(&["a.txt"])).unwrap();
    let left: Vec<String> = read(&archive).into_keys().collect();
    assert!(!left.iter().any(|path| path.eq_ignore_ascii_case("a.txt")), "{left:?}");
    assert_eq!(left.len(), 2);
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
        replacing: HashSet::new(),
    };
    let new = dir.join("new.zip");
    let passes = |entries: &[(&str, &str)]| {
        write(&new, entries);
        reads_back(&new, &opened, &plan, &[]).is_ok()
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
    assert!(reads_back(&new, &opened, &plan, &[]).is_err());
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
