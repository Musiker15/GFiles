//! Passwords and signatures.

use super::{bytes, page, paper, read, says};
use crate::apart;
use crate::document::{Lock, is_signed, open, open_to_see, unsign, write};
use crate::trouble::What;
use lopdf::encryption::crypt_filters::{Aes128CryptFilter, CryptFilter};
use lopdf::{Document, EncryptionState, EncryptionVersion, Object, Permissions, StringFormat, dictionary};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Words nobody uses for anything, made as the test runs.
fn word(of: &str) -> String {
    format!("{of} ä€ {}", std::process::id())
}

/// Locked the way older programs do it, with what someone may do without the owner's password.
fn old(user: &str, owner: &str, permissions: Permissions) -> Vec<u8> {
    let mut doc = paper(&["hello"]);
    let id = Object::String(vec![7; 16], StringFormat::Hexadecimal);
    doc.trailer.set("ID", vec![id.clone(), id]);
    let filter: Arc<dyn CryptFilter> = Arc::new(Aes128CryptFilter);
    let state = EncryptionState::try_from(EncryptionVersion::V4 {
        document: &doc,
        encrypt_metadata: true,
        crypt_filters: BTreeMap::from([(b"StdCF".to_vec(), filter)]),
        stream_filter: b"StdCF".to_vec(),
        string_filter: b"StdCF".to_vec(),
        owner_password: owner,
        user_password: user,
        permissions,
    })
    .unwrap();
    doc.encrypt(&state).unwrap();
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    bytes
}

fn why(bytes: &[u8], password: Option<&str>) -> Option<What> {
    open(bytes, password).err()
}

#[test]
fn a_locked_file_opens_with_its_password_alone() {
    let password = word("right");
    let locked = write(paper(&["hello"]), Some(&Lock::whole(&password))).unwrap();
    assert!(!locked.windows(5).any(|part| part == b"hello"));
    assert_eq!(why(&locked, None), Some(What::Password { wrong: false }));
    assert_eq!(why(&locked, Some(&word("wrong"))), Some(What::Password { wrong: true }));
    let opened = open(&locked, Some(&password)).unwrap();
    assert_eq!(says(&opened.doc), ["hello"]);
    assert!(opened.lock.is_some());
}

/// `locked`, whose trailer says itself how it is locked instead of naming the object that does.
fn said_by_the_trailer(locked: &[u8]) -> Vec<u8> {
    let doc = Document::load_mem(locked).unwrap();
    let (id, _) = doc.trailer.get(b"Encrypt").unwrap().as_reference().unwrap();
    let names = format!("/Encrypt {id} 0 R");
    let at = locked
        .windows(names.len())
        .rposition(|part| part == names.as_bytes())
        .unwrap();
    let mut all = locked[..at].to_vec();
    all.extend(b"/Encrypt ");
    apart::write(&Object::Dictionary(doc.get_encrypted().unwrap().clone()), &mut all).unwrap();
    all.extend(&locked[at + names.len()..]);
    all
}

#[test]
fn it_doesnt_matter_where_a_file_says_how_it_is_locked() {
    let password = word("right");
    let new = write(paper(&["hello"]), Some(&Lock::whole(&password))).unwrap();
    for locked in [old(&password, &password, Permissions::all()), new] {
        let locked = said_by_the_trailer(&locked);
        assert_eq!(why(&locked, None), Some(What::Password { wrong: false }));
        assert_eq!(why(&locked, Some(&word("wrong"))), Some(What::Password { wrong: true }));
        let opened = open(&locked, Some(&password)).unwrap();
        assert_eq!(says(&opened.doc), ["hello"]);
        let again = write(opened.doc, opened.lock.as_ref()).unwrap();
        assert_eq!(says(&open(&again, Some(&password)).unwrap().doc), ["hello"]);
    }
}

