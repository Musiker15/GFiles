//! What the sidebar and the home page show that Glint's explorer doesn't hold: Windows' pinned folders, the cloud
//! providers' folders, the folders in a folder, and the files used lately. All of it is read off the UI thread; a
//! source that never answers leaves its part of the view empty and holds nothing up.

use glint_core::host::async_runtime::spawn_blocking;
use glint_core::shell::in_sta;
use glint_explorer::core_bridge::Core;
use glint_explorer::explorer::{CoreSource, Fut, Source};
use glint_kit::kit::prelude::App;
use glint_model::entries::{FileEntry, is_hidden};
use glint_model::location::{Location, Place};
use glint_win::shell::home::{Pin, pinned};
use std::path::PathBuf;
use std::rc::Rc;
use windows_registry::CURRENT_USER;

/// A cloud provider's folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudFolder {
    /// What the provider calls it.
    pub name: String,
    /// Where it is on disk.
    pub path: PathBuf,
}

/// Where the sidebar and the home page read from: Windows in the app, a fake in tests.
pub trait Sources {
    /// What is pinned to Quick access, in File Explorer's order.
    fn pinned(&self) -> Fut<Vec<Location>>;
    /// The cloud folders File Explorer shows beside the drives.
    fn cloud(&self) -> Fut<Vec<CloudFolder>>;
    /// The folders in `location`, by name, hidden ones with `hidden` only. `None` when it can't be listed.
    fn folders(&self, location: &Location, hidden: bool) -> Fut<Option<Vec<(String, Location)>>>;
    /// The files used lately, the latest first.
    fn recent(&self) -> Fut<Vec<FileEntry>>;
}

/// This PC's own.
pub struct PcSources {
    listing: Rc<dyn Source>,
}

impl PcSources {
    /// Listing through glint-core (`core_bridge::init` must have run).
    #[must_use]
    pub fn new(cx: &App) -> Self {
        Self {
            listing: Rc::new(CoreSource::new(cx.global::<Core>().app.clone())),
        }
    }
}

/// The folders in `location`, as `listing` has them.
pub fn folders_in(listing: &dyn Source, location: &Location, hidden: bool) -> Fut<Option<Vec<(String, Location)>>> {
    let listed = listing.list(location);
    Box::pin(async move {
        let listed = listed.await.ok()?;
        let folders = listed
            .entries
            .iter()
            .filter(|entry| entry.dir && (hidden || !is_hidden(entry)));
        Some(
            folders
                .map(|entry| (entry.name.clone(), Location::from_path(&entry.path)))
                .collect(),
        )
    })
}

impl Sources for PcSources {
    fn pinned(&self) -> Fut<Vec<Location>> {
        Box::pin(async {
            // The shell wants a thread of its own (`in_sta`), and waits for it.
            let pins = spawn_blocking(|| in_sta(pinned)).await;
            let pins = match pins {
                Ok(Ok(Ok(pins))) => pins,
                Ok(Ok(Err(error))) => {
                    glint_core::crash::note(format_args!("couldn't list the pinned folders: {error}"));
                    return Vec::new();
                }
                Ok(Err(_)) | Err(_) => return Vec::new(),
            };
            pins.into_iter()
                .map(|pin| match pin {
                    Pin::Folder(path) => Location::from_path(path),
                    Pin::RecycleBin => Location::Place(Place::RecycleBin),
                })
                .collect()
        })
    }

    fn cloud(&self) -> Fut<Vec<CloudFolder>> {
        Box::pin(async { spawn_blocking(cloud_folders).await.unwrap_or_default() })
    }

    fn folders(&self, location: &Location, hidden: bool) -> Fut<Option<Vec<(String, Location)>>> {
        folders_in(&*self.listing, location, hidden)
    }

    fn recent(&self) -> Fut<Vec<FileEntry>> {
        let listed = self.listing.list(&Location::Place(Place::Recent));
        Box::pin(async move {
            listed
                .await
                .map(|listed| listed.entries.iter().filter(|entry| !entry.dir).cloned().collect())
                .unwrap_or_default()
        })
    }
}

/// Where a provider puts its folder for File Explorer's sidebar: a key per folder, named by a class of its own.
const SHOWN: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace";

/// The folders cloud providers registered for this account and that File Explorer shows, in the registry's order.
fn cloud_folders() -> Vec<CloudFolder> {
    let Ok(shown) = CURRENT_USER.open(SHOWN) else {
        return Vec::new();
    };
    let Ok(classes) = shown.keys() else {
        return Vec::new();
    };
    let mut folders: Vec<CloudFolder> = classes
        .filter_map(|id| {
            let provider = shown.open(&id).ok()?.get_string("").unwrap_or_default();
            let class = CURRENT_USER.open(format!(r"Software\Classes\CLSID\{id}")).ok()?;
            // Hidden from File Explorer's sidebar by its provider or by hand.
            if class.get_u32("System.IsPinnedToNameSpaceTree") != Ok(1) {
                return None;
            }
            let target = class
                .open(r"Instance\InitPropertyBag")
                .and_then(|bag| bag.get_string("TargetFolderPath"))
                .ok();
            cloud_folder(&provider, &class.get_string("").ok()?, target, |name| {
                std::env::var_os(name)
            })
        })
        .collect();
    folders.sort_by_key(|folder| folder.name.to_lowercase());
    folders
}

/// The folder a class stands for: `provider` is what its key says, `title` what File Explorer shows, `target` where it
/// is. `None` for what is no cloud folder: a phone (Files leaves it out too), or a class without a folder.
fn cloud_folder(
    provider: &str,
    title: &str,
    target: Option<String>,
    var: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Option<CloudFolder> {
    if provider.starts_with("CrossDevice!") {
        return None;
    }
    // OneDrive's personal folder is registered as a known folder, without its path; it says it in the environment.
    let personal = title.strip_suffix(" - Personal");
    let path = match target {
        Some(target) => PathBuf::from(target),
        None if title.starts_with("OneDrive") => var("OneDriveConsumer").or_else(|| var("OneDrive"))?.into(),
        None => return None,
    };
    Some(CloudFolder {
        name: personal.unwrap_or(title).to_string(),
        path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn onedrives_personal_folder_is_found_without_a_path_and_named_as_files_names_it() {
        let var = |name: &str| (name == "OneDriveConsumer").then(|| "C:\\Users\\me\\OneDrive".into());
        let folder = cloud_folder("OneDrive - Personal", "OneDrive - Personal", None, var);
        assert_eq!(
            folder,
            Some(CloudFolder {
                name: "OneDrive".into(),
                path: "C:\\Users\\me\\OneDrive".into()
            })
        );
    }

    #[test]
    fn a_provider_with_a_path_keeps_its_name_and_a_phone_is_no_cloud() {
        let none = |_: &str| None;
        let work = cloud_folder("OneDrive - Work", "OneDrive - Work", Some("C:\\W".into()), none);
        assert_eq!(work.map(|folder| folder.name), Some("OneDrive - Work".into()));
        assert_eq!(
            cloud_folder("CrossDevice!!S-1!x", "My phone", Some("C:\\P".into()), none),
            None
        );
        assert_eq!(cloud_folder("Linux", "Linux", None, none), None);
    }
}
