use super::Dir;
use crate::hashes::hash_opened;
use crate::{Algorithm, HashError, expected, hash, matching};
use glint_model::entries::attr;
use std::cell::Cell;
use std::fs::OpenOptions;
use std::io;
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::Path;
use std::sync::atomic::AtomicBool;

const ABC: [(Algorithm, &str); 6] = [
    (Algorithm::Crc32, "352441c2"),
    (Algorithm::Md5, "900150983cd24fb0d6963f7d28e17f72"),
    (Algorithm::Sha1, "a9993e364706816aba3e25717850c26c9cd0d89d"),
    (
        Algorithm::Sha256,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
    ),
    (
        Algorithm::Sha384,
        "cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc2358baeca134c825a7",
    ),
    (
        Algorithm::Sha512,
        "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd\
         454d4423643ce80e2a9ac94fa54ca49f",
    ),
];

/// # Errors
///
/// As [`hash`].
fn sums(path: &Path, wanted: &[Algorithm]) -> Result<Vec<(Algorithm, String)>, HashError> {
    hash(path, wanted, &AtomicBool::new(false), &|_| {})
}

fn known() -> Vec<(Algorithm, String)> {
    ABC.map(|(algorithm, sum)| (algorithm, sum.to_owned())).to_vec()
}

#[test]
fn the_sums_of_abc_are_the_known_ones() {
    let dir = Dir::new("sums");
    let file = dir.file("abc.txt", "abc");
    assert_eq!(sums(&file, &Algorithm::ALL).unwrap(), known());
}

#[test]
fn an_empty_file_has_sums() {
    let dir = Dir::new("sums-empty");
    let file = dir.file("empty.txt", "");
    let found = sums(&file, &[Algorithm::Crc32, Algorithm::Md5]).unwrap();
    let texts: Vec<_> = found.iter().map(|(_, sum)| sum.as_str()).collect();
    assert_eq!(texts, ["00000000", "d41d8cd98f00b204e9800998ecf8427e"]);
}

/// More than one piece, the last one short.
#[test]
fn a_file_in_pieces_has_the_sum_of_all_of_it() {
    let dir = Dir::new("sums-long");
    let file = dir.file("a.bin", vec![b'a'; 3 * 1024 * 1024 + 5]);
    let found = sums(&file, &[Algorithm::Crc32]).unwrap();
    let whole = crc32fast::hash(&vec![b'a'; 3 * 1024 * 1024 + 5]);
    assert_eq!(found, [(Algorithm::Crc32, format!("{whole:08x}"))]);
}

#[test]
fn a_file_open_elsewhere_says_so() {
    let dir = Dir::new("sums-open");
    let file = dir.file("a.txt", "a");
    let _held = OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();
    assert!(matches!(sums(&file, &[Algorithm::Md5]), Err(HashError::InUse)));
}

#[test]
fn a_file_that_changes_meanwhile_has_no_sum() {
    let turn = Cell::new(0);
    let state = |_: &&[u8]| {
        turn.set(turn.get() + 1);
        Ok(turn.get())
    };
    let stop = AtomicBool::new(false);
    let found = hash_opened(0, || Ok(&b"abc"[..]), state, &[Algorithm::Md5], &stop, &|_| {});
    assert!(matches!(found, Err(HashError::Changed)));
}

#[test]
fn a_stopped_one_ends() {
    let dir = Dir::new("sums-stop");
    let file = dir.file("a.txt", "a");
    let found = hash(&file, &[Algorithm::Md5], &AtomicBool::new(true), &|_| {});
    assert!(matches!(found, Err(HashError::Stopped)));
}

/// Reading it would download it.
#[test]
fn online_files_are_not_read() {
    for online in [attr::OFFLINE, attr::RECALL_ON_OPEN, attr::RECALL_ON_DATA_ACCESS] {
        let opened = Cell::new(false);
        let open = || {
            opened.set(true);
            Ok::<_, io::Error>(&b"abc"[..])
        };
        let stop = AtomicBool::new(false);
        let found = hash_opened(online, open, |_| Ok(()), &[Algorithm::Md5], &stop, &|_| {});
        assert!(matches!(found, Err(HashError::Online)));
        assert!(!opened.get());
    }
}

#[test]
fn a_pasted_line_of_a_sums_file_matches() {
    let sha256 = ABC[3].1;
    let grouped = "A9993E36 4706816A BA3E2571 7850C26C 9CD0D89D";
    for (typed, algorithm) in [
        (sha256.to_owned(), Algorithm::Sha256),
        (format!("  {}\n", sha256.to_uppercase()), Algorithm::Sha256),
        (format!("{sha256}  datei.iso"), Algorithm::Sha256),
        (format!("{sha256} *my file.iso"), Algorithm::Sha256),
        (format!("SHA256 (my file.iso) = {sha256}"), Algorithm::Sha256),
        (grouped.to_owned(), Algorithm::Sha1),
    ] {
        assert_eq!(matching(&typed, &known()), Some(algorithm), "{typed}");
    }
    for other in ["", "abc", "352441c3", "g52441c2", "datei.iso"] {
        assert_eq!(matching(other, &known()), None, "{other}");
    }
    let hidden = expected(ABC[5].1).map(|(algorithm, _)| algorithm);
    assert_eq!(hidden, Some(Algorithm::Sha512));
}
