//! What the sidebar and the home page show that Glint's explorer doesn't hold: Windows' pinned folders, the cloud
//! providers' folders, the libraries, the folders in a folder, the files used lately and those with a tag. All of it is
//! read off the UI thread; a source that never answers leaves its part of the view empty and holds nothing up.

use async_channel::Receiver;
use fg_properties::LibraryFile;
use glint_core::host::async_runtime::spawn_blocking;
use glint_core::shell::in_sta;
use glint_explorer::core_bridge::{self, Core};
use glint_explorer::explorer::{self, CoreSource, Fut, Source};
use glint_explorer::platform::file_dialog;
use glint_index::client::{Cancel, PathEvent, search_paths_until};
use glint_index::proto::{SearchAnswer, SearchMatching, SearchRequest};
use glint_kit::kit::prelude::App;
use glint_kit::t;
use glint_model::entries::{FileEntry, LeftOut, shows};
use glint_model::file_dialog::Wants;
use glint_model::location::{Location, Place};
use glint_win::com::Sta;
use glint_win::shell::home::{self, Pin, pinned};
use glint_win::shell::network::{self, Device};
use std::collections::HashMap;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use windows_registry::CURRENT_USER;

/// Reads that run, each by a name: a drive that never answers has one waiting on it, not one more with each try.
#[derive(Default)]
pub struct Turns {
    /// Those that run, and whether they are to run once more.
    running: HashMap<String, bool>,
}

impl Turns {
    /// Whether `name` may be read now. If it is being read, it is read once more after that.
    pub fn begin(&mut self, name: &str) -> bool {
        if let Some(again) = self.running.get_mut(name) {
            *again = true;
            return false;
        }
        self.running.insert(name.to_owned(), false);
        true
    }

    /// `name` was read. Whether that is to be done again.
    pub fn end(&mut self, name: &str) -> bool {
        self.running.remove(name).unwrap_or_default()
    }
}

/// Whether several files can be opened at once: not in a window that answers a program's dialog, unless it takes several.
#[must_use]
pub fn opens_all(cx: &App) -> bool {
    file_dialog::asked(cx).is_none_or(|asked| matches!(asked.wants, Wants::Open { several: true }))
}

/// Whether `entry` is one to open. In a window that answers a program's dialog that is what the dialog asks for.
#[must_use]
pub fn can_open(entry: &FileEntry, cx: &App) -> bool {
    explorer::explorer(cx)
        .read(cx)
        .choosing()
        .is_none_or(|choosing| choosing.lists(entry))
}

/// A cloud provider's folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudFolder {
    /// What the provider calls it.
    pub name: String,
    /// Where it is on disk. `None` for `OneDrive` while nobody is signed in.
    pub path: Option<PathBuf>,
    /// It is `OneDrive`'s, which could take care of it and doesn't run for it.
    pub off: bool,
}

/// A library of Windows, which has at least one folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryPlace {
    /// What Windows calls it.
    pub name: String,
    /// The file that holds it.
    pub file: PathBuf,
    /// The folder that gets what is saved in it, or its first.
    pub folder: Location,
    /// All its folders by name.
    pub folders: Vec<(String, Location)>,
}

/// The files with a tag, as far as they are known.
#[derive(Clone, Debug, Default)]
pub struct Marked {
    /// The files, the latest first.
    pub entries: Vec<FileEntry>,
    /// Whether the drives could be asked. They can't while instant search doesn't run, is of an older version or is
    /// still reading them; nothing else is asked then, as it would read whole drives.
    pub complete: bool,
}

