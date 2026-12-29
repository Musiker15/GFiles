//! What a locked folder keeps, and what it keeps to itself. The tests with `WinFsp` run in CI, where it is installed.

use crate::content::{BLOCK, Content};
use crate::key::{COPY, HEADER, Key};
use crate::names::{LONGEST, Names};
use crate::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// A password no slower to try than a test can take.
const FAST: Cost = Cost {
    memory: 64,
    passes: 1,
    lanes: 1,
};

/// A folder that goes with the test.
pub(crate) struct Scratch(pub(crate) PathBuf);

impl Scratch {
    pub(crate) fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "gfiles-locked-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        );
        let folder = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).expect("a folder");
        Self(folder)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A locked folder in `scratch`, open.
pub(crate) fn made(scratch: &Scratch) -> (PathBuf, Made) {
    let folder = scratch.0.join("Safe");
    let made = Tree::make(&folder, "correct horse", FAST).expect("it is made");
    (folder, made)
}

/// All bytes of all files in `folder` and all their names.
fn everything(folder: &Path) -> Vec<u8> {
    let mut all = Vec::new();
    for entry in fs::read_dir(folder).expect("a folder") {
        let entry = entry.expect("an entry");
        all.extend_from_slice(entry.file_name().as_encoded_bytes());
        if entry.path().is_dir() {
            all.extend(everything(&entry.path()));
        } else {
            all.extend(fs::read(entry.path()).expect("a file"));
        }
    }
    all
}

/// Bytes that look like nothing and are the same each time.
fn noise(length: usize, mut seed: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(length);
    while out.len() < length {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        out.push(seed.to_le_bytes()[3]);
    }
    out
}

fn whole(content: &Content) -> Vec<u8> {
    let mut out = vec![0; usize::try_from(content.size()).expect("a small file")];
    assert_eq!(content.read(0, &mut out).expect("it is read"), out.len());
    out
}

/// Both copies of the key are alike: Clean up's search for duplicates goes by these names to leave them alone.
#[test]
fn clean_up_knows_a_locked_folder_by_its_files() {
    assert_eq!(glint_core::cleanup::LOCKED_FOLDERS_HOLD, [HEADER, COPY]);
}

#[test]
fn only_the_password_or_the_recovery_key_opens_it() {
    let scratch = Scratch::new();
    let (folder, made) = made(&scratch);
    assert!(is_locked(&folder) && !is_locked(&scratch.0));
    assert!(Tree::open(&folder, "correct horse").is_ok());
    assert!(matches!(
        Tree::open(&folder, "correct horsE"),
        Err(Error::WrongPassword)
    ));
    assert!(matches!(Tree::open(&folder, ""), Err(Error::WrongPassword)));
    // It is typed the way people type.
    let typed = made.recovery.to_lowercase().replace('-', " ").replace('o', "0");
    assert!(recovery_opens(&typed) && Tree::open(&folder, &typed).is_ok());
    let other = Key::new().expect("a key").recovery();
    assert!(matches!(Tree::open(&folder, &other), Err(Error::WrongKey)));
}

#[test]
fn a_typing_error_in_the_recovery_key_is_found() {
    let key = Key::new().expect("a key").recovery();
    assert_eq!(key.len(), 69, "{} groups", key.split('-').count());
    let first = if key.starts_with('A') { "C" } else { "A" };
    let mut wrong = key.to_string();
    wrong.replace_range(..1, first);
    let mut short = key.to_string();
    short.pop();
    assert!(recovery_opens(&key) && !recovery_opens(&wrong) && !recovery_opens(&short) && !recovery_opens(""));
}

#[test]
fn after_a_change_the_old_password_opens_nothing() {
    let scratch = Scratch::new();
    let (folder, made) = made(&scratch);
    let wrong = change_password(&folder, "wrong", "new", FAST);
    assert!(matches!(wrong, Err(Error::WrongPassword)));
    change_password(&folder, "correct horse", "new", FAST).expect("it is changed");
    assert!(matches!(
        Tree::open(&folder, "correct horse"),
        Err(Error::WrongPassword)
    ));
    // Nor by way of the copy.
    fs::remove_file(folder.join(HEADER)).expect("it goes");
    assert!(is_locked(&folder));
    assert!(matches!(
        Tree::open(&folder, "correct horse"),
        Err(Error::WrongPassword)
    ));
    assert!(Tree::open(&folder, "new").is_ok());
    change_password(&folder, &made.recovery, "newer", FAST).expect("the recovery key changes it too");
    assert!(Tree::open(&folder, "newer").is_ok());
}

