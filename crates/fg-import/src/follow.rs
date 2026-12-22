//! What Files' list of tagged items is worth today: the stream `:files` at an item is what Files itself reads, and
//! an item moved by another program is found by its number.

use crate::{Tagged, by_number};
use glint_core::marks::caps;
use glint_win::volumes::NoDiskDialogs;
use std::collections::HashSet;
use std::io::{self, Read as _};
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[cfg(test)]
pub(crate) use by_number::number_of;

/// A server or drive that doesn't answer is given this long, once for all.
const PATIENCE: Duration = Duration::from_secs(2);
/// More is never read of a stream: a tag's id has 36 characters.
const MAX_STREAM: u64 = 64 << 10;

/// The tagged items as they are now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Followed {
    /// Where each is and what it has. One on a drive that doesn't answer stays as Files listed it.
    pub tagged: Vec<Tagged>,
    /// How many of these another program moved.
    pub moved: usize,
    /// How many are in the list and have no tag any more.
    pub no_longer: usize,
    /// How many are gone from their drive. What is at such a path one day is something else, so they get nothing.
    pub not_found: usize,
    /// The drives and shares that didn't answer.
    pub silent: HashSet<PathBuf>,
}

/// What became of an item in Files' list.
enum Now {
    /// It is where it was, or what it has can't be told.
    Here(Tagged),
    Moved(Tagged),
    NoLonger,
    NotFound,
}

/// Looks at each of `tagged`. Only reads, and brings no file down from the cloud. Blocks.
#[must_use]
pub fn follow(tagged: Vec<Tagged>) -> Followed {
    let up = roots_up(&tagged);
    let mut followed = Followed {
        tagged: Vec::with_capacity(tagged.len()),
        moved: 0,
        no_longer: 0,
        not_found: 0,
        silent: HashSet::new(),
    };
    // Files lists an item by its path and by its number, and the two can differ once it was moved.
    let mut seen = HashSet::new();
    for item in tagged {
        let root = root_of(&item.path);
        let now = match root {
            Some(root) if !up.contains(&root) => {
                followed.silent.insert(root);
                Now::Here(item)
            }
            Some(_) => look(item),
            None => Now::NotFound,
        };
        let (item, moved) = match now {
            Now::Here(item) => (item, 0),
            Now::Moved(item) => (item, 1),
            Now::NoLonger => {
                followed.no_longer += 1;
                continue;
            }
            Now::NotFound => {
                followed.not_found += 1;
                continue;
            }
        };
        if seen.insert(item.path.as_os_str().to_ascii_lowercase()) {
            followed.moved += moved;
            followed.tagged.push(item);
        }
    }
    followed
}

/// What became of `item`, whose drive answers.
fn look(item: Tagged) -> Now {
    match stream(&item.path) {
        Ok(uids) if !uids.is_empty() => return Now::Here(Tagged { uids, ..item }),
        Ok(_) => {}
        // The item or its stream isn't there.
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        // Not known, as when someone has it open alone: what Files listed stands.
        Err(_) => return Now::Here(item),
    }
    // Before what is at the path: that can be another file by now, saved there after the tagged one was moved.
    if let Some(item) = moved(&item) {
        return Now::Moved(item);
    }
    match std::fs::symlink_metadata(&item.path) {
        // A drive without streams never had one: there the list is all there is.
        Ok(_) if !caps::has_streams(&item.path) => Now::Here(item),
        Ok(_) => Now::NoLonger,
        Err(_) => Now::NotFound,
    }
}

/// Where `item` went on its drive. The number may belong to another file by now, so it counts only with one of the
/// item's tags on it.
fn moved(item: &Tagged) -> Option<Tagged> {
    let path = by_number::path_of(&root_of(&item.path)?, item.id?)?;
    // Deleted, which isn't moved.
    let in_bin = path
        .components()
        .any(|part| part.as_os_str().eq_ignore_ascii_case("$Recycle.Bin"));
    if in_bin {
        return None;
    }
    let uids = stream(&path).ok()?;
    uids.iter().any(|uid| item.uids.contains(uid)).then_some(Tagged {
        path,
        id: item.id,
        uids,
    })
}

/// The ids Files wrote at `path`.
///
/// # Errors
///
/// `NotFound` when the item or its stream isn't there, or why it can't be read.
fn stream(path: &Path) -> io::Result<Vec<String>> {
    const FILE_FLAG_OPEN_NO_RECALL: u32 = 0x0010_0000;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    let mut name = path.as_os_str().to_owned();
    name.push(":files");
    let file = std::fs::File::options()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_NO_RECALL | FILE_FLAG_BACKUP_SEMANTICS)
        .open(name)?;
    let mut text = String::new();
    file.take(MAX_STREAM).read_to_string(&mut text)?;
    let uids = text.trim_start_matches('\u{feff}').split(',').map(str::trim);
    Ok(uids.filter(|uid| !uid.is_empty()).map(str::to_owned).collect())
}

/// The drive or share `path` is on, as `C:\`.
pub(crate) fn root_of(path: &Path) -> Option<PathBuf> {
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return None;
    };
    let mut root = prefix.as_os_str().to_ascii_uppercase();
    root.push("\\");
    Some(root.into())
}

/// The roots of `tagged` that answer in time. Each is asked on a thread of its own, which ends when Windows gives up
/// on a server.
fn roots_up(tagged: &[Tagged]) -> HashSet<PathBuf> {
    let (send, answers) = mpsc::channel();
    let mut asked = HashSet::new();
    for root in tagged.iter().filter_map(|item| root_of(&item.path)) {
        if asked.insert(root.clone()) {
            let send = send.clone();
            std::thread::spawn(move || {
                let _no_dialogs = NoDiskDialogs::on_this_thread();
                let up = std::fs::metadata(&root).is_ok();
                // Nobody listens any more after the wait.
                let _ = send.send((root, up));
            });
        }
    }
    drop(send);
    let until = Instant::now() + PATIENCE;
    let mut up = HashSet::new();
    while let Ok((root, there)) = answers.recv_timeout(until.saturating_duration_since(Instant::now())) {
        if there {
            up.insert(root);
        }
    }
    up
}
