//! The extensions that are installed: a folder for each, and a file that says which are on and what each was allowed.

use crate::manifest::is_id;
use crate::package::{Ready, manifest_in};
use crate::{Address, Error, Manifest, Rights};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// The file that says what each was allowed.
const LIST: &str = "extensions.json";
/// What a copy half made or half deleted is called, with a dot before it so that it is no id.
const BESIDE: [&str; 2] = [".new-", ".old-"];
/// How old such a copy is before someone else than who made it deletes it.
const LEFT_BEHIND: Duration = Duration::from_hours(24);

/// What the person agreed to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agreed {
    /// What it may do.
    pub rights: Rights,
    /// The endings of the files it shows, and reads for that.
    #[serde(default)]
    pub shows: BTreeSet<String>,
}

impl Agreed {
    /// What one with this `manifest` wants.
    #[must_use]
    pub fn of(manifest: &Manifest) -> Self {
        let shows = manifest
            .previews
            .iter()
            .flat_map(|preview| preview.endings.iter().cloned());
        Self {
            rights: manifest.rights.clone(),
            shows: shows.collect(),
        }
    }

    /// Whether `old` had all of this.
    #[must_use]
    pub fn within(&self, old: &Self) -> bool {
        self.rights.within(&old.rights) && self.shows.is_subset(&old.shows)
    }
}

/// What is kept of one.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Kept {
    on: bool,
    agreed: Agreed,
    /// Its address on GitHub.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from: Option<String>,
}

type List = BTreeMap<String, Kept>;

/// One that is installed.
#[derive(Clone, Debug)]
pub struct Installed {
    /// What it says of itself.
    pub manifest: Manifest,
    /// Its files.
    pub folder: PathBuf,
    /// Its commands and previews are there.
    pub on: bool,
    /// Its files want more than the person agreed to. It is off until it is installed again.
    pub wants_more: bool,
    /// Where it was fetched from.
    pub from: Option<Address>,
}

/// The id of one that can't be used, and why.
pub type Wrong = (String, Error);

/// Where they are.
#[derive(Clone, Debug)]
pub struct Store {
    folder: PathBuf,
}

impl Store {
    /// Those in `folder`, which needn't be there.
    #[must_use]
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    /// The folder.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// All of them by their ids, and what is wrong with those that can't be used. One whose manifest wants more than was
    /// agreed to is off.
    ///
    /// # Errors
    ///
    /// When the list of them can't be read.
    pub fn all(&self) -> Result<(Vec<Installed>, Vec<Wrong>), Error> {
        let (mut all, mut wrong) = (Vec::new(), Vec::new());
        for (id, kept) in self.list()? {
            let folder = self.folder.join(&id);
            let read = manifest_in(&folder).and_then(|manifest| {
                if manifest.id == id {
                    Ok(manifest)
                } else {
                    Err(Error::Manifest(["the id is “", &manifest.id, "”"].concat()))
                }
            });
            match read {
                Ok(manifest) => {
                    let wants_more = !Agreed::of(&manifest).within(&kept.agreed);
                    all.push(Installed {
                        on: kept.on && !wants_more,
                        wants_more,
                        from: kept.from.as_deref().and_then(|from| Address::parse(from).ok()),
                        manifest,
                        folder,
                    });
                }
                Err(error) => wrong.push((id, error)),
            }
        }
        Ok((all, wrong))
    }

    /// What someone agreed to for the one with the id `id`. None when it isn't installed.
    #[must_use]
    pub fn agreed(&self, id: &str) -> Option<Agreed> {
        Some(self.list().ok()?.remove(id)?.agreed)
    }