#[test]
fn a_file_with_the_key_that_someone_wrote_is_refused() {
    let scratch = Scratch::new();
    let (folder, _) = made(&scratch);
    let header = fs::read_to_string(folder.join(HEADER)).expect("the file");
    fs::remove_file(folder.join("Locked by GFiles (copy).json")).expect("it goes");
    for (from, to) in [
        ("\"memory\": 64", "\"memory\": 4294967295"),
        ("\"passes\": 1", "\"passes\": 4000000000"),
    ] {
        assert!(header.contains(from), "{header}");
        fs::write(folder.join(HEADER), header.replace(from, to)).expect("it is written");
        assert!(matches!(Tree::open(&folder, "correct horse"), Err(Error::Damaged)));
    }
    fs::write(folder.join(HEADER), header.replace("\"version\": 1", "\"version\": 2")).expect("it is written");
    assert!(matches!(Tree::open(&folder, "correct horse"), Err(Error::Newer)));
}

#[test]
fn a_folder_with_something_in_it_is_left_alone() {
    let scratch = Scratch::new();
    fs::write(scratch.0.join("mine.txt"), "mine").expect("a file");
    let refused = Tree::make(&scratch.0, "x", FAST);
    assert!(matches!(refused, Err(Error::PlaceTaken(_))));
    assert_eq!(fs::read_dir(&scratch.0).expect("a folder").count(), 1);
}

#[test]
fn names_are_found_in_any_case_and_read_back() {
    let names = Names::new(&Key::new().expect("a key")).expect("names");
    for name in ["a", "Äpfel.TXT", "Größe 2026.pdf", "日本語", &"x".repeat(LONGEST)] {
        let sealed = names.seal(name).expect("it fits");
        assert!(sealed.len() <= 255 && sealed.is_ascii(), "{sealed}");
        assert_eq!(names.open(&sealed).as_deref(), Some(name));
        assert_eq!(names.open(&sealed.to_uppercase()).as_deref(), Some(name));
        assert!(
            sealed.starts_with(&names.finds(&name.replace('p', "P").replace('Ä', "ä"))),
            "{name}"
        );
    }
    assert_eq!(names.seal(&"x".repeat(LONGEST + 1)), None);
    assert_ne!(names.seal("a"), names.seal("A"));
    let sealed = names.seal("Steuer").expect("it fits");
    let other = names.seal("Bilder").expect("it fits");
    let changed = other
        .chars()
        .take(16)
        .chain(sealed.chars().skip(16))
        .collect::<String>();
    assert_eq!(names.open(&changed), None);
    for strange in ["", "short", "desktop.ini", "not one of ours, however long it may be"] {
        assert_eq!(names.open(strange), None);
    }
    // Nobody with the key makes one that leads elsewhere.
    for outside in ["..", r"a\b", "a/b", "a:b"] {
        assert_eq!(names.open(&names.seal(outside).expect("it fits")), None, "{outside}");
    }
}

#[test]
fn a_file_is_what_was_written_whatever_the_order() {
    let scratch = Scratch::new();
    let (_, made) = made(&scratch);
    let mut content = made.tree.create(r"\a").expect("a file");
    let mut plain: Vec<u8> = Vec::new();
    let near = |at: usize| [at.saturating_sub(1), at, at + 1];
    let ends = near(0).into_iter().chain(near(BLOCK)).chain(near(3 * BLOCK));
    let ends: Vec<usize> = ends.chain([5 * BLOCK + 77, 40 * BLOCK + 5]).collect();
    let mut seed = 7;
    for step in 0..400 {
        let pick = |seed: usize| ends[seed % ends.len()];
        seed = seed * 31 % 1_000_003;
        let (at, length) = (pick(seed), pick(seed / 97));
        if step % 5 == 4 {
            content.set_size(at as u64).expect("another size");
            plain.resize(at, 0);
        } else {
            let data = noise(length, step + 1);
            content.write(at as u64, &data).expect("it is written");
            if length > 0 {
                plain.resize(plain.len().max(at + length), 0);
                plain[at..at + length].copy_from_slice(&data);
            }
        }
        assert_eq!(content.size(), plain.len() as u64, "step {step}");
        if step % 20 == 19 {
            assert!(whole(&content) == plain, "step {step}");
            // As someone finds it who opens it later.
            content.finish().expect("it is whole");
            let again = made
                .tree
                .content(&made.tree.find(r"\A").expect("it is there"))
                .expect("it opens");
            assert!(whole(&again) == plain, "step {step}, read again");
        }
    }
    assert_eq!(content.read(plain.len() as u64 + 5, &mut [0; 9]).expect("nothing"), 0);
}