/// Where the sidebar and the home page read from: Windows in the app, a fake in tests.
pub trait Sources {
    /// What is pinned to Quick access, in File Explorer's order.
    /// `None` when Windows can't say.
    fn pinned(&self) -> Fut<Option<Vec<Location>>>;
    /// Pins `place` to Quick access, or takes it out. The folder stays either way.
    fn pin(&self, place: &Location, on: bool) -> Fut<Result<(), String>>;
    /// The cloud folders File Explorer shows beside the drives.
    fn cloud(&self) -> Fut<Vec<CloudFolder>>;
    /// Starts `OneDrive`: without a window for someone who is `signed_in`, otherwise it asks for the sign-in.
    fn start_one_drive(&self, signed_in: bool) -> Fut<Result<(), String>>;
    /// The libraries File Explorer shows at its side, by name.
    fn libraries(&self) -> Fut<Vec<LibraryPlace>>;
    /// The folders in `location`, by name, hidden ones with `hidden` only. `None` when it can't be listed.
    fn folders(&self, location: &Location, hidden: bool) -> Fut<Option<Vec<(String, Location)>>>;
    /// The files used lately, the latest first.
    fn recent(&self) -> Fut<Vec<FileEntry>>;
    /// Empties the list of those files, which is Windows' own. The files stay.
    fn clear_recent(&self) -> Fut<Result<(), String>>;
    /// The `most` latest of what `query` finds on every drive, hidden files with `hidden` only. The search ends when
    /// the answer isn't waited for any more. Nothing comes from below a folder that `exclude` names.
    fn marked(&self, query: &str, most: usize, hidden: bool, exclude: Vec<String>) -> Fut<Marked>;
    /// Looks for the computers and devices on the network, and gives each as it answers, or why it can't look. It is done
    /// when nothing more can come, and stops with the next one once nobody listens.
    fn devices(&self) -> Receiver<Result<Device, String>>;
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
        let left_out = LeftOut::now();
        let folders = listed.entries.iter();
        let folders = folders.filter(|entry| entry.dir && shows(entry, hidden, left_out));
        Some(
            folders
                .map(|entry| (entry.name.clone(), Location::from_path(&entry.path)))
                .collect(),
        )
    })
}

impl Sources for PcSources {
    fn pinned(&self) -> Fut<Option<Vec<Location>>> {
        Box::pin(async {
            // The shell wants a thread of its own (`in_sta`), and waits for it.
            let pins = spawn_blocking(|| in_sta(pinned)).await;
            let pins = match pins {
                Ok(Ok(Ok(pins))) => pins,
                Ok(Ok(Err(error))) => {
                    glint_core::crash::note(format_args!("couldn't list the pinned folders: {error}"));
                    return None;
                }
                Ok(Err(_)) | Err(_) => return None,
            };
            let pins = pins.into_iter().map(|pin| match pin {
                Pin::Folder(path) => Location::from_path(path),
                Pin::RecycleBin => Location::Place(Place::RecycleBin),
            });
            Some(pins.collect())
        })
    }

    fn cloud(&self) -> Fut<Vec<CloudFolder>> {
        Box::pin(async { spawn_blocking(cloud_folders).await.unwrap_or_default() })
    }

    fn start_one_drive(&self, signed_in: bool) -> Fut<Result<(), String>> {
        Box::pin(async move {
            let started = spawn_blocking(move || {
                let program =
                    fg_actions::one_drive().ok_or_else(|| t!("OneDrive isn't installed any more.").to_string())?;
                fg_actions::start_one_drive(&program, signed_in).map_err(|error| error.to_string())
            });
            started.await.unwrap_or_else(|error| Err(error.to_string()))
        })
    }

    fn libraries(&self) -> Fut<Vec<LibraryPlace>> {
        Box::pin(async {
            let found = spawn_blocking(fg_properties::libraries).await;
            let found = found.unwrap_or_else(|error| Err(std::io::Error::other(error)));
            found
                .inspect_err(|error| glint_core::crash::note(format_args!("couldn't list the libraries: {error}")))
                .unwrap_or_default()
                .into_iter()
                .filter_map(library_place)
                .collect()
        })
    }

