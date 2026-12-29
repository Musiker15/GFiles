//! Archives packed on several cores, read again: what is in them, their password and their parts.

use super::*;
use crate::archive::add::add_to;
use crate::archive::compress::{Packed, compress_as};
use crate::archive::extract::testing::Scratch;
use crate::archive::staging::extract_beside;
use crate::archive::{Failure, Unreadable, archive_unlock, archive_wants_password};
use crate::host::async_runtime::block_on;
use crate::host::ipc::Channel;
use glint_model::archives::{CompressFormat, Packing};
use glint_win::security::secret::Secret;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

/// Bytes that pack to about half, and to something else every time.
fn bytes(len: usize, mut seed: u32) -> Vec<u8> {
    (0..len)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            b"aeinrst .,\n0159x"[(seed >> 9) as usize % 16]
        })
        .collect()
}

/// A folder with files on either side of every size at which packing goes another way, and names of any kind.
fn folder(dir: &Path) -> PathBuf {
    let folder = dir.join("Ordner für alles");
    fs::create_dir_all(folder.join("leer")).unwrap();
    fs::create_dir_all(folder.join("tief/noch tiefer")).unwrap();
    let mb = 1 << 20;
    for (seed, (name, len)) in [
        ("nichts.txt", 0),
        ("eins.txt", 1),
        ("tief/Größe.txt", 70_000),
        ("tief/noch tiefer/日本.txt", 5000),
        ("vier.bin", 4 * mb),
        ("vier und eins.bin", 4 * mb + 1),
        ("siebzehn.bin", 17 * mb + 3),
    ]
    .into_iter()
    .enumerate()
    {
        let seed = 7 + u32::try_from(seed).unwrap();
        fs::write(folder.join(name), bytes(len, seed)).unwrap();
    }
    for n in 0..150 {
        fs::write(folder.join(format!("tief/{n}.txt")), format!("file {n}")).unwrap();
    }
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
    let file = File::options()
        .write(true)
        .open(folder.join("vier und eins.bin"))
        .unwrap();
    file.set_modified(old).unwrap();
    folder
}

/// Every file under `folder` with its bytes, and every folder without.
fn all(folder: &Path) -> BTreeMap<String, Option<Vec<u8>>> {
    fn add(top: &Path, folder: &Path, all: &mut BTreeMap<String, Option<Vec<u8>>>) {
        for entry in fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            let name = glint_model::paths::into_text(path.strip_prefix(top).unwrap());
            if path.is_dir() {
                all.insert(name, None);
                add(top, &path, all);
            } else {
                all.insert(name, Some(fs::read(&path).unwrap()));
            }
        }
    }
    let mut found = BTreeMap::new();
    add(folder, folder, &mut found);
    found
}

/// Packs `folder` into `dest`.
///
/// # Errors
///
/// As [`compress_as`].
fn pack(folder: &Path, dest: &Path, packing: &Packing) -> Result<Packed, Error> {
    compress_as(
        &[folder.to_path_buf()],
        dest,
        packing,
        &AtomicBool::new(false),
        &|_, _| {},
    )
}

/// Unpacks `archive` as Extract here does and compares what comes out with `folder`.
fn check(archive: &Path, folder: &Path) {
    let archive = archive.to_str().unwrap();
    let made = extract_beside(archive, &AtomicBool::new(false), &Channel::new(|_| Ok(()))).unwrap();
    assert_eq!(made.skipped, [], "{archive}");
    let back = Path::new(&made.folder).join(folder.file_name().unwrap());
    assert!(all(&back) == all(folder), "{archive} doesn't give back what went in");
    let date = |folder: &Path| {
        fs::metadata(folder.join("vier und eins.bin"))
            .unwrap()
            .modified()
            .unwrap()
    };
    assert_eq!(date(&back), date(folder), "{archive}");
    fs::remove_dir_all(&made.folder).unwrap();
}

#[test]
fn what_is_packed_on_every_core_comes_out_as_it_went_in() {
    let dir = Scratch::new("pack-all");
    let folder = folder(&dir);
    for (format, level) in [
        (CompressFormat::Zip, PackLevel::Fast),
        (CompressFormat::Zip, PackLevel::Small),
        (CompressFormat::SevenZ, PackLevel::Fast),
        (CompressFormat::TarGz, PackLevel::Normal),
        (CompressFormat::TarZst, PackLevel::Normal),
    ] {
        let dest = dir.join(format!("{level:?}.{}", format.ext()));
        let packing = Packing { level, ..format.into() };
        let packed = pack(&folder, &dest, &packing).unwrap();
        assert_eq!(
            (packed.files.as_slice(), packed.skipped.len()),
            ([dest.clone()].as_slice(), 0)
        );
        check(&dest, &folder);
    }
}