#[test]
fn nothing_of_it_is_on_the_disk_and_no_block_is_written_the_same_twice() {
    let scratch = Scratch::new();
    let (folder, made) = made(&scratch);
    made.tree.create_folder(r"\Geheimnis").expect("a folder");
    let mut content = made.tree.create(r"\Geheimnis\Kontonummer.txt").expect("a file");
    let secret = b"Die Nummer ist 4711. ".repeat(100);
    content.write(0, &secret).expect("it is written");
    let before = everything(&folder);
    for part in [&b"4711"[..], b"Nummer", b"Geheimnis", b"Kontonummer"] {
        assert!(!before.windows(part.len()).any(|there| there.eq_ignore_ascii_case(part)));
    }
    content.write(0, &secret).expect("the same again");
    let file = made.tree.find(r"\geheimnis\kontonummer.TXT").expect("it is found").real;
    let first = &before[before.len() - secret.len()..];
    let second = fs::read(file).expect("the file");
    let same = first
        .iter()
        .zip(&second[second.len() - secret.len()..])
        .filter(|(a, b)| a == b)
        .count();
    assert!(same < secret.len() / 20, "{same} bytes are the same");
}

#[test]
fn a_change_on_the_disk_is_noticed() {
    let scratch = Scratch::new();
    let (_, made) = made(&scratch);
    let plain = noise(3 * BLOCK, 5);
    for name in [r"\a", r"\b"] {
        made.tree
            .create(name)
            .expect("a file")
            .write(0, &plain)
            .expect("it is written");
    }
    let [a, b] = [r"\a", r"\b"].map(|name| made.tree.find(name).expect("it is there"));
    let whole = fs::read(&a.real).expect("the file");
    let block = BLOCK + 40;
    let opens = |bytes: &[u8]| {
        fs::write(&a.real, bytes).expect("it is written");
        let content = made.tree.content(&a).expect("it opens");
        content
            .read(0, &mut vec![0; plain.len()])
            .map(|count| count == plain.len())
    };
    assert!(opens(&whole).expect("as it was"));
    let mut one = whole.clone();
    one[40 + 24 + 100] ^= 1;
    assert!(opens(&one).is_err(), "one bit");
    let mut swapped = whole.clone();
    swapped[40..40 + 2 * block].rotate_left(block);
    assert!(opens(&swapped).is_err(), "two blocks in each other's place");
    let mut other = whole.clone();
    other[40..40 + block].copy_from_slice(&fs::read(&b.real).expect("the file")[40..40 + block]);
    assert!(opens(&other).is_err(), "a block of another file");
    fs::write(&a.real, "nothing like it, but long enough to be one").expect("it is written");
    assert!(made.tree.content(&a).is_err());
}

