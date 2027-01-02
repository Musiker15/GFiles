//! What files say for the properties Windows knows by name (`System.Author`), for the columns of a list.
//!
//! A file's values come from the property handler of its type, a piece of some program's code. One can take its time or
//! never come back, so the files are read on a thread of their own: a file that takes longer than ten seconds says
//! nothing, and another thread goes on with the next.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::threads::spawn_or_note;
use glint_model::entries::attr::{OFFLINE, RECALL_ON_DATA_ACCESS, RECALL_ON_OPEN};
use glint_model::props::{PropId, PropOrder, PropValue};
use glint_win::com::Sta;
pub use glint_win::shell::catalog::Known;
use glint_win::shell::{Properties, PropertyKey, ShownOrder, catalog as windows};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::Duration;

/// How long one file may take.
const PATIENCE: Duration = Duration::from_secs(10);

/// What a file says, a place for each property asked for.
pub type Said = Vec<Option<PropValue>>;

/// Properties that an app adds to those of Windows ([`also`]): the columns of a list, its sorting and its groups treat
/// them alike.
#[derive(Clone, Copy, Debug)]
pub struct Own {
    /// What the names of all of them begin with, and none of Windows'.
    pub prefix: &'static str,
    /// Which there are, called as people read them now.
    pub known: fn() -> Vec<Known>,
    /// Whether they say something in this folder. Asked for each frame: it looks nothing up.
    pub here: fn(&Path) -> bool,
    /// Whether they say something of an item wherever it is listed: among what a search found, and in the Recycle Bin.
    pub everywhere: bool,
    /// What each of these paths says for these properties, as [`read_many`] answers. It is called on a thread that may
    /// wait, with a hundred paths at a time.
    pub read: fn(&[PathBuf], &[PropId], &AtomicBool) -> Vec<Said>,
}

/// How many parts of an app can add some.
const MOST: usize = 4;

static OWN: [OnceLock<Own>; MOST] = [const { OnceLock::new() }; MOST];

fn all() -> impl Iterator<Item = &'static Own> {
    OWN.iter().filter_map(OnceLock::get)
}

/// Adds properties of an app's own, for the whole run. Adding those of one prefix again does nothing. Glint has none.
pub fn also(own: Own) {
    for place in &OWN {
        if place.get_or_init(|| own).prefix == own.prefix {
            return;
        }
    }
}

/// The app's own properties, when `id` is one of them.
#[must_use]
pub fn own(id: PropId) -> Option<&'static Own> {
    all().find(|own| id.name().starts_with(own.prefix))
}

/// The app's own properties that say something in `folder`.
#[must_use]
pub fn own_in(folder: &Path) -> Vec<PropId> {
    let here = all().filter(|own| (own.here)(folder));
    let known: Vec<Known> = here.flat_map(|own| (own.known)()).collect();
    known.iter().filter_map(|known| PropId::new(&known.name)).collect()
}

/// The properties Windows knows, and the app's own ([`also`]).
pub async fn catalog() -> Arc<[Known]> {
    let windows = of_windows().await;
    // Without Windows' none is known to be missing.
    if windows.is_empty() || all().next().is_none() {
        return windows;
    }
    let own = all().flat_map(|own| (own.known)());
    windows.iter().cloned().chain(own).collect()
}

/// The properties Windows knows, read once and kept: there are more than a thousand. Empty when Windows doesn't list
/// them, and asked again then.
async fn of_windows() -> Arc<[Known]> {
    static CATALOG: OnceLock<Arc<[Known]>> = OnceLock::new();
    if let Some(known) = CATALOG.get() {
        return known.clone();
    }
    let read = spawn_blocking(|| {
        let _apartment = Sta::enter().ok()?;
        windows::all().ok()
    });
    match read.await {
        Ok(Some(known)) if !known.is_empty() => CATALOG.get_or_init(|| known.into()).clone(),
        _ => Arc::default(),
    }
}