#[test]
fn what_is_packed_behind_a_password_opens_with_it_alone() {
    let dir = Scratch::new("pack-locked");
    let folder = folder(&dir);
    for format in [CompressFormat::Zip, CompressFormat::SevenZ] {
        let dest = dir.join(format!("locked.{}", format.ext()));
        let packing = Packing {
            level: PackLevel::Fast,
            password: Some("pässwort".into()),
            ..format.into()
        };
        pack(&folder, &dest, &packing).unwrap();
        let path = dest.to_str().unwrap();
        let refused = extract_beside(path, &AtomicBool::new(false), &Channel::new(|_| Ok(())));
        assert!(refused.is_err(), "{path} opens without its password");
        let locked = block_on(archive_wants_password(path.into())).unwrap();
        assert!(block_on(archive_unlock(locked.clone(), Secret::new("passwort").unwrap())).is_err());
        block_on(archive_unlock(locked, Secret::new("pässwort").unwrap())).unwrap();
        check(&dest, &folder);
    }
}

#[test]
fn a_split_archive_opens_from_its_first_part() {
    let dir = Scratch::new("pack-split");
    let folder = folder(&dir);
    for format in [CompressFormat::Zip, CompressFormat::SevenZ] {
        let base = dir.join(format!("split.{}", format.ext()));
        let packing = Packing {
            level: PackLevel::Fast,
            part: Some(3 << 20),
            ..format.into()
        };
        let parts = pack(&folder, &base, &packing).unwrap().files;
        assert!(parts.len() > 3, "{parts:?}");
        assert!(!base.exists());
        for (n, part) in parts.iter().enumerate() {
            assert!(
                part.to_str()
                    .unwrap()
                    .ends_with(&format!("{}.{:03}", format.ext(), n + 1))
            );
            let len = fs::metadata(part).unwrap().len();
            assert!(
                if n + 1 < parts.len() {
                    len == 3 << 20
                } else {
                    len <= 3 << 20
                },
                "{part:?}: {len}"
            );
        }
        check(&parts[0], &folder);
        // Without one in the middle it says which one.
        fs::remove_file(&parts[1]).unwrap();
        let failed = extract_beside(
            parts[0].to_str().unwrap(),
            &AtomicBool::new(false),
            &Channel::new(|_| Ok(())),
        )
        .unwrap_err();
        assert!(
            failed.to_string().contains(&format!("split.{}.002", format.ext())),
            "{failed}"
        );
    }
}

/// Bug: files dropped on the first part of a 7z whose list of files alone was in the second one went in, and the
/// whole new archive took the first part's place, beside a second part that belonged to nothing any more.
#[test]
fn nothing_is_added_to_a_split_archive() {
    let dir = Scratch::new("pack-split-add");
    let one = dir.join("one.txt");
    fs::write(&one, bytes(9000, 5)).unwrap();
    for format in [CompressFormat::Zip, CompressFormat::SevenZ] {
        let whole = dir.join(format!("whole.{}", format.ext()));
        pack(&one, &whole, &format.into()).unwrap();
        let packed = fs::read(&whole).unwrap();
        let (first, rest) = packed.split_at(packed.len() - 10);
        let part = |n: usize| dir.join(format!("split.{}.00{n}", format.ext()));
        fs::write(part(1), first).unwrap();
        fs::write(part(2), rest).unwrap();
        let made = extract_beside(
            part(1).to_str().unwrap(),
            &AtomicBool::new(false),
            &Channel::new(|_| Ok(())),
        )
        .unwrap();
        assert_eq!(made.skipped, []);
        let added = add_to(
            std::slice::from_ref(&one),
            &part(1),
            &AtomicBool::new(false),
            &|_, _| {},
        );
        assert!(added.is_err(), "{format:?}");
        assert!(fs::read(part(1)).unwrap() == first, "{format:?}");
    }
}

#[test]
fn nothing_is_left_of_a_split_archive_that_fails() {
    let dir = Scratch::new("pack-split-fails");
    let folder = folder(&dir);
    let before = fs::read_dir(&*dir).unwrap().count();
    for format in [CompressFormat::Zip, CompressFormat::SevenZ] {
        let base = dir.join(format!("split.{}", format.ext()));
        let packing = Packing {
            level: PackLevel::Fast,
            part: Some(1 << 20),
            ..format.into()
        };
        let cancel = AtomicBool::new(false);
        let stopped = compress_as(std::slice::from_ref(&folder), &base, &packing, &cancel, &|done, _| {
            if done > 5 << 20 {
                cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        });
        assert!(matches!(stopped, Err(Error::Cancelled)));
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), before, "{format:?}");
    }
}

