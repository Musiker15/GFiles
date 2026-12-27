//! What the two processes say to each other: a head as JSON, and files with their length before them.

use crate::pages::Page;
use crate::smaller::Level;
use crate::trouble::Trouble;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
use zeroize::Zeroizing;

/// The most bytes of a head: what is to be done with some thousand pages.
const MOST_HEAD: u64 = 64 << 20;
/// The most bytes of a file.
pub(crate) const MOST_FILE: u64 = 1 << 30;

/// What is to be done with one PDF, or with several.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Work {
    /// One of all of them.
    Combine,
    /// One for each of these lists of pages.
    Pages(Vec<Vec<Page>>),
    /// The same, taking less room.
    Smaller(Level),
    /// The same, that opens only with this password.
    Lock(Zeroizing<String>),
    /// The same without its password.
    Unlock,
}

/// What is asked of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Asked {
    /// What the file is.
    Facts,
    /// The file as one that any program can show, for none but this one to see.
    Plain,
    /// New files.
    Files(Work),
}

/// What the process is asked. The files follow.
#[derive(Serialize, Deserialize)]
pub(crate) struct Ask {
    pub(crate) work: Asked,
    pub(crate) files: Vec<File>,
}

/// One of the files.
#[derive(Serialize, Deserialize)]
pub(crate) struct File {
    /// What it is called, for its bookmark.
    pub(crate) name: String,
    pub(crate) password: Option<Zeroizing<String>>,
}

/// What a PDF is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Facts {
    /// How many pages it has.
    pub pages: usize,
    /// It has a password.
    pub is_locked: bool,
    /// Someone signed it.
    pub is_signed: bool,
}

/// What the process answers.
#[derive(Serialize, Deserialize)]
pub(crate) enum Say {
    /// How far it is, from 0 to 1.
    Progress(f32),
    /// What the file is. Nothing follows.
    Facts(Facts),
    /// A file, which follows.
    Made,
    /// There are no more.
    Done,
    /// It couldn't be made. Nothing follows.
    Trouble(Trouble),
}

/// Sends a head.
///
/// # Errors
///
/// When the other side is gone.
pub(crate) fn send(out: &mut impl Write, head: &impl Serialize) -> io::Result<()> {
    let head = Zeroizing::new(serde_json::to_vec(head)?);
    out.write_all(&(head.len() as u64).to_le_bytes())?;
    out.write_all(&head)?;
    out.flush()
}

/// The next head.
///
/// # Errors
///
/// When the other side is gone, or says something else.
pub(crate) fn take<T: DeserializeOwned>(from: &mut impl Read) -> io::Result<T> {
    let head = Zeroizing::new(take_file(from, MOST_HEAD)?);
    Ok(serde_json::from_slice(&head)?)
}

/// The next length.
///
/// # Errors
///
/// When the other side is gone, or it is more than `most`.
pub(crate) fn take_length(from: &mut impl Read, most: u64) -> io::Result<u64> {
    let mut length = [0; 8];
    from.read_exact(&mut length)?;
    let length = u64::from_le_bytes(length);
    if length > most {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(length)
}

/// The next bytes with their length before them.
///
/// # Errors
///
/// When the other side is gone, or they are more than `most`.
pub(crate) fn take_file(from: &mut impl Read, most: u64) -> io::Result<Vec<u8>> {
    let length = take_length(from, most)?;
    // What was announced isn't believed before it comes.
    let mut bytes = Vec::with_capacity(usize::try_from(length.min(1 << 20)).unwrap_or(0));
    from.by_ref().take(length).read_to_end(&mut bytes)?;
    if bytes.len() as u64 == length {
        Ok(bytes)
    } else {
        Err(io::ErrorKind::UnexpectedEof.into())
    }
}