#[test]
fn files_and_folders_are_moved_and_replaced() {
    let scratch = Scratch::new();
    let (_, made) = made(&scratch);
    let tree = &made.tree;
    let write = |path: &str, text: &str| {
        tree.create(path)
            .expect("a file")
            .write(0, text.as_bytes())
            .expect("it is written");
    };
    let read = |path: &str| {
        let item = tree.find(path).ok()?;
        String::from_utf8(whole(&tree.content(&item).expect("it opens"))).ok()
    };
    let find = |path: &str| tree.find(path).expect("it is there");
    tree.create_folder(r"\One").expect("a folder");
    write(r"\One\a.txt", "a");
    write(r"\B.txt", "b");
    assert!(tree.create(r"\one\A.TXT").is_err() && tree.create_folder(r"\b.TXT").is_err());
    assert!(tree.create(r"\nowhere\a").is_err());
    tree.rename(&find(r"\One"), r"\Two", false).expect("it is moved");
    assert_eq!((read(r"\One\a.txt"), read(r"\Two\a.txt")), (None, Some("a".into())));
    assert!(tree.rename(&find(r"\Two\a.txt"), r"\b.txt", false).is_err());
    assert_eq!(read(r"\b.txt").as_deref(), Some("b"));
    tree.rename(&find(r"\Two\a.txt"), r"\b.txt", true)
        .expect("it is replaced");
    assert_eq!(read(r"\b.txt").as_deref(), Some("a"));
    tree.rename(&find(r"\b.txt"), r"\B.TXT", false)
        .expect("its case changes");
    let names: Vec<String> = tree
        .list(tree.root())
        .expect("a list")
        .into_iter()
        .map(|item| item.name)
        .collect();
    assert!(names.len() == 2 && names.contains(&"B.TXT".into()), "{names:?}");
    assert!(
        tree.rename(&find(r"\B.TXT"), r"\two", true).is_err(),
        "a folder isn't replaced"
    );
    tree.remove(&find(r"\two")).expect("it goes");
    assert!(tree.find(r"\Two").is_err());
}

#[test]
fn a_folder_goes_in_and_comes_out_the_same() {
    let scratch = Scratch::new();
    let (_, made) = made(&scratch);
    let (from, to) = (scratch.0.join("Plain"), scratch.0.join("Again"));
    fs::create_dir_all(from.join(r"Größe\leer")).expect("folders");
    fs::create_dir(&to).expect("a folder");
    let files = [
        ("a.bin", noise(3 * BLOCK + 9, 3)),
        (r"Größe\ä.txt", b"ae".to_vec()),
        ("nothing", Vec::new()),
    ];
    for (name, plain) in &files {
        fs::write(from.join(name), plain).expect("a file");
    }
    let go = AtomicBool::new(false);
    let moved = made.tree.take_in(&from, &|_| {}, &go).expect("it goes in");
    assert_eq!(
        (moved.files, moved.bytes, moved.left_out.len()),
        (3, 3 * BLOCK as u64 + 11, 0)
    );
    made.tree.take_out(&to, &|_| {}, &go).expect("it comes out");
    for (name, plain) in &files {
        assert!(fs::read(to.join(name)).expect("the file") == *plain, "{name}");
        let time = |folder: &Path| {
            fs::metadata(folder.join(name))
                .expect("facts")
                .modified()
                .expect("a time")
        };
        assert_eq!(time(&from), time(&to), "{name}");
    }
    assert!(to.join(r"Größe\leer").is_dir());
    let stopped = made
        .tree
        .take_out(&scratch.0.join("Plain"), &|_| {}, &AtomicBool::new(true));
    assert!(matches!(stopped, Err(Error::Stopped | Error::Io(_))));
}

