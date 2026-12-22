use super::Dir;
use crate::{SignedIn, signatures};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_OFFLINE, SetFileAttributesW};
use windows::core::HSTRING;

fn system32() -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32")
}

/// The signatures of the file at `path`.
///
/// # Errors
///
/// As [`signatures`].
fn read(path: &Path) -> std::io::Result<Vec<crate::Signature>> {
    signatures(path, &AtomicBool::new(false))
}

/// A copy of a small program of Windows' that has its signature in it.
fn signed_itself(dir: &Dir) -> PathBuf {
    let programs = std::fs::read_dir(system32()).unwrap().filter_map(Result::ok);
    let found = programs
        .filter(|entry| entry.path().extension().is_some_and(|extension| extension == "exe"))
        .filter(|entry| entry.metadata().is_ok_and(|found| found.len() < 2_000_000))
        .map(|entry| entry.path())
        .find(|path| read(path).is_ok_and(|all| all.first().is_some_and(|one| one.place == SignedIn::File(0))));
    let copy = dir.join("signed.exe");
    std::fs::copy(found.expect("Windows has one"), &copy).unwrap();
    copy
}

#[test]
fn an_unsigned_program_has_no_signature() {
    let dir = Dir::new("signatures-none");
    let own = dir.join("own.exe");
    std::fs::copy(std::env::current_exe().unwrap(), &own).unwrap();
    assert_eq!(read(&own).unwrap().len(), 0);
    assert_eq!(read(&dir.file("words.js", "words")).unwrap().len(), 0);
    assert_eq!(read(&dir.join("gone.exe")).unwrap_err().kind(), ErrorKind::NotFound);
}

#[test]
fn notepad_is_signed_through_a_catalog() {
    let found = read(&system32().join("notepad.exe")).unwrap();
    let [one] = found.as_slice() else {
        panic!("{found:?}");
    };
    assert!(one.holds.is_ok() && one.place == SignedIn::Catalog, "{one:?}");
    assert!(one.signer.contains("Microsoft") && one.issuer.contains("Microsoft"));
    assert_eq!(one.version, 3);
    assert!(one.valid_from < one.valid_to && one.valid_from < SystemTime::now());
    assert!(
        one.signed_at
            .is_some_and(|at| one.valid_from < at && at < SystemTime::now())
    );
}

#[test]
fn a_changed_byte_breaks_the_signature() {
    let dir = Dir::new("signatures-changed");
    let path = signed_itself(&dir);
    let whole = read(&path).unwrap();
    assert!(whole.iter().all(|one| one.holds.is_ok()), "{whole:?}");
    let mut bytes = std::fs::read(&path).unwrap();
    // The signature is at the end.
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    std::fs::write(&path, bytes).unwrap();
    let broken = read(&path).unwrap();
    assert_eq!(broken.len(), whole.len());
    assert!(broken[0].holds.is_err(), "{broken:?}");
    assert_eq!(broken[0].signer, whole[0].signer);
    assert_eq!(broken[0].place, SignedIn::File(0));
}

/// Reading it would download it.
#[test]
fn a_program_only_online_is_not_read() {
    let dir = Dir::new("signatures-online");
    let path = signed_itself(&dir);
    // SAFETY: a path that ends in a zero.
    unsafe { SetFileAttributesW(&HSTRING::from(path.as_path()), FILE_ATTRIBUTE_OFFLINE) }.unwrap();
    assert_eq!(read(&path).unwrap_err().kind(), ErrorKind::Unsupported);
}

#[test]
fn a_file_with_a_long_path_is_checked() {
    let dir = Dir::new("signatures-long");
    let signed = signed_itself(&dir);
    let deep = (0..6).fold(dir.to_path_buf(), |path, _| path.join("d".repeat(50)));
    std::fs::create_dir_all(&deep).unwrap();
    let long = deep.join("signed.exe");
    std::fs::copy(signed, &long).unwrap();
    assert!(read(&long).unwrap()[0].holds.is_ok());
}