#[test]
fn a_file_that_grew_past_what_is_packed_whole_goes_in_whole_all_the_same() {
    let dir = Scratch::new("pack-grown");
    let path = dir.join("log.txt");
    fs::write(&path, bytes(6 << 20, 3)).unwrap();
    let listed = Item {
        path: path.clone(),
        name: "log.txt".into(),
        dir: false,
        size: 10,
    };
    assert!(matches!(read(&listed, 4 << 20), Ok(Got::Big)));
    assert!(matches!(read(&listed, 6 << 20), Ok(Got::Whole(_, all)) if all.len() == 6 << 20));
}

#[test]
fn a_damaged_file_among_many_is_the_only_one_left_out() {
    let dir = Scratch::new("unpack-damaged");
    let folder = dir.join("viele");
    fs::create_dir_all(&folder).unwrap();
    for n in 0..200 {
        fs::write(folder.join(format!("{n}.txt")), bytes(3000, 11 + n)).unwrap();
    }
    for format in [CompressFormat::Zip, CompressFormat::SevenZ] {
        let dest = dir.join(format!("viele.{}", format.ext()));
        pack(&folder, &dest, &format.into()).unwrap();
        let mut packed = fs::read(&dest).unwrap();
        let middle = packed.len() / 3;
        packed[middle] ^= 0x55;
        packed[middle + 1] ^= 0x55;
        fs::write(&dest, packed).unwrap();
        let made = extract_beside(
            dest.to_str().unwrap(),
            &AtomicBool::new(false),
            &Channel::new(|_| Ok(())),
        )
        .unwrap();
        assert_eq!(made.skipped.len(), 1, "{format:?}: {:?}", made.skipped);
        let back = Path::new(&made.folder).join("viele");
        assert_eq!(fs::read_dir(&back).unwrap().count(), 199, "{format:?}");
        let named = Path::new(&made.skipped[0].path).file_name().unwrap();
        assert!(!back.join(named).exists());
        fs::remove_dir_all(&made.folder).unwrap();
    }
}

#[test]
fn a_cancel_while_many_files_are_unpacked_leaves_nothing() {
    let dir = Scratch::new("unpack-cancel");
    let folder = folder(&dir);
    for format in [CompressFormat::Zip, CompressFormat::SevenZ, CompressFormat::TarGz] {
        let dest = dir.join(format!("all.{}", format.ext()));
        pack(
            &folder,
            &dest,
            &Packing {
                level: PackLevel::Fast,
                ..format.into()
            },
        )
        .unwrap();
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let told = Channel::new(move |progress: crate::archive::StageProgress| {
            stop.store(progress.done > 0, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        });
        let stopped = extract_beside(dest.to_str().unwrap(), &cancel, &told);
        assert!(stopped.is_err(), "{format:?}");
        fs::remove_file(&dest).unwrap();
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 1, "{format:?}");
    }
}

/// Bug: only what is packed in chunks heard of a cancel. A file up to 16 MB was packed to its end on every core, which
/// took up to minutes.
#[test]
fn a_cancel_stops_a_7z_in_the_middle_of_a_file_that_is_packed_whole() {
    let dir = Scratch::new("pack-stop");
    let folder = dir.join("big");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("a.bin"), bytes(15 << 20, 5)).unwrap();
    let cancel = AtomicBool::new(false);
    let stopped = std::thread::scope(|scope| {
        let stopper = scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(500));
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            std::time::Instant::now()
        });
        let dest = dir.join("a.7z");
        let made = compress_as(&[folder], &dest, &CompressFormat::SevenZ.into(), &cancel, &|_, _| {});
        assert!(matches!(made, Err(Error::Cancelled)), "{made:?}");
        std::time::Instant::now().duration_since(stopper.join().unwrap())
    });
    assert!(stopped < Duration::from_secs(1), "it went on for {stopped:?}");
}