    fn pin(&self, place: &Location, on: bool) -> Fut<Result<(), String>> {
        let pin = match place {
            Location::Disk(path) => Pin::Folder(path.clone()),
            Location::Place(Place::RecycleBin) => Pin::RecycleBin,
            Location::Place(_) | Location::Archive { .. } | Location::Device(_) => {
                return Box::pin(std::future::ready(Err(place.text().into_owned())));
            }
        };
        Box::pin(async move {
            let act = move || in_sta(move || if on { home::pin(&pin) } else { home::unpin(&pin) });
            match spawn_blocking(act).await {
                Ok(Ok(done)) => done.map_err(|error| error.to_string()),
                Ok(Err(error)) => Err(error.to_string()),
                Err(error) => Err(error.to_string()),
            }
        })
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

    fn clear_recent(&self) -> Fut<Result<(), String>> {
        let clearing = core_bridge::call(glint_core::recent::recent_clear());
        Box::pin(async move { clearing.await.map_err(|error| error.to_string()) })
    }

    fn marked(&self, query: &str, most: usize, hidden: bool, exclude: Vec<String>) -> Fut<Marked> {
        let request = SearchRequest {
            query: query.to_string(),
            roots: Vec::new(),
            hidden,
            exclude,
            max_results: Some(MOST_MARKED),
            matching: SearchMatching::default(),
            answer: SearchAnswer::default(),
        };
        let until = Until(Arc::default());
        let cancel = until.0.clone();
        let asking = spawn_blocking(move || ask_index(request, most, &cancel));
        Box::pin(async move {
            let _until = until;
            asking.await.unwrap_or_default()
        })
    }

    fn devices(&self) -> Receiver<Result<Device, String>> {
        let (tell, heard) = async_channel::unbounded();
        let failed = tell.clone();
        let look = move || -> Result<(), String> {
            let _apartment = Sta::enter().map_err(|error| error.to_string())?;
            network::devices(|device| match tell.try_send(Ok(device)) {
                Ok(()) => ControlFlow::Continue(()),
                Err(_) => ControlFlow::Break(()),
            })
            .map_err(|error| error.to_string())
        };
        // A thread of its own: it waits for half a minute, and the shell wants one it can have for itself.
        let started = std::thread::Builder::new().name("network".into()).spawn({
            let failed = failed.clone();
            move || {
                if let Err(error) = look() {
                    glint_core::crash::note(format_args!("couldn't look through the network: {error}"));
                    failed.try_send(Err(error)).ok();
                }
            }
        });
        if let Err(error) = started {
            failed.try_send(Err(error.to_string())).ok();
        }
        heard
    }
}

fn library_place(library: LibraryFile) -> Option<LibraryPlace> {
    let folder = library
        .shows
        .default
        .as_ref()
        .or_else(|| library.shows.folders.first())?;
    let named = |folder: &PathBuf| {
        let location = Location::from_path(folder);
        let name = folder.file_name().map(|name| name.display().to_string());
        (name.unwrap_or_else(|| location.text().into_owned()), location)
    };
    Some(LibraryPlace {
        name: library.name,
        file: library.path,
        folder: Location::from_path(folder),
        folders: library.shows.folders.iter().map(named).collect(),
    })
}

/// How many files with a tag are looked at for the latest ones: the index has them in an order of its own.
const MOST_MARKED: usize = 5000;

/// Ends its search when it goes.
struct Until(Arc<Cancel>);

impl Drop for Until {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

/// Asks instant search, and nothing else, on every drive it has read.
fn ask_index(mut request: SearchRequest, most: usize, cancel: &Cancel) -> Marked {
    let Some(roots) = ready_drives() else {
        return Marked::default();
    };
    request.roots = roots;
    let (mut entries, mut complete) = (Vec::new(), false);
    let asked = search_paths_until(&request, cancel, |event| {
        match event {
            PathEvent::Plan { .. } => {}
            PathEvent::Hits(hits) => entries.extend(
                hits.into_iter()
                    .map(|hit| core_bridge::file_entry(hit.into(), "", None)),
            ),
            PathEvent::Done { .. } => complete = true,
        }
        true
    });
    if asked.is_err() || !complete {
        return Marked::default();
    }
    Marked {
        entries: latest(entries, most),
        complete,
    }
}

/// The drives the index has read, `C:\\` and so on. None while it can't answer for any, or not as this version asks.
fn ready_drives() -> Option<Vec<String>> {
    drives_with_tags(glint_index::client::status().ok()?)
}

/// The drives of an index with this `status` whose tags it can name.
fn drives_with_tags(status: glint_index::proto::Status) -> Option<Vec<String>> {
    // A portable copy's own index knows no tags.
    if status.own || glint_index::update::newer(glint_index::VERSION, &status.version) {
        return None;
    }
    let ready = status
        .volumes
        .into_iter()
        .filter(|volume| volume.state == glint_core::index::VolumeState::Ready);
    let roots: Vec<String> = ready.map(|volume| format!("{}\\", volume.volume)).collect();
    (!roots.is_empty()).then_some(roots)
}

/// The `most` latest of `entries`, the latest first.
fn latest(mut entries: Vec<FileEntry>, most: usize) -> Vec<FileEntry> {
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.modified));
    entries.truncate(most);
    entries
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
    let can_start = fg_actions::one_drive().is_some();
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
            let title = class.get_string("").ok()?;
            let folder = cloud_folder(&provider, &title, target, can_start, |name| match name {
                PERSONAL => personal_folder(fg_actions::personal_folder(), fg_actions::says_folders(), || {
                    std::env::var_os(name).map(PathBuf::from)
                }),
                _ => std::env::var_os(name).map(PathBuf::from),
            })?;
            let off = is_off(&title, folder.path.as_deref(), can_start, fg_actions::takes_care_of);
            Some(CloudFolder { off, ..folder })
        })
        .collect();
    folders.sort_by_key(|folder| folder.name.to_lowercase());
    folders
}

