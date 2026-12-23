//! What files say for the properties Windows knows by name (`System.Author`), for the columns of a list.
//!
//! A file's values come from the property handler of its type, a piece of some program's code. One can take its time or
//! never come back, so the files are read on a thread of their own: a file that takes longer than [`PATIENCE`] says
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

/// The properties Windows knows, read once and kept: there are more than a thousand. Empty when Windows doesn't list
/// them, and asked again then.
pub async fn catalog() -> Arc<[Known]> {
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
        read_while(&paths.into(), count, &stop, PATIENCE, &Arc::new(reader))
    })
    .await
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