/// Programs use the open folder as any other: what they do is what is in the encrypted one afterwards.
#[test]
#[ignore = "needs WinFsp"]
fn programs_work_in_an_open_folder() {
    use std::io::{Read, Seek, SeekFrom, Write};
    let scratch = Scratch::new();
    let (folder, made) = made(&scratch);
    let place = scratch.0.join("Open");
    let shown = Shown::start(made.tree, "Safe", &place).expect("it is shown");
    fs::create_dir(place.join("Größe")).expect("a folder");
    let plain = noise(5 * BLOCK + 7, 9);
    fs::write(place.join(r"größe\a.bin"), &plain).expect("a file");
    assert!(
        fs::read(place.join(r"GRÖSSE\a.bin")).is_err()
            && fs::read(place.join(r"GRÖßE\A.BIN")).expect("the file") == plain
    );
    // In the middle of a file, and past its end.
    let mut file = fs::File::options()
        .read(true)
        .write(true)
        .open(place.join(r"Größe\a.bin"))
        .expect("it opens");
    file.seek(SeekFrom::Start(BLOCK as u64 - 2)).expect("a place in it");
    file.write_all(b"word").expect("it is written");
    file.set_len(7 * BLOCK as u64).expect("it is longer");
    assert_eq!(shown.open_files(), 1);
    drop(file);
    let mut expected = plain.clone();
    expected[BLOCK - 2..BLOCK + 2].copy_from_slice(b"word");
    expected.resize(7 * BLOCK, 0);
    assert!(fs::read(place.join(r"Größe\a.bin")).expect("the file") == expected);
    // As programs save: a new file that takes the old one's place.
    fs::write(place.join("new.tmp"), "new").expect("a file");
    fs::write(place.join("Text.txt"), "old").expect("a file");
    fs::rename(place.join("new.tmp"), place.join("text.TXT")).expect("it is replaced");
    assert_eq!(fs::read_to_string(place.join("Text.txt")).expect("the file"), "new");
    assert!(fs::File::create_new(place.join("TEXT.txt")).is_err());
    assert!(fs::remove_dir(place.join("Größe")).is_err(), "it isn't empty");
    // With Windows' own copy, which says first how long the file will be, and takes the time over.
    let source = scratch.0.join("source.bin");
    fs::write(&source, &plain).expect("a file");
    let time = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    fs::File::options()
        .write(true)
        .open(&source)
        .and_then(|file| file.set_modified(time))
        .expect("its time");
    fs::copy(&source, place.join("copy.bin")).expect("it is copied");
    let facts = fs::metadata(place.join("copy.bin")).expect("facts");
    assert_eq!(
        (facts.len(), facts.modified().expect("a time")),
        (plain.len() as u64, time)
    );
    let mut names: Vec<_> = fs::read_dir(&place)
        .expect("the folder")
        .map(|entry| entry.expect("an entry").file_name().into_string().expect("text"))
        .collect();
    names.sort();
    assert_eq!(names, ["Größe", "copy.bin", "text.TXT"]);
    for number in 0..300 {
        fs::write(place.join(format!(r"Größe\{number}")), number.to_string()).expect("a file");
    }
    assert_eq!(fs::read_dir(place.join("Größe")).expect("the folder").count(), 301);
    let mut open = fs::File::open(place.join("copy.bin")).expect("it opens");
    // It is locked while a program still has a file.
    drop(shown);
    assert!(!place.exists() && open.read(&mut [0; 9]).is_err());
    let all = everything(&folder);
    assert!(
        !all.windows(8)
            .any(|part| part.eq_ignore_ascii_case(b"text.TXT") || *part == plain[..8])
    );
    let tree = Tree::open(&folder, "correct horse").expect("it opens");
    let content = tree
        .content(&tree.find(r"\größe\A.bin").expect("it is there"))
        .expect("it opens");
    assert!(whole(&content) == expected);
    let shown = Shown::start(tree, "Safe", &place).expect("it is shown again");
    fs::remove_dir_all(place.join("größe")).expect("it goes");
    assert_eq!(fs::read_dir(&place).expect("the folder").count(), 2);
    drop(shown);
}

/// Many threads at once, as a build or a sync does it.
#[test]
#[ignore = "needs WinFsp"]
fn many_use_it_at_once() {
    let scratch = Scratch::new();
    let (_, made) = made(&scratch);
    let place = scratch.0.join("Open");
    let shown = Shown::start(made.tree, "Safe", &place).expect("it is shown");
    fs::write(place.join("shared"), vec![0; 16 * BLOCK]).expect("a file");
    std::thread::scope(|scope| {
        for thread in 0..8u8 {
            let place = &place;
            scope.spawn(move || {
                use std::os::windows::fs::FileExt;
                let shared = fs::File::options()
                    .write(true)
                    .open(place.join("shared"))
                    .expect("it opens");
                for step in 0..50u64 {
                    // Eight writers in the same blocks, none in another's bytes.
                    let at = (step * 9973 % (2 * BLOCK as u64)) * 8 + u64::from(thread);
                    shared.seek_write(&[thread + 1], at).expect("it is written");
                    let own = place.join(format!("{thread}-{step}"));
                    fs::write(&own, noise(40_000, step + 1)).expect("a file");
                    assert!(fs::read(&own).expect("the file") == noise(40_000, step + 1));
                    if step % 2 == 0 {
                        fs::remove_file(&own).expect("it goes");
                    }
                }
            });
        }
    });
    let all = fs::read(place.join("shared")).expect("the file");
    for thread in 0..8u8 {
        for step in 0..50 {
            let at = (step * 9973 % (2 * BLOCK)) * 8 + usize::from(thread);
            assert_eq!(all[at], thread + 1, "thread {thread}, step {step}");
        }
    }
    assert_eq!(fs::read_dir(&place).expect("the folder").count(), 8 * 25 + 1);
    drop(shown);
}

