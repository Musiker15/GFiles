//! An extension before it is installed. It is copied beside the installed ones first, and what the person is asked about
//! is read from that copy: nothing can change between the question and the answer.

use crate::github::ZIPS;
use crate::installed::Store;
use crate::manifest::is_inside;
use crate::wire::{Fetch, MOST_BODY};
use crate::{Address, Error, Manifest, net};
use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Cursor, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use zip::ZipArchive;
use zip::result::ZipError;

pub(crate) const MANIFEST: &str = "extension.json";
/// The most files of an extension.
const MOST_FILES: usize = 1000;
/// The most bytes of all of them.
const MOST_BYTES: u64 = 32 << 20;
/// How deep its folders go.
const DEEPEST: usize = 12;
/// Folders that belong to whoever writes it.
const LEFT_OUT: [&str; 3] = [".git", ".github", "node_modules"];

/// An extension that can be installed. Its copy goes when this does.
#[derive(Debug)]
pub struct Ready {
    /// What it says of itself.
    pub manifest: Manifest,
    /// Where it was fetched from, if it was.
    pub from: Option<Address>,
    /// The copy.
    pub(crate) folder: PathBuf,
}

impl Drop for Ready {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Store {
    /// Reads the one in the folder or the zip at `path`.
    ///
    /// # Errors
    ///
    /// When there is none in it, or it can't be read or copied.
    pub fn open(&self, path: &Path) -> Result<Ready, Error> {
        if path.is_dir() {
            return self.ready(None, |to| copy_folder(path, to));
        }
        let file = io::BufReader::new(fs::File::open(path)?);
        self.ready(None, |to| unpack(file, "", to))
    }

    /// Fetches the one at `address`.
    ///
    /// # Errors
    ///
    /// When there is none, or it can't be fetched or read, or `stop` is set.
    pub fn fetch(&self, address: Address, stop: &AtomicBool) -> Result<Ready, Error> {
        let question = Fetch {
            url: address.zip(),
            method: "GET".into(),
            headers: Vec::new(),
        };
        let hosts = BTreeSet::from([ZIPS.to_owned()]);
        let answer = net::ask(&question, Vec::new(), &hosts, MOST_BODY, stop)?;
        match answer.status {
            200 => {}
            404 => return Err(Error::NotThere),
            other => return Err(Error::Network(["GitHub: ", &other.to_string()].concat())),
        }
        let inside = address.inside.clone();
        self.ready(Some(address), |to| unpack(Cursor::new(answer.body), &inside, to))
    }

    /// Has `fill` put the files into a new folder, and reads what they are.
    ///
    /// # Errors
    ///
    /// When it can't, or they are no extension.
    fn ready(&self, from: Option<Address>, fill: impl FnOnce(&Path) -> Result<(), Error>) -> Result<Ready, Error> {
        let mut ready = Ready {
            manifest: Manifest::empty(),
            from,
            folder: self.beside()?,
        };
        fill(&ready.folder)?;
        ready.manifest = manifest_in(&ready.folder)?;
        if !ready.folder.join(&ready.manifest.main).is_file() {
            return Err(Error::Manifest(["there is no ", &ready.manifest.main].concat()));
        }
        Ok(ready)
    }
}

/// The manifest in `folder`.
///
/// # Errors
///
/// When there is none, or something is wrong with it.
pub(crate) fn manifest_in(folder: &Path) -> Result<Manifest, Error> {
    let mut text = String::new();
    let file = match fs::File::open(folder.join(MANIFEST)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(Error::NoManifest),
        file => file?,
    };
    match file.take(1 << 20).read_to_string(&mut text) {
        Err(error) if error.kind() == io::ErrorKind::InvalidData => Err(Error::Manifest("not UTF-8".into())),
        Err(error) => Err(error.into()),
        Ok(_) => Manifest::read(&text),
    }
}

/// Counts what is copied.
#[derive(Default)]
struct Room {
    files: usize,
    bytes: u64,
}

impl Room {
    /// Copies `from` to `to`, within what an extension may have.
    ///
    /// # Errors
    ///
    /// When it can't, or it is too much.
    fn copy(&mut self, from: impl Read, to: &Path) -> Result<(), Error> {
        self.files += 1;
        let left = MOST_BYTES - self.bytes;
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(to)?;
        let copied = io::copy(&mut from.take(left + 1), &mut file)?;
        if copied > left || self.files > MOST_FILES {
            return Err(Error::TooLarge);
        }
        self.bytes += copied;
        Ok(())
    }
}

/// Copies the extension in `from` to `to`, without what links lead to.
///
/// # Errors
///
/// When it can't, or it is too much.
fn copy_folder(from: &Path, to: &Path) -> Result<(), Error> {
    /// Copies one folder, and `deep` levels below it.
    ///
    /// # Errors
    ///
    /// As the whole.
    fn copy(from: &Path, to: &Path, deep: usize, room: &mut Room) -> Result<(), Error> {
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let (kind, name) = (entry.file_type()?, entry.file_name());
            let to = to.join(&name);
            if kind.is_file() {
                room.copy(fs::File::open(entry.path())?, &to)?;
            } else if kind.is_dir() && !LEFT_OUT.iter().any(|left_out| name == *left_out) {
                if deep == 0 {
                    return Err(Error::TooLarge);
                }
                fs::create_dir(&to)?;
                copy(&entry.path(), &to, deep - 1, room)?;
            }
        }
        Ok(())
    }
    // Before a folder is copied that is none, such as a whole disk.
    if !from.join(MANIFEST).is_file() {
        return Err(Error::NoManifest);
    }
    copy(from, to, DEEPEST, &mut Room::default())
}