    /// Installs `ready`, in the place of the one with its id, and turns it on. The person agreed to what it wants.
    ///
    /// # Errors
    ///
    /// When it can't be put there. Then the one before stays.
    pub fn install(&self, ready: &Ready) -> Result<(), Error> {
        let id = ready.manifest.id.clone();
        let mut list = self.list()?;
        let place = self.folder.join(&id);
        let before = match self.put_away(&place) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            before => Some(before?),
        };
        let from = ready.from.as_ref().map(ToString::to_string);
        list.insert(
            id,
            Kept {
                on: true,
                agreed: Agreed::of(&ready.manifest),
                from,
            },
        );
        let put = fs::rename(&ready.folder, &place).map_err(Error::from);
        if let Err(error) = put.and_then(|()| self.write(&list)) {
            // Back as it was. What is there now, if anything, is the new one.
            let _ = fs::remove_dir_all(&place);
            if let Some(before) = &before {
                let _ = fs::rename(before, &place);
            }
            return Err(error);
        }
        if let Some(before) = before {
            let _ = fs::remove_dir_all(before);
        }
        Ok(())
    }

    /// Turns one on or off.
    ///
    /// # Errors
    ///
    /// When the list can't be read or written.
    pub fn turn(&self, id: &str, on: bool) -> Result<(), Error> {
        let mut list = self.list()?;
        if let Some(kept) = list.get_mut(id) {
            kept.on = on;
        }
        self.write(&list)
    }

    /// Deletes one.
    ///
    /// # Errors
    ///
    /// When it can't be deleted, as while it runs. Then it stays.
    pub fn remove(&self, id: &str) -> Result<(), Error> {
        let mut list = self.list()?;
        if !is_id(id) || list.remove(id).is_none() {
            return Ok(());
        }
        let place = self.folder.join(id);
        let away = match self.put_away(&place) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            away => Some(away?),
        };
        if let Err(error) = self.write(&list) {
            if let Some(away) = &away {
                let _ = fs::rename(away, &place);
            }
            return Err(error);
        }
        if let Some(away) = away {
            let _ = fs::remove_dir_all(away);
        }
        Ok(())
    }

    /// Deletes copies that were left behind long ago.
    pub fn tidy(&self) {
        let Ok(entries) = fs::read_dir(&self.folder) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let ours = name
                .to_str()
                .is_some_and(|name| BESIDE.iter().any(|beside| name.starts_with(beside)));
            let changed = entry.metadata().and_then(|about| about.modified()).ok();
            let old = changed.and_then(|changed| changed.elapsed().ok());
            if ours && old.is_some_and(|old| old > LEFT_BEHIND) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }

    /// Renames `place`: to what it is called then.
    ///
    /// # Errors
    ///
    /// When it isn't there, or something in it is open.
    fn put_away(&self, place: &Path) -> io::Result<PathBuf> {
        let away = self.free(BESIDE[1]);
        fs::rename(place, &away)?;
        Ok(away)
    }

    /// A new folder for a copy.
    ///
    /// # Errors
    ///
    /// When it can't be made.
    pub(crate) fn beside(&self) -> io::Result<PathBuf> {
        fs::create_dir_all(&self.folder)?;
        loop {
            let folder = self.free(BESIDE[0]);
            match fs::create_dir(&folder) {
                // Of a process that broke off, and whose number this one has now.
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                made => return made.map(|()| folder),
            }
        }
    }

    fn free(&self, kind: &str) -> PathBuf {
        static MADE: AtomicU64 = AtomicU64::new(0);
        let made = MADE.fetch_add(1, Ordering::Relaxed);
        self.folder.join(format!("{kind}{}-{made}", std::process::id()))
    }

    fn file(&self) -> PathBuf {
        self.folder.join(LIST)
    }

    /// The list, without what can't be an id.
    ///
    /// # Errors
    ///
    /// When it is there and can't be read: it isn't to be written over then.
    fn list(&self) -> Result<List, Error> {
        let text = match fs::read(self.file()) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(List::new()),
            text => text?,
        };
        let mut list: List = serde_json::from_slice(&text).map_err(io::Error::from)?;
        list.retain(|id, _| is_id(id));
        Ok(list)
    }

    ///
    /// # Errors
    ///
    /// When it can't be written. Then the old list stays.
    fn write(&self, list: &List) -> Result<(), Error> {
        fs::create_dir_all(&self.folder)?;
        let text = serde_json::to_vec_pretty(list).map_err(io::Error::from)?;
        // Beside it first, so that a PC that stops meanwhile leaves the old list or the new one.
        let beside = self.free(".list-");
        let written = fs::File::create(&beside).and_then(|mut file| {
            file.write_all(&text)?;
            file.sync_all()
        });
        written
            .and_then(|()| fs::rename(&beside, self.file()))
            .inspect_err(|_| {
                let _ = fs::remove_file(&beside);
            })?;
        Ok(())
    }
}