#[test]
fn a_change_after_the_copy_is_noticed_on_both_sides() {
    let scratch = Scratch::new();
    let (_, made) = made(&scratch);
    let plain = scratch.0.join("Plain");
    fs::create_dir_all(plain.join("Letters")).expect("a folder");
    fs::write(plain.join("Letters").join("one.txt"), "one").expect("a file");
    let go = AtomicBool::new(false);
    made.tree.take_in(&plain, &|_| {}, &go).expect("it goes in");
    assert_eq!(made.tree.lacks(&plain).expect("read"), None);
    assert_eq!(made.tree.is_missing_in(&plain).expect("read"), None);

    fs::write(plain.join("Letters").join("two.txt"), "two").expect("a file");
    let new = made.tree.lacks(&plain).expect("read");
    assert!(new.is_some_and(|path| path.ends_with("two.txt")), "it is new");
    assert_eq!(made.tree.is_missing_in(&plain).expect("read"), None);

    fs::remove_file(plain.join("Letters").join("two.txt")).expect("it goes");
    fs::write(plain.join("Letters").join("one.txt"), "One").expect("a file");
    assert!(made.tree.lacks(&plain).expect("read").is_some(), "as long, but newer");
    assert!(made.tree.is_missing_in(&plain).expect("read").is_some());

    fs::remove_dir_all(plain.join("Letters")).expect("it goes");
    assert_eq!(made.tree.lacks(&plain).expect("read"), None);
    let gone = made.tree.is_missing_in(&plain).expect("read");
    assert!(gone.is_some_and(|path| path.ends_with("Letters")));
}

#[test]
fn what_cannot_be_read_is_told_and_counts_as_missing() {
    let scratch = Scratch::new();
    let (folder, made) = made(&scratch);
    let plain = scratch.0.join("Plain");
    fs::create_dir_all(plain.join("Letters")).expect("a folder");
    fs::write(plain.join("Letters").join("one.txt"), "one").expect("a file");
    let go = AtomicBool::new(false);
    made.tree.take_in(&plain, &|_| {}, &go).expect("it goes in");
    let letters = made.tree.find("Letters").expect("it is there").real;
    let one = made.tree.find(r"Letters\one.txt").expect("it is there").real;
    // A cloud's second copy of a file that two PCs changed.
    let mut name = one.file_name().expect("a name").to_os_string();
    name.push(" (conflicted copy)");
    let strange = letters.join(name);
    fs::copy(&one, &strange).expect("a second copy");

    let out = scratch.0.join("Out");
    fs::create_dir(&out).expect("a folder");
    let moved = made.tree.take_out(&out, &|_| {}, &go).expect("it comes out");
    assert_eq!((moved.files, moved.left_out.len()), (1, 1));
    assert!(moved.left_out[0].ends_with("(conflicted copy)"));
    let missing = |out: &Path| made.tree.is_missing_in(out).expect("read");
    assert!(missing(&out).is_some_and(|path| path.ends_with("(conflicted copy)")));

    fs::remove_file(&strange).expect("it goes");
    assert_eq!(missing(&out), None);
    // Someone put a file beside what is encrypted.
    fs::write(folder.join("mine.txt"), "mine").expect("a file");
    assert!(missing(&out).is_some_and(|path| path.ends_with("mine.txt")));
}

#[test]
fn what_a_program_still_writes_counts_as_changed() {
    use std::io::Write;
    let scratch = Scratch::new();
    let (_, made) = made(&scratch);
    let plain = scratch.0.join("Plain");
    fs::create_dir(&plain).expect("a folder");
    let mut open = fs::File::create(plain.join("log.txt")).expect("a file");
    open.write_all(b"one").expect("written");
    let go = AtomicBool::new(false);
    made.tree.take_in(&plain, &|_| {}, &go).expect("it goes in");
    assert_eq!(made.tree.lacks(&plain).expect("read"), None);
    // The folder's own list has the old size until the file is closed.
    open.write_all(b" and two").expect("written");
    assert!(made.tree.lacks(&plain).expect("read").is_some());
}