/// What each of `paths` says for `props`, in their order. Once `stop` is set the rest isn't read, and the answer ends
/// where the reading did. A file whose contents are only online isn't opened: that would fetch it.
///
/// # Errors
///
/// When the task that waits for the files fails.
pub async fn read_many(paths: Vec<PathBuf>, props: Vec<PropId>, stop: Arc<AtomicBool>) -> Result<Vec<Said>, JoinError> {
    spawn_blocking(move || {
        // Each part of the app reads its own, and the files say the rest.
        let mut answers: Vec<(Vec<PropId>, Vec<Said>)> = Vec::new();
        for app in all() {
            let mine = |id: &PropId| own(*id).is_some_and(|own| own.prefix == app.prefix);
            let mine: Vec<PropId> = props.iter().copied().filter(mine).collect();
            if !mine.is_empty() {
                let said = (app.read)(&paths, &mine, &stop);
                answers.push((mine, said));
            }
        }
        let rest: Vec<PropId> = props.iter().copied().filter(|id| own(*id).is_none()).collect();
        if answers.is_empty() {
            return read_from_files(paths, rest, &stop);
        }
        if !rest.is_empty() {
            let said = read_from_files(paths, rest.clone(), &stop);
            answers.push((rest, said));
        }
        merged(&props, answers)
    })
    .await
}

/// What each path says for `props` in their order, out of what each part said for some of them. A path that one of them
/// didn't get to is left out, with those after it.
fn merged(props: &[PropId], answers: Vec<(Vec<PropId>, Vec<Said>)>) -> Vec<Said> {
    let count = answers.iter().map(|(_, said)| said.len()).min().unwrap_or(0);
    let mut paths = vec![vec![None; props.len()]; count];
    for (ids, said) in answers {
        let places: Vec<Option<usize>> = ids.iter().map(|id| props.iter().position(|one| one == id)).collect();
        for (path, said) in paths.iter_mut().zip(said) {
            for (place, value) in places.iter().zip(said) {
                if let Some(slot) = place.and_then(|place| path.get_mut(place)) {
                    *slot = value;
                }
            }
        }
    }
    paths
}

/// What the files say of themselves.
fn read_from_files(paths: Vec<PathBuf>, props: Vec<PropId>, stop: &Arc<AtomicBool>) -> Vec<Said> {
    let count = props.len();
    let reader = move || -> Reader {
        // The keys are looked up, and the files opened, in the apartment of the thread that reads.
        let apartment = Sta::enter();
        let keys: Vec<_> = props.iter().map(|id| PropertyKey::by_name(id.name())).collect();
        Box::new(move |path| {
            let properties = apartment.as_ref().ok().and_then(|_| Properties::of(path).ok());
            let said = |key: &Option<PropertyKey>| properties.as_ref()?.shown((*key)?).map(|shown| value(&shown));
            keys.iter().map(said).collect()
        })
    };
    read_while(&paths.into(), count, stop, PATIENCE, &Arc::new(reader))
}

/// Reads one file's values.
type Reader = Box<dyn Fn(&Path) -> Said>;

/// Reads `paths` one after the other with the reader that `make` gives each thread, until `stop` is set.
fn read_while<M>(
    paths: &Arc<[PathBuf]>,
    props: usize,
    stop: &Arc<AtomicBool>,
    patience: Duration,
    make: &Arc<M>,
) -> Vec<Said>
where
    M: Fn() -> Reader + Send + Sync + 'static,
{
    let mut read: Vec<Said> = Vec::with_capacity(paths.len());
    while read.len() < paths.len() && !stop.load(Ordering::Relaxed) {
        let (send, receive) = mpsc::channel();
        let (paths_there, stop_there, make, from) = (paths.clone(), stop.clone(), make.clone(), read.len());
        spawn_or_note("glint-properties", move || {
            let read = make();
            for path in paths_there.iter().skip(from) {
                if stop_there.load(Ordering::Relaxed) {
                    return;
                }
                let said = if is_here(path) { read(path) } else { vec![None; props] };
                // Nobody waits for a thread that took too long.
                if send.send(said).is_err() {
                    return;
                }
            }
        });
        while read.len() < paths.len() {
            match receive.recv_timeout(patience) {
                Ok(said) => read.push(said),
                // The file it is at took too long, or brought its thread down: it says nothing, and the next thread
                // goes on after it. A thread that stopped because it was told to leaves it unread.
                Err(_) if stop.load(Ordering::Relaxed) => break,
                Err(_) => {
                    read.push(vec![None; props]);
                    break;
                }
            }
        }
    }
    read
}