#[test]
fn it_is_locked_with_the_strongest_way_there_is() {
    let locked = write(paper(&["hello"]), Some(&Lock::whole(&word("right")))).unwrap();
    let doc = Document::load_mem(&locked).unwrap();
    let how = doc.get_encrypted().unwrap();
    let number = |key: &[u8]| how.get(key).unwrap().as_i64().unwrap();
    assert_eq!((number(b"V"), number(b"R")), (5, 6));
    // Every bit that is kept for later is set, or older programs refuse it.
    assert_eq!(number(b"P") & 0xFFFF_F0C0, 0xFFFF_F0C0);
    let filter = how
        .get(b"CF")
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"StdCF")
        .unwrap()
        .as_dict()
        .unwrap();
    assert_eq!(filter.get(b"CFM").unwrap().as_name().unwrap(), b"AESV3");
}

#[test]
fn a_file_that_was_changed_is_locked_as_before() {
    let password = word("right");
    let first = write(paper(&["one", "two"]), Some(&Lock::whole(&password))).unwrap();
    let opened = open(&first, Some(&password)).unwrap();
    let again = write(opened.doc, opened.lock.as_ref()).unwrap();
    assert_eq!(why(&again, None), Some(What::Password { wrong: false }));
    assert_eq!(says(&open(&again, Some(&password)).unwrap().doc), ["one", "two"]);
}

#[test]
fn what_the_author_doesnt_allow_needs_their_password() {
    let (user, owner) = (word("user"), word("owner"));
    let printing = Permissions::PRINTABLE;
    // One that opens for everyone, and one with a password for that too.
    let free = old("", &owner, printing);
    assert_eq!(why(&free, None), Some(What::Restricted));
    assert_eq!(why(&free, Some(&user)), Some(What::Restricted));
    assert_eq!(
        says(&open_to_see(&free, None).unwrap()),
        ["hello"],
        "anyone may look at it"
    );
    let closed = old(&user, &owner, printing);
    assert_eq!(why(&closed, Some(&user)), Some(What::Restricted));
    assert!(open(&closed, Some(&owner)).is_ok());

    let opened = open(&free, Some(&owner)).unwrap();
    let again = write(opened.doc, opened.lock.as_ref()).unwrap();
    assert_eq!(
        why(&again, None),
        Some(What::Restricted),
        "it still opens for everyone, and allows no more"
    );
    assert!(open(&again, Some(&owner)).is_ok());
}

#[test]
fn one_that_allows_everything_needs_no_other_password() {
    let (user, owner) = (word("user"), word("owner"));
    assert!(open(&old(&user, &owner, Permissions::all()), Some(&user)).is_ok());
    let free = open(&old("", &owner, Permissions::all()), None).unwrap();
    assert!(free.lock.is_none(), "it isn't locked at all");
}

#[test]
fn a_signature_that_no_longer_holds_is_taken_out() {
    let mut doc = paper(&["contract"]);
    let only = page(&doc, 0);
    let signature = doc.add_object(dictionary! {
        "Type" => "Sig",
        "ByteRange" => vec![0.into(), 10.into(), 20.into(), 30.into()],
        "Contents" => Object::String(vec![1; 8], StringFormat::Hexadecimal),
    });
    let field = super::field(&mut doc, only, "sign here", "");
    doc.get_dictionary_mut(field).unwrap().set("V", signature);
    let mut doc = read(&bytes(doc));
    assert!(is_signed(&doc));
    unsign(&mut doc);
    let doc = read(&bytes(doc));
    assert!(!is_signed(&doc));
    assert!(!super::has(&doc, "ByteRange"));
    assert!(!is_signed(&paper(&["letter"])));
}

#[test]
fn what_isnt_a_pdf_is_said_to_be_none() {
    assert_eq!(why(b"PK\x03\x04 something else", None), Some(What::NotPdf));
    assert_eq!(why(b"", None), Some(What::NotPdf));
    assert_eq!(why(b"%PDF-1.7\nand then nothing", None), Some(What::Damaged));
}

#[test]
fn a_file_cut_off_at_its_end_is_read_as_far_as_it_goes() {
    let mut doc = paper(&["one", "two"]);
    let mut whole = Vec::new();
    doc.save_to(&mut whole).unwrap();
    // Where it says which object is where.
    let end = whole.windows(5).rposition(|part| part == b"/XRef").unwrap();
    whole.truncate(end);
    let opened = open(&whole, None).map(|opened| says(&opened.doc));
    assert_eq!(opened, Ok(vec!["one".to_string(), "two".to_string()]));
}