/// After a big file, whose encoder has threads of its own, the marks go in behind the password too.
#[test]
fn what_follows_a_big_file_is_as_secret_and_packed_as_hard() {
    let dir = Scratch::new("pack-after-big");
    let folder = dir.join("f");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("big.bin"), bytes(5 << 20, 5)).unwrap();
    let packing = Packing {
        level: PackLevel::Fast,
        password: Some("geheim".into()),
        ..CompressFormat::SevenZ.into()
    };
    let (items, mut skipped) = crate::archive::pack::items_of(std::slice::from_ref(&folder));
    let mut out = std::io::Cursor::new(Vec::new());
    let mut writer = sevenz_rust2::ArchiveWriter::new(&mut out).unwrap();
    let encryption = crate::archive::pack_sevenz::encryption(packing.password.as_deref());
    let cancel = AtomicBool::new(false);
    let tally = Tally::new(1, &cancel, &|_, _| {});
    let pace = Pace::of(&items, packing.level);
    crate::archive::pack_sevenz::seven_z_items(&mut writer, &items, encryption.as_ref(), &pace, &tally, &mut skipped)
        .unwrap();
    let marks = sevenz_rust2::ArchiveEntry::new_file("marks");
    writer
        .push_archive_entry(marks, Some(&b"a very secret comment"[..]))
        .unwrap();
    writer.set_encrypt_header(false);
    writer.finish().unwrap();
    let archive = sevenz_rust2::Archive::read(&mut out, &"geheim".into()).unwrap();
    assert_eq!(archive.blocks.len(), 2);
    for block in &archive.blocks {
        let methods: Vec<&[u8]> = block
            .coders
            .iter()
            .map(sevenz_rust2::Coder::encoder_method_id)
            .collect();
        assert!(
            methods.contains(&sevenz_rust2::EncoderMethod::ID_AES256_SHA256),
            "{methods:?}"
        );
    }
}

#[test]
fn a_split_archive_inside_another_says_to_copy_it_out() {
    let dir = Scratch::new("pack-nested");
    let folder = dir.join("f");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("in.7z.001"), "7z").unwrap();
    let dest = dir.join("out.zip");
    pack(&folder, &dest, &CompressFormat::Zip.into()).unwrap();
    let inside = format!("{}\\f\\in.7z.001\\a.txt", dest.to_str().unwrap());
    let refused = crate::archive::open::spot(&inside).unwrap().map(|_| ());
    assert!(
        matches!(refused, Err(Failure::Unreadable(Unreadable::PartsInside))),
        "{refused:?}"
    );
}

#[test]
fn harder_levels_pack_smaller() {
    let dir = Scratch::new("pack-levels");
    let folder = dir.join("f");
    fs::create_dir_all(&folder).unwrap();
    let words = bytes(400_000, 5).iter().map(|b| b % 7 + b'a').collect::<Vec<u8>>();
    fs::write(folder.join("a.txt"), [&words[..], &words[1000..]].concat()).unwrap();
    for format in [CompressFormat::Zip, CompressFormat::SevenZ, CompressFormat::TarGz] {
        let sizes = [PackLevel::Fast, PackLevel::Normal, PackLevel::Small].map(|level| {
            let dest = dir.join(format!("{level:?}.{}", format.ext()));
            pack(&folder, &dest, &Packing { level, ..format.into() }).unwrap();
            fs::metadata(dest).unwrap().len()
        });
        assert!(sizes[0] > sizes[1] && sizes[0] > sizes[2], "{format:?}: {sizes:?}");
    }
}

/// Bug: a zip failed, and the other archives held two files of one name.
#[test]
fn two_files_of_one_name_from_two_folders_both_go_in() {
    let dir = Scratch::new("pack-names");
    for (folder, text) in [("one", "1"), ("two", "2")] {
        fs::create_dir_all(dir.join(folder)).unwrap();
        fs::write(dir.join(folder).join("a.txt"), text).unwrap();
    }
    let paths = [dir.join("one/a.txt"), dir.join("two/a.txt")];
    for format in [CompressFormat::Zip, CompressFormat::SevenZ, CompressFormat::TarGz] {
        let dest = dir.join(format!("both.{}", format.ext()));
        compress_as(&paths, &dest, &format.into(), &AtomicBool::new(false), &|_, _| {}).unwrap();
        let made = extract_beside(
            dest.to_str().unwrap(),
            &AtomicBool::new(false),
            &Channel::new(|_| Ok(())),
        )
        .unwrap();
        let text = |name: &str| fs::read_to_string(Path::new(&made.folder).join(name)).unwrap();
        assert_eq!(
            (text("a.txt"), text("a (2).txt")),
            ("1".into(), "2".into()),
            "{format:?}"
        );
        fs::remove_dir_all(&made.folder).unwrap();
    }
}