#[test]
fn a_file_with_more_beside_its_content_is_told() {
    let scratch = Scratch::new();
    let (_, made) = made(&scratch);
    let plain = scratch.0.join("Plain");
    fs::create_dir(&plain).expect("a folder");
    for (name, stream) in [("a.txt", "more"), ("b.txt", "Zone.Identifier")] {
        fs::write(plain.join(name), "text").expect("a file");
        fs::write(plain.join(format!("{name}:{stream}")), "more").expect("a stream");
    }
    let moved = made.tree.take_in(&plain, &|_| {}, &AtomicBool::new(false));
    let moved = moved.expect("it goes in");
    assert_eq!(moved.streams.len(), 1, "{:?}", moved.streams);
    assert!(moved.streams[0].ends_with("a.txt"));
}

#[test]
fn a_password_that_could_not_be_changed_stays_the_old_one() {
    let scratch = Scratch::new();
    let (folder, _) = made(&scratch);
    // Nothing can be written over a folder.
    fs::remove_file(folder.join(COPY)).expect("it goes");
    fs::create_dir(folder.join(COPY)).expect("a folder");
    assert!(change_password(&folder, "correct horse", "battery staple", FAST).is_err());
    assert!(Tree::open(&folder, "correct horse").is_ok());
    assert!(matches!(
        Tree::open(&folder, "battery staple"),
        Err(Error::WrongPassword)
    ));
}

#[test]
fn the_copy_of_the_key_is_made_right_when_the_folder_opens() {
    let scratch = Scratch::new();
    let (folder, _) = made(&scratch);
    let (file, copy) = (folder.join(HEADER), folder.join(COPY));
    let old = fs::read(&file).expect("the key");
    change_password(&folder, "correct horse", "battery staple", FAST).expect("it changes");
    let new = fs::read(&file).expect("the key");
    // As if the PC had stopped between the two.
    fs::write(&copy, &old).expect("the old one");
    assert!(Tree::open(&folder, "battery staple").is_ok());
    assert!(
        fs::read(&copy).expect("the copy") == new,
        "the old password opens nothing"
    );

    fs::write(&file, "{").expect("a broken one");
    assert!(Tree::open(&folder, "battery staple").is_ok());
    assert!(fs::read(&file).expect("the key") == new, "it is whole again");
}

#[test]
#[ignore = "needs WinFsp, which CI has"]
fn a_file_that_is_moved_while_it_is_open_stays_its_own() {
    use std::io::{Read, Seek, Write};
    use std::os::windows::fs::OpenOptionsExt;
    let scratch = Scratch::new();
    let (folder, made) = made(&scratch);
    let place = scratch.0.join("Shown");
    let shown = Shown::start(made.tree, "Safe", &place).expect("it is shown");
    // Others may move it meanwhile.
    let mut how = fs::File::options();
    how.read(true).write(true).create(true).truncate(false).share_mode(7);
    let mut first = how.open(place.join("one.txt")).expect("a file");
    first.write_all(b"first").expect("written");
    fs::rename(place.join("one.txt"), place.join("two.txt")).expect("it moves");
    let mut second = how.open(place.join("one.txt")).expect("another file");
    second.write_all(b"second one").expect("written");
    first.write_all(b", moved").expect("written");
    first.rewind().expect("to the beginning");
    let mut text = String::new();
    first.read_to_string(&mut text).expect("read");
    assert_eq!(text, "first, moved");
    drop((first, second));
    assert_eq!(fs::read_to_string(place.join("two.txt")).expect("read"), "first, moved");
    assert_eq!(fs::read_to_string(place.join("one.txt")).expect("read"), "second one");

    assert!(
        fs::rename(&folder, scratch.0.join("Elsewhere")).is_err(),
        "nobody moves the locked folder while it is open"
    );
    drop(shown);
    assert!(fs::rename(&folder, scratch.0.join("Elsewhere")).is_ok());
}

#[test]
fn a_folder_is_open_once_at_a_time() {
    let scratch = Scratch::new();
    let (folder, made) = made(&scratch);
    let only = made.tree.only_here().expect("nobody has it");
    let again = Tree::open(&folder, "correct horse").expect("it opens");
    assert!(matches!(again.only_here(), Err(Error::InUse)));
    drop(only);
    assert!(again.only_here().is_ok(), "it is free again");
}
