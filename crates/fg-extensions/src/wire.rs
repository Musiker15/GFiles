//! What the two processes say to each other: a head as JSON and a body of bytes, with the length of each before them.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{self, Read, Write};

/// The most bytes of a head: the names in a folder.
const MOST_HEAD: usize = 32 << 20;
/// The most bytes of a body: a file.
pub(crate) const MOST_BODY: usize = 64 << 20;

/// What the extension's process begins with.
#[derive(Serialize, Deserialize)]
pub(crate) struct Start {
    /// `commands` or `previews`.
    pub(crate) table: String,
    /// The name of the function in it.
    pub(crate) id: String,
    /// Its script.
    pub(crate) main: String,
    /// What the function is given.
    pub(crate) context: Value,
    /// The language of the window.
    pub(crate) language: String,
}

/// What an extension's process asks for.
#[derive(Serialize, Deserialize, Debug)]
pub(crate) enum Ask {
    /// One of its scripts.
    Script(String),
    /// Another of its own files.
    Asset(String),
    /// The start of a file.
    Read { path: String, most: Option<u64> },
    /// What is in a folder.
    List(String),
    /// A new file with the body in it.
    Write(String),
    /// A new folder.
    MakeFolder(String),
    /// Another name for something selected.
    Rename { path: String, name: String },
    /// A server's answer.
    Fetch(Fetch),
    /// The body on the clipboard.
    Copy,
    /// How far it is.
    Progress { done: f64, total: f64 },
    /// The body in the log.
    Log,
    /// It is done. Nothing answers this.
    Done(Done),
}

/// What it asks a server.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub(crate) struct Fetch {
    pub(crate) url: String,
    pub(crate) method: String,
    pub(crate) headers: Vec<(String, String)>,
}

/// How it ended.
#[derive(Serialize, Deserialize, Debug, Default)]
pub(crate) struct Done {
    /// What the function gave back, where it is text or an object.
    pub(crate) value: Value,
    /// What it threw.
    pub(crate) threw: Option<String>,
}

/// The answer to an [`Ask`], with a body.
#[derive(Serialize, Deserialize, Debug)]
pub(crate) enum Answer {
    Here(Value),
    /// Not allowed, or not possible, and why.
    No(String),
}

/// Sends `head` and `body`.
///
/// # Errors
///
/// When the other side is gone, or one of them is too long: then as `InvalidInput`, and nothing was sent.
pub(crate) fn send(out: &mut impl Write, head: &impl Serialize, body: &[u8]) -> io::Result<()> {
    let head = serde_json::to_vec(head)?;
    if head.len() > MOST_HEAD || body.len() > MOST_BODY {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    for part in [head.as_slice(), body] {
        let len = u32::try_from(part.len()).map_err(io::Error::other)?;
        out.write_all(&len.to_le_bytes())?;
    }
    out.write_all(&head)?;
    out.write_all(body)?;
    out.flush()
}

/// The next of them.
///
/// # Errors
///
/// When the other side is gone, or says something else.
pub(crate) fn take<T: DeserializeOwned>(from: &mut impl Read) -> io::Result<(T, Vec<u8>)> {
    let mut lens = [[0; 4]; 2];
    for len in &mut lens {
        from.read_exact(len)?;
    }
    let [head, body] = lens.map(|len| u32::from_le_bytes(len) as usize);
    if head > MOST_HEAD || body > MOST_BODY {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut part = |len: usize| -> io::Result<Vec<u8>> {
        // What was announced isn't believed before it comes.
        let mut bytes = Vec::with_capacity(len.min(1 << 20));
        from.by_ref().take(len as u64).read_to_end(&mut bytes)?;
        if bytes.len() == len {
            Ok(bytes)
        } else {
            Err(io::ErrorKind::UnexpectedEof.into())
        }
    };
    let head = part(head)?;
    let body = part(body)?;
    Ok((serde_json::from_slice(&head)?, body))
}
