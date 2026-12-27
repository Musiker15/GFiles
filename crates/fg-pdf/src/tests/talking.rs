//! What the two processes say to each other.

use super::{bytes, paper, read, says};
use crate::run::{Error, Source, talk};
use crate::trouble::What;
use crate::wire::{Asked, MOST_FILE, Say, Work, take_file};
use crate::worker::serve;
use crate::{Facts, Level, Page};
use std::path::PathBuf;

/// A new folder called `name`, with these files.
fn folder(name: &str, files: &[(&str, Vec<u8>)]) -> Vec<Source> {
    let folder = std::env::temp_dir().join(format!("fg-pdf-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let put = |(name, bytes): &(&str, Vec<u8>)| {
        let path: PathBuf = folder.join(name);
        std::fs::write(&path, bytes).unwrap();
        Source::new(path)
    };
    files.iter().map(put).collect()
}

/// Has a thread be the process: the files it made, and what it said of the file.
///
/// # Errors
///
/// As `talk`'s.
fn between(sources: &[Source], work: Asked) -> Result<(Vec<Vec<u8>>, Option<Facts>), Error> {
    let (from_us, to_it) = std::io::pipe().unwrap();
    let (from_it, to_us) = std::io::pipe().unwrap();
    std::thread::scope(|scope| {
        scope.spawn(|| serve(from_us, to_us));
        let (mut made, mut facts) = (Vec::new(), None);
        talk(sources, work, to_it, from_it, &mut |say, mut from| {
            match say {
                Say::Made => made.push(take_file(&mut from, MOST_FILE)?),
                Say::Facts(these) => facts = Some(*these),
                _ => {}
            }
            Ok(())
        })?;
        Ok((made, facts))
    })
}

#[test]
fn a_file_is_split_into_its_parts() {
    let sources = folder("split", &[("a.pdf", bytes(paper(&["one", "two", "three"])))]);
    let part = |pages: &[usize]| pages.iter().map(|&at| Page { at, turns: 0 }).collect::<Vec<_>>();
    let (made, _) = between(&sources, Asked::Files(Work::Pages(vec![part(&[0, 1]), part(&[2])]))).unwrap();
    let made: Vec<_> = made.iter().map(|bytes| says(&read(bytes))).collect();
    assert_eq!(made, [vec!["one", "two"], vec!["three"]]);
}

#[test]
fn it_is_said_what_a_file_is() {
    let sources = folder("facts", &[("a.pdf", bytes(paper(&["one", "two"])))]);
    let facts = Facts {
        pages: 2,
        is_locked: false,
        is_signed: false,
    };
    assert_eq!(between(&sources, Asked::Facts).unwrap().1, Some(facts));
}

#[test]
fn it_is_said_which_file_is_the_trouble() {
    let sources = folder(
        "trouble",
        &[("good.pdf", bytes(paper(&["one"]))), ("bad.pdf", b"nothing".to_vec())],
    );
    let error = between(&sources, Asked::Files(Work::Combine)).unwrap_err();
    assert_eq!(error.what(), Some(What::NotPdf));
    assert_eq!(error.to_string(), "bad.pdf: This isn't a PDF");
    assert_eq!(
        between(&sources[1..], Asked::Facts).unwrap_err().to_string(),
        "This isn't a PDF"
    );
}

#[test]
fn one_that_is_as_small_as_it_gets_isnt_made_again() {
    let mut doc = paper(&["one"]);
    crate::smaller::shrink(&mut doc, Level::Lossless, &|_| {});
    let sources = folder("small", &[("a.pdf", bytes(doc))]);
    let error = between(&sources, Asked::Files(Work::Smaller(Level::Lossless))).unwrap_err();
    assert_eq!(error.what(), Some(What::NotSmaller));
}

#[test]
fn a_length_that_cant_be_isnt_believed() {
    let announced = [u64::MAX.to_le_bytes().as_slice(), b"few"].concat();
    assert!(take_file(&mut announced.as_slice(), MOST_FILE).is_err());
    let cut = [9_u64.to_le_bytes().as_slice(), b"few"].concat();
    assert!(take_file(&mut cut.as_slice(), MOST_FILE).is_err());
}