/// What `OneDrive`'s classes are called first, and the part of the environment that has the folder of a personal account.
const ONE_DRIVE: &str = "OneDrive";
const PERSONAL: &str = "OneDriveConsumer";

/// The folder of the personal account: what `OneDrive` says, or the environment if it doesn't say any (`says`). The
/// environment has the folder of an account that was signed out since this app started.
fn personal_folder(said: Option<PathBuf>, says: bool, env: impl FnOnce() -> Option<PathBuf>) -> Option<PathBuf> {
    said.or_else(|| env().filter(|_| !says))
}

/// Whether the folder at `path` that is called `title` is `OneDrive`'s, could be taken care of (`can_start`) and isn't.
fn is_off(title: &str, path: Option<&Path>, can_start: bool, takes_care_of: impl Fn(&Path) -> bool) -> bool {
    can_start && title.starts_with(ONE_DRIVE) && !path.is_some_and(takes_care_of)
}

/// The folder a class stands for: `provider` is what its key says, `title` what File Explorer shows, `target` where it
/// is. `None` for what is no cloud folder: a phone (Files leaves it out too), or a class without a folder. `OneDrive`
/// without one is there nevertheless when it can be started (`can_start`), and asks for the sign-in then.
fn cloud_folder(
    provider: &str,
    title: &str,
    target: Option<String>,
    can_start: bool,
    var: impl Fn(&str) -> Option<PathBuf>,
) -> Option<CloudFolder> {
    if provider.starts_with("CrossDevice!") {
        return None;
    }
    // OneDrive's personal folder is registered as a known folder, without its path.
    let personal = title.strip_suffix(" - Personal");
    let path = match target {
        Some(target) => Some(PathBuf::from(target)),
        None if !title.starts_with(ONE_DRIVE) => return None,
        None => match var(PERSONAL) {
            Some(folder) => Some(folder),
            // Before the first sign-in it says a folder too, which nothing takes care of.
            None if can_start => None,
            None => Some(var("OneDrive")?),
        },
    };
    Some(CloudFolder {
        name: personal.unwrap_or(title).to_string(),
        path,
        off: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_service_is_asked_for_tags() {
        let status = |own| glint_index::proto::Status {
            version: glint_index::VERSION.into(),
            volumes: vec![glint_index::proto::VolumeStatus {
                volume: "C:".into(),
                state: glint_core::index::VolumeState::Ready,
                ..Default::default()
            }],
            own,
        };
        assert_eq!(drives_with_tags(status(false)), Some(vec!["C:\\".into()]));
        assert_eq!(drives_with_tags(status(true)), None, "a copy's own index knows none");
    }

    #[test]
    fn one_read_waits_on_a_drive_and_one_more_comes_after_it() {
        let mut turns = Turns::default();
        assert!(turns.begin("X:"));
        assert!(!turns.begin("X:") && !turns.begin("X:"), "it is still asked");
        assert!(turns.begin("Y:"), "another one answers");
        assert!(turns.end("X:"), "something changed meanwhile");
        assert!(turns.begin("X:") && !turns.end("X:"));
        assert!(!turns.end("Y:"));
    }

    #[test]
    fn onedrives_personal_folder_is_found_without_a_path_and_named_as_files_names_it() {
        let var = |name: &str| (name == "OneDriveConsumer").then(|| "C:\\Users\\me\\OneDrive".into());
        let folder = cloud_folder("OneDrive - Personal", "OneDrive - Personal", None, true, var);
        assert_eq!(
            folder,
            Some(CloudFolder {
                name: "OneDrive".into(),
                path: Some("C:\\Users\\me\\OneDrive".into()),
                off: false,
            })
        );
    }

    #[test]
    fn onedrive_without_an_account_is_there_only_where_it_can_be_started() {
        let default = |name: &str| (name == "OneDrive").then(|| PathBuf::from("C:\\Users\\me\\OneDrive"));
        let path = |can_start: bool, var: &dyn Fn(&str) -> Option<PathBuf>| {
            cloud_folder("OneDrive", "OneDrive", None, can_start, var).map(|folder| folder.path)
        };
        assert_eq!(path(true, &default), Some(None), "it asks for the sign-in");
        // Without the program its folder is one like any other.
        assert_eq!(path(false, &default), Some(default("OneDrive")));
        assert_eq!(path(false, &|_| None), None);
        // Another provider without a folder is none.
        assert_eq!(cloud_folder("Proton", "Proton", None, true, default), None);
    }

    #[test]
    fn only_onedrive_can_be_off_and_only_where_it_can_be_started() {
        let at = Some(Path::new("C:\\x"));
        assert!(is_off("OneDrive - Work", at, true, |_| false));
        assert!(!is_off("OneDrive - Work", at, true, |_| true));
        assert!(
            !is_off("OneDrive - Work", at, false, |_| false),
            "there is no program for it"
        );
        assert!(
            !is_off("Proton Drive", at, true, |_| false),
            "nothing is known of another one"
        );
        assert!(is_off("OneDrive", None, true, |_| true), "nobody is signed in");
    }

    #[test]
    fn the_environment_says_the_personal_folder_only_where_onedrive_doesnt() {
        let (new, old) = (PathBuf::from("D:\\New"), PathBuf::from("C:\\Old"));
        let env = || Some(old.clone());
        assert_eq!(personal_folder(Some(new.clone()), true, env), Some(new));
        assert_eq!(personal_folder(None, true, env), None, "it was signed out");
        assert_eq!(personal_folder(None, false, env), Some(old.clone()));
    }

    #[test]
    fn the_latest_files_of_a_tag_come_first_and_only_so_many() {
        let file = |name: &str, modified| explorer::fake::file("C:\\x", name, 1, modified);
        let found = latest(vec![file("old", 1), file("new", 9), file("middle", 5)], 2);
        let names: Vec<&str> = found.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["new", "middle"]);
    }

    #[test]
    fn a_provider_with_a_path_keeps_its_name_and_a_phone_is_no_cloud() {
        let none = |_: &str| None;
        let work = cloud_folder("OneDrive - Work", "OneDrive - Work", Some("C:\\W".into()), true, none);
        assert_eq!(work.map(|folder| folder.name), Some("OneDrive - Work".into()));
        assert_eq!(
            cloud_folder("CrossDevice!!S-1!x", "My phone", Some("C:\\P".into()), true, none),
            None
        );
        assert_eq!(cloud_folder("Linux", "Linux", None, true, none), None);
    }
}