fn damaged(error: ZipError) -> Error {
    match error {
        ZipError::Io(error) if error.kind() != io::ErrorKind::UnexpectedEof => error.into(),
        _ => Error::Zip,
    }
}

/// Unpacks the extension in the zip `from` to `to`: the one in the folder `inside`, below the one folder that GitHub's
/// zips have, or that with the shortest way to it.
///
/// # Errors
///
/// When it is damaged, or there is none in it, or it is too much.
fn unpack(from: impl Read + Seek, inside: &str, to: &Path) -> Result<(), Error> {
    let mut zip = ZipArchive::new(from).map_err(damaged)?;
    let names: Vec<String> = zip
        .file_names()
        .map(|name| Ok(name.map_err(damaged)?.replace('\\', "/")))
        .collect::<Result<_, Error>>()?;
    let above = root_of(&names, inside).ok_or(Error::NoManifest)?;
    let mut room = Room::default();
    for at in 0..zip.len() {
        let mut file = zip.by_index(at).map_err(damaged)?;
        let name = file.name().map_err(damaged)?.replace('\\', "/");
        let Some(name) = name.strip_prefix(&above) else {
            continue;
        };
        let left_out = name.split('/').any(|part| LEFT_OUT.contains(&part));
        if file.is_dir() || file.is_symlink() || left_out {
            continue;
        }
        if !is_inside(name) || name.split('/').count() > DEEPEST {
            return Err(Error::Zip);
        }
        let place = to.join(name.split('/').collect::<PathBuf>());
        if let Some(folder) = place.parent() {
            fs::create_dir_all(folder)?;
        }
        room.copy(&mut file, &place).map_err(|error| match error {
            // Two of one name, or data that isn't what the zip says.
            Error::Io(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::AlreadyExists | io::ErrorKind::InvalidData | io::ErrorKind::InvalidInput
                ) =>
            {
                Error::Zip
            }
            error => error,
        })?;
    }
    Ok(())
}

/// What stands before the names of the extension's files among `names`, with a `/` at its end unless it is nothing.
pub(crate) fn root_of(names: &[String], inside: &str) -> Option<String> {
    let folders = names.iter().filter_map(|name| {
        let folder = name.strip_suffix(MANIFEST)?;
        (folder.is_empty() || folder.ends_with('/')).then_some(folder)
    });
    let wanted = |folder: &&str| {
        // Below the folder that GitHub names after the repository.
        inside.is_empty()
            || folder
                .split_once('/')
                .is_some_and(|(_, rest)| rest.trim_end_matches('/').eq_ignore_ascii_case(inside))
    };
    let shortest = |folder: &&str| (folder.matches('/').count(), folder.len());
    folders.filter(wanted).min_by_key(shortest).map(str::to_owned)
}