/// Bug: the archive is made before the files are listed, and took itself in when it lay among them.
#[test]
fn an_archive_doesnt_pack_itself() {
    let dir = Scratch::new("pack-itself");
    let folder = dir.join("f");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("a.txt"), "a").unwrap();
    for format in [CompressFormat::Zip, CompressFormat::SevenZ, CompressFormat::TarGz] {
        let dest = folder.join(format!("f.{}", format.ext()));
        fs::write(&dest, "").unwrap();
        pack(&folder, &dest, &format.into()).unwrap();
        let made = extract_beside(
            dest.to_str().unwrap(),
            &AtomicBool::new(false),
            &Channel::new(|_| Ok(())),
        )
        .unwrap();
        assert_eq!(
            all(Path::new(&made.folder)).len(),
            2,
            "{format:?}: the folder and a.txt"
        );
        fs::remove_dir_all(&made.folder).unwrap();
        fs::remove_file(&dest).unwrap();
    }
}

/// What the window asks for goes through here: a split archive never takes a name of which a part is there, parts have
/// a least size, and a tar never seems to have a password.
#[test]
fn compress_to_keeps_what_is_there_and_refuses_a_tar_with_a_password() {
    use crate::archive::{Error as ArchiveError, archive_compress};
    let dir = Scratch::new("pack-asked");
    fs::write(dir.join("a.bin"), bytes(3 << 20, 5)).unwrap();
    fs::write(dir.join("a.zip.001"), "mine").unwrap();
    let ask = |packing: Packing| {
        block_on(archive_compress(
            vec![dir.join("a.bin").to_str().unwrap().into()],
            dir.to_str().unwrap().into(),
            format!("a.{}", packing.format.ext()),
            "a lane of this test".into(),
            packing,
            Channel::new(|_| Ok(())),
        ))
    };
    let made = ask(Packing {
        part: Some(1),
        ..CompressFormat::Zip.into()
    })
    .unwrap();
    assert_eq!(made.paths[0], dir.join("a (2).zip.001").to_str().unwrap());
    assert_eq!(
        fs::metadata(&made.paths[0]).unwrap().len(),
        glint_model::archives::LEAST_PART
    );
    assert_eq!(fs::read(dir.join("a.zip.001")).unwrap(), b"mine");
    let refused = ask(Packing {
        password: Some("geheim".into()),
        ..CompressFormat::TarGz.into()
    });
    assert!(matches!(refused, Err(ArchiveError::TarPassword)));
    assert!(!dir.join("a.tar.gz").exists());
}

/// Packs the folder in `GFILES_PACK` into every format in `GFILES_PACK_OUT` and unpacks it, and says how long that
/// took. The archives stay, for other programs to open them.
#[test]
#[ignore = "a measurement, run by hand"]
fn measure_packing_a_folder() {
    let folder = PathBuf::from(std::env::var_os("GFILES_PACK").unwrap());
    let out = PathBuf::from(std::env::var_os("GFILES_PACK_OUT").unwrap());
    for (format, level, password, part) in [
        (CompressFormat::Zip, PackLevel::Fast, None, None),
        (CompressFormat::Zip, PackLevel::Normal, None, None),
        (CompressFormat::Zip, PackLevel::Normal, Some("geheim"), None),
        (CompressFormat::Zip, PackLevel::Normal, None, Some(25 << 20)),
        (CompressFormat::SevenZ, PackLevel::Fast, None, None),
        (CompressFormat::SevenZ, PackLevel::Normal, None, None),
        (CompressFormat::SevenZ, PackLevel::Fast, Some("geheim"), Some(25 << 20)),
        (CompressFormat::TarGz, PackLevel::Normal, None, None),
        (CompressFormat::TarZst, PackLevel::Normal, None, None),
    ] {
        let name = format!("{level:?}-{}-{}.{}", password.is_some(), part.is_some(), format.ext());
        let packing = Packing {
            format,
            level,
            password: password.map(Into::into),
            part,
        };
        let started = std::time::Instant::now();
        let packed = pack(&folder, &out.join(&name), &packing).unwrap();
        let size: u64 = packed.files.iter().map(|file| fs::metadata(file).unwrap().len()).sum();
        println!(
            "{name}: {:.2} s, {} MB of {} MB",
            started.elapsed().as_secs_f64(),
            size >> 20,
            packed.bytes >> 20
        );
        if password.is_none() {
            let archive = packed.files[0].to_str().unwrap();
            let started = std::time::Instant::now();
            let made = extract_beside(archive, &AtomicBool::new(false), &Channel::new(|_| Ok(()))).unwrap();
            println!("  unpacked: {:.2} s", started.elapsed().as_secs_f64());
            fs::remove_dir_all(&made.folder).unwrap();
        }
    }
}