/// Whether what `path` holds is on this PC, so that opening it fetches nothing.
fn is_here(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .is_ok_and(|found| found.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) == 0)
}

/// `text` for a row of a list: with its line breaks as spaces.
fn one_line(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    lines.join(" ")
}

fn value(shown: &glint_win::shell::Shown) -> PropValue {
    PropValue {
        text: one_line(&shown.text).into(),
        order: match shown.order {
            ShownOrder::Number(number) => PropOrder::Number(number),
            ShownOrder::Time(at) => PropOrder::Time(at),
            ShownOrder::Text => PropOrder::Text,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// A folder of its own with files `0` to `count`, gone afterwards.
    struct Files(PathBuf, Arc<[PathBuf]>);

    impl Files {
        fn new(name: &str, count: usize) -> Self {
            let folder = std::env::temp_dir().join(format!("glint-props-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&folder).expect("the folder is made");
            let paths = (0..count).map(|i| folder.join(i.to_string())).collect::<Arc<[_]>>();
            for path in paths.iter() {
                std::fs::write(path, "words").expect("the file is written");
            }
            Self(folder, paths)
        }
    }

    impl Drop for Files {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn name_of(path: &Path) -> String {
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_string()
    }

    /// A reader that says each file's name, notes it in `seen`, and does `also` first.
    fn names(
        seen: &Arc<Mutex<Vec<String>>>,
        also: impl Fn(&str) + Clone + Send + Sync + 'static,
    ) -> Arc<impl Fn() -> Reader + Send + Sync + 'static> {
        let seen = seen.clone();
        Arc::new(move || -> Reader {
            let (seen, also) = (seen.clone(), also.clone());
            Box::new(move |path| {
                let name = name_of(path);
                if let Ok(mut seen) = seen.lock() {
                    seen.push(name.clone());
                }
                also(&name);
                vec![Some(PropValue {
                    text: name.into(),
                    order: PropOrder::Text,
                })]
            })
        })
    }

    fn texts(read: &[Said]) -> Vec<Option<&str>> {
        read.iter()
            .map(|said| said[0].as_ref().map(|value| &*value.text))
            .collect()
    }

    const LONG: Duration = Duration::from_secs(60);

    #[test]
    fn a_text_of_several_lines_is_one_in_a_row() {
        let shown = glint_win::shell::Shown {
            text: "first\r\n\r\nsecond\nthird".into(),
            order: ShownOrder::Text,
        };
        assert_eq!(&*value(&shown).text, "first second third");
    }

    #[test]
    fn an_apps_own_properties_stand_beside_windows_ones() {
        const NAME: &str = "Tests.Own.Length";
        also(Own {
            prefix: "Tests.Own.",
            known: || {
                vec![Known {
                    name: NAME.into(),
                    label: "Length of the name".into(),
                    width: 80.,
                    time: false,
                }]
            },
            here: |folder| folder.ends_with("own"),
            everywhere: false,
            read: |paths, props, _| {
                let value = |path: &PathBuf| PropValue {
                    text: name_of(path).len().to_string().into(),
                    order: PropOrder::Text,
                };
                let all = paths.iter().map(|path| vec![Some(value(path)); props.len()]);
                all.collect()
            },
        });
        // Another part of the app has some too, and adding them again changes nothing.
        for _ in 0..2 {
            also(Own {
                prefix: "Tests.Other.",
                known: || {
                    vec![Known {
                        name: "Tests.Other.One".into(),
                        label: "One".into(),
                        width: 80.,
                        time: false,
                    }]
                },
                here: |_| false,
                everywhere: true,
                read: |paths, props, _| {
                    let value = PropValue {
                        text: "other".into(),
                        order: PropOrder::Text,
                    };
                    vec![vec![Some(value); props.len()]; paths.len()]
                },
            });
        }
        assert_eq!(all().count(), 2);
        let id = |name| PropId::new(name).expect("a name");
        assert_eq!(own_in(Path::new("C:\\own")), [id(NAME)]);
        assert_eq!(own_in(Path::new("C:\\other")), []);
        let files = Files::new("own", 2);
        let props = [
            id("Tests.Other.One"),
            id("System.Size"),
            id(NAME),
            id("Nothing.Like.This"),
        ];
        let read = crate::host::async_runtime::block_on(read_many(files.1.to_vec(), props.to_vec(), Arc::default()));
        let read = read.expect("the files are read");
        assert_eq!(read.len(), 2);
        // In the order they were asked for.
        let texts: Vec<_> = read[0]
            .iter()
            .map(|value| value.as_ref().map(|value| &*value.text))
            .collect();
        assert!(
            matches!(texts[..], [Some("other"), Some(size), Some("1"), None] if size != "1"),
            "{texts:?}"
        );
        let known = crate::host::async_runtime::block_on(catalog());
        assert!(known.iter().any(|known| known.name == NAME) && known.len() > 100);
    }

    #[test]
    fn an_online_file_is_never_opened() {
        let files = Files::new("online", 3);
        glint_win::files::set_attributes(&files.1[1], OFFLINE).expect("a file can be marked so");
        let seen = Arc::default();
        let read = read_while(&files.1, 1, &Arc::default(), LONG, &names(&seen, |_| {}));
        assert_eq!(texts(&read), [Some("0"), None, Some("2")]);
        assert_eq!(*seen.lock().expect("the names"), ["0", "2"]);
    }

    #[test]
    fn a_handler_that_hangs_costs_one_file() {
        let files = Files::new("hangs", 4);
        let seen = Arc::default();
        let (release, held) = mpsc::channel::<()>();
        let held = Arc::new(Mutex::new(held));
        let hang = move |name: &str| {
            if name == "1" {
                let _ = held.lock().map(|held| held.recv());
            }
        };
        let patience = Duration::from_millis(500);
        let read = read_while(&files.1, 1, &Arc::default(), patience, &names(&seen, hang));
        assert_eq!(texts(&read), [Some("0"), None, Some("2"), Some("3")]);
        assert_eq!(*seen.lock().expect("the names"), ["0", "1", "2", "3"], "each once");
        drop(release);
    }

    #[test]
    fn a_handler_that_brings_its_thread_down_costs_one_file() {
        let files = Files::new("panics", 3);
        let fall = |name: &str| assert!(name != "1", "this file brings the thread down");
        let read = read_while(&files.1, 1, &Arc::default(), LONG, &names(&Arc::default(), fall));
        assert_eq!(texts(&read), [Some("0"), None, Some("2")]);
    }

    #[test]
    fn told_to_stop_it_leaves_the_rest_unread() {
        let files = Files::new("stops", 50);
        let stop = Arc::new(AtomicBool::new(false));
        let seen = Arc::default();
        let there = stop.clone();
        let also = move |name: &str| {
            if name == "3" {
                there.store(true, Ordering::Relaxed);
            }
        };
        let read = read_while(&files.1, 1, &stop, LONG, &names(&seen, also));
        assert!(read.len() <= 4, "{}", read.len());
        assert!(
            texts(&read).iter().all(Option::is_some),
            "what wasn't read isn't said to be empty"
        );
        assert_eq!(seen.lock().expect("the names").len(), 4);
    }

    #[test]
    fn a_real_file_says_what_windows_reads_in_it() {
        let system = std::env::var_os("SystemRoot").expect("Windows says where it is");
        let system = Path::new(&system);
        let paths = vec![system.join("System32").join("notepad.exe"), system.join("no such file")];
        let props =
            ["System.Size", "Nothing.Like.This", "System.Company"].map(|name| PropId::new(name).expect("a name"));
        let read = crate::host::async_runtime::block_on(read_many(paths, props.to_vec(), Arc::default()));
        let read = read.expect("the files are read");
        assert!(matches!(&read[0][0], Some(value) if matches!(value.order, PropOrder::Number(size) if size > 0.)));
        assert!(read[0][1].is_none() && read[0][2].is_some());
        assert_eq!(read[1], [None, None, None]);
        let known = crate::host::async_runtime::block_on(catalog());
        assert!(known.iter().any(|known| known.name == "System.Author"));
    }
}
