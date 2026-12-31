//! Folders that other programs open, on Windows' virtual desktops: they come to the window on the desktop in front, or to
//! a new one there, and not to one on another desktop, which would take the person there.

use fg_views::choices::{Chosen, choices};
use fg_views::tab_bar;
use glint_core::profile;
use glint_explorer::platform::launch::{self, Elsewhere, Request};
use glint_explorer::platform::secondary::{self, SecondaryWindow};
use glint_kit::kit::prelude::*;
use glint_model::location::Location;
use glint_win::virtual_desktop;
use glint_win::window::{Hwnd, allow_to_front, each_top_level};
use std::ops::ControlFlow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Whether the settings want it. Process-wide, as it is asked off the UI thread.
static WANTED: AtomicBool = AtomicBool::new(false);
/// Where folders went that other windows took, the last ones at the end. Process-wide, as each request is looked at on a
/// thread of its own.
static SENT: Mutex<Vec<Sent>> = Mutex::new(Vec::new());
/// How long an app may take to ask for an item in a folder that it opened.
const ASKS_WITHIN: Duration = Duration::from_secs(60);
/// How long a window that was started may take to show itself.
const SHOWS_WITHIN: Duration = Duration::from_secs(10);

/// Folders that another window took.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Sent {
    /// The process of that window.
    window: u32,
    /// The folders, as they were asked for.
    folders: Vec<String>,
    /// Whether it was started for them.
    started: bool,
    at: Instant,
}

/// Where the first window is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum First {
    #[default]
    Here,
    /// On another desktop.
    Away,
    /// In the tray, on none.
    Hidden,
}

/// The windows of this copy and the desktops they are on.
trait Desktops {
    /// Where the first window is.
    fn first(&self) -> First;
    /// The further window used last of those on the desktop in front, by its process.
    fn window_here(&self) -> Option<u32>;
    /// Whether the window of that process has shown itself, on whatever desktop.
    fn has_appeared(&self, window: u32) -> bool;
    /// Starts a window on `folder`, which opens on the desktop in front, and gives its process.
    fn start(&self, folder: &Location) -> Option<u32>;
    /// Gives `request` to the window of that process: whether it took it.
    fn hand(&self, window: u32, request: &Request) -> bool;
}

/// Those of this PC.
struct Pc;

impl Desktops for Pc {
    fn first(&self) -> First {
        match launch::main_window() {
            Some(window) if !window.is_visible() => First::Hidden,
            Some(window) if virtual_desktop::is_on_current(window) == Some(false) => First::Away,
            _ => First::Here,
        }
    }

    fn window_here(&self) -> Option<u32> {
        let own = std::process::id();
        let mut windows: Vec<(Hwnd, u32)> = Vec::new();
        each_top_level(|window| {
            let process = window.process_id();
            if process != own && window.is_visible() && launch::is_window_of_ours(process) {
                windows.push((window, process));
            }
            ControlFlow::Continue(())
        });
        let here = |(window, _): &(Hwnd, u32)| virtual_desktop::is_on_current(*window) == Some(true);
        windows.into_iter().find(here).map(|(_, process)| process)
    }

    fn has_appeared(&self, window: u32) -> bool {
        let mut found = false;
        each_top_level(|one| {
            found = one.process_id() == window && one.is_visible();
            if found {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        });
        found
    }

    fn start(&self, folder: &Location) -> Option<u32> {
        let window = SecondaryWindow {
            folder: tab_bar::asked_for(folder),
            at: None,
            size: None,
            main: Some(std::process::id()),
        };
        let started = std::env::current_exe().and_then(|exe| {
            std::process::Command::new(exe)
                .args(profile::own_argument())
                .args(secondary::command_line(&window))
                .spawn()
        });
        match started {
            Ok(process) => {
                // What asked for the folder let this process bring a window to the front, not that one.
                allow_to_front(process.id());
                Some(process.id())
            }
            Err(error) => {
                glint_core::crash::note(format_args!("no window on this desktop: {error}"));
                None
            }
        }
    }

    fn hand(&self, window: u32, request: &Request) -> bool {
        launch::hand_to_window(window, request)
    }
}

/// Takes `request` to a window on the desktop in front, where the first one isn't there, and gives back what is left for
/// that. What an app asks of folders that went to another window (`sent`) follows them.
fn take(desktops: &dyn Desktops, sent: &mut Vec<Sent>, request: Request) -> Option<Request> {
    sent.retain(|one| one.at.elapsed() < ASKS_WITHIN);
    if request.open.is_empty() {
        let has = |sent: &&Sent| request.reveal.iter().all(|target| sent.folders.contains(&target.path));
        let window = sent.iter().rev().filter(|_| !request.reveal.is_empty()).find(has);
        let taken = window.is_some_and(|sent| desktops.hand(sent.window, &request));
        return (!taken).then_some(request);
    }
    let folders: Vec<String> = request.open.iter().map(|target| target.path.clone()).collect();
    let went = folders.clone();
    let left = open(desktops, sent, request, folders);
    if left.is_some() {
        // They are in the first window now, whatever window had them before.
        for one in sent {
            one.folders.retain(|folder| !went.contains(folder));
        }
    }
    left
}

/// [`take`] for `request` with these `folders` to open.
fn open(desktops: &dyn Desktops, sent: &mut Vec<Sent>, mut request: Request, folders: Vec<String>) -> Option<Request> {
    let first = desktops.first();
    if request.quick_search || first == First::Here {
        return Some(request);
    }
    let open = Request {
        open: request.open.clone(),
        ..Request::default()
    };
    // One that was just started for the folder before isn't to be seen yet.
    let starting = || {
        let last = sent.iter().rev().find(|sent| sent.started)?;
        let soon = last.at.elapsed() < SHOWS_WITHIN && !desktops.has_appeared(last.window);
        soon.then_some(last.window)
    };
    let here = desktops.window_here().or_else(starting);
    if let Some(window) = here
        && desktops.hand(window, &open)
    {
        sent.push(Sent {
            window,
            folders,
            started: false,
            at: Instant::now(),
        });
        return None;
    }
    if first == First::Hidden {
        // It comes out of the tray here.
        return Some(request);
    }
    let mut targets = open.open.into_iter();
    let first = targets.next()?;
    let Some(window) = desktops.start(&Location::parse(&first.path)) else {
        return Some(request);
    };
    sent.push(Sent {
        window,
        folders,
        started: true,
        at: Instant::now(),
    });
    // It starts on the first folder. What is selected there and the other folders come after.
    let more = Request {
        open: targets.collect(),
        reveal: first.select.is_some().then_some(first).into_iter().collect(),
        ..Request::default()
    };
    if more == Request::default() || desktops.hand(window, &more) {
        return None;
    }
    // It doesn't answer: the rest opens in the first window after all.
    request.open = more.open;
    request.reveal = more.reveal;
    Some(request)
}

/// Has folders open on the desktop in front from now on, while the settings say so.
pub(crate) fn follow(cx: &mut App) {
    let look = |cx: &mut App| WANTED.store(choices(cx).same_desktop, Ordering::Relaxed);
    look(cx);
    cx.observe_global::<Chosen>(look).detach();
    cx.set_global(Elsewhere(|request| {
        if WANTED.load(Ordering::Relaxed) {
            let mut sent = SENT.lock().unwrap_or_else(PoisonError::into_inner);
            take(&Pc, &mut sent, request)
        } else {
            Some(request)
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_explorer::platform::launch::Target;
    use gpui_kit::TestAppContext;
    use std::cell::RefCell;

    /// Windows that aren't there, and what they were asked for.
    #[derive(Default)]
    struct Stage {
        first: First,
        here: Option<u32>,
        appeared: bool,
        starts: Option<u32>,
        deaf: bool,
        started: RefCell<Vec<Location>>,
        handed: RefCell<Vec<(u32, Request)>>,
    }

    impl Desktops for Stage {
        fn first(&self) -> First {
            self.first
        }

        fn has_appeared(&self, _: u32) -> bool {
            self.appeared
        }

        fn window_here(&self) -> Option<u32> {
            self.here
        }

        fn start(&self, folder: &Location) -> Option<u32> {
            self.started.borrow_mut().push(folder.clone());
            self.starts
        }

        fn hand(&self, window: u32, request: &Request) -> bool {
            self.handed.borrow_mut().push((window, request.clone()));
            !self.deaf
        }
    }

    fn target(path: &str, select: Option<&str>) -> Target {
        Target {
            path: path.into(),
            select: select.map(Into::into),
        }
    }

    fn open(targets: &[Target]) -> Request {
        Request {
            open: targets.to_vec(),
            ..Request::default()
        }
    }

    fn reveal(target: Target) -> Request {
        Request {
            reveal: vec![target],
            ..Request::default()
        }
    }

    #[test]
    fn a_folder_opens_in_the_first_window_while_that_is_here() {
        let stage = Stage {
            here: Some(7),
            ..Stage::default()
        };
        let asked = open(&[target("C:\\a", None)]);
        let mut sent = Vec::new();
        assert_eq!(take(&stage, &mut sent, asked.clone()), Some(asked));
        assert!(stage.handed.borrow().is_empty() && stage.started.borrow().is_empty());
    }

    #[test]
    fn it_goes_to_the_window_here_and_what_an_app_asks_of_it_follows() {
        let stage = Stage {
            first: First::Away,
            here: Some(7),
            ..Stage::default()
        };
        let mut sent = Vec::new();
        let asked = open(&[target("C:\\a", None), target("C:\\b", None)]);
        assert_eq!(take(&stage, &mut sent, asked.clone()), None);
        let shows = reveal(target("C:\\b", Some("C:\\b\\x.txt")));
        assert_eq!(take(&stage, &mut sent, shows.clone()), None);
        assert_eq!(*stage.handed.borrow(), [(7, asked), (7, shows)]);
        assert!(stage.started.borrow().is_empty());
        let other = reveal(target("C:\\c", Some("C:\\c\\x.txt")));
        assert_eq!(
            take(&stage, &mut sent, other.clone()),
            Some(other),
            "that folder is in the first window"
        );
    }

    #[test]
    fn without_one_here_a_window_starts_and_gets_the_rest() {
        let stage = Stage {
            first: First::Away,
            starts: Some(9),
            ..Stage::default()
        };
        let mut sent = Vec::new();
        let file = target("C:\\a", Some("C:\\a\\x.txt"));
        let asked = open(&[file.clone(), target("C:\\b", None)]);
        assert_eq!(take(&stage, &mut sent, asked), None);
        assert_eq!(*stage.started.borrow(), [Location::parse("C:\\a")]);
        let more = Request {
            reveal: vec![file],
            ..open(&[target("C:\\b", None)])
        };
        assert_eq!(*stage.handed.borrow(), [(9, more)]);
        assert_eq!(take(&stage, &mut Vec::new(), open(&[target("", None)])), None);
        assert_eq!(stage.handed.borrow().len(), 1, "one folder alone needs nothing more");
    }

    #[test]
    fn nothing_is_lost_when_no_window_comes_or_it_doesnt_answer() {
        let mut stage = Stage {
            first: First::Away,
            ..Stage::default()
        };
        let asked = open(&[target("C:\\a", None), target("C:\\b", None)]);
        let mut sent = Vec::new();
        assert_eq!(take(&stage, &mut sent, asked.clone()), Some(asked.clone()));
        assert_eq!(sent, []);
        stage.starts = Some(9);
        stage.deaf = true;
        assert_eq!(
            take(&stage, &mut sent, asked),
            Some(open(&[target("C:\\b", None)])),
            "the first is in the window that started"
        );
    }

    #[test]
    fn starting_the_app_again_or_the_settings_are_for_the_first_window() {
        let stage = Stage {
            first: First::Away,
            here: Some(7),
            ..Stage::default()
        };
        let mut sent = Vec::new();
        assert_eq!(take(&stage, &mut sent, Request::default()), Some(Request::default()));
        assert!(stage.handed.borrow().is_empty());
    }

    #[test]
    fn folders_soon_after_each_other_share_the_window_that_starts() {
        let mut stage = Stage {
            first: First::Away,
            starts: Some(9),
            ..Stage::default()
        };
        let mut sent = Vec::new();
        for folder in ["C:\\a", "C:\\b", "C:\\c"] {
            assert_eq!(take(&stage, &mut sent, open(&[target(folder, None)])), None);
        }
        assert_eq!(*stage.started.borrow(), [Location::parse("C:\\a")]);
        let more = |folder| (9, open(&[target(folder, None)]));
        assert_eq!(*stage.handed.borrow(), [more("C:\\b"), more("C:\\c")]);
        // It shows itself by now, but the person went on to another desktop.
        stage.appeared = true;
        assert_eq!(take(&stage, &mut sent, open(&[target("C:\\d", None)])), None);
        assert_eq!(stage.started.borrow().len(), 2);
    }

    #[test]
    fn what_two_apps_ask_for_goes_where_each_ones_folder_is() {
        let mut stage = Stage {
            first: First::Away,
            here: Some(7),
            ..Stage::default()
        };
        let mut sent = Vec::new();
        assert_eq!(take(&stage, &mut sent, open(&[target("C:\\a", None)])), None);
        stage.here = Some(8);
        assert_eq!(take(&stage, &mut sent, open(&[target("C:\\b", None)])), None);
        let shows = reveal(target("C:\\a", Some("C:\\a\\x.txt")));
        // The app has the item selected and then the folder come forward.
        let forward = reveal(target("C:\\a", None));
        assert_eq!(take(&stage, &mut sent, shows.clone()), None);
        assert_eq!(take(&stage, &mut sent, forward.clone()), None);
        assert_eq!(stage.handed.borrow()[2..], [(7, shows.clone()), (7, forward)]);
        // The same folder opens in the first window later: there is where its item is to be shown.
        stage.first = First::Here;
        let again = open(&[target("C:\\a", None)]);
        assert_eq!(take(&stage, &mut sent, again.clone()), Some(again));
        assert_eq!(take(&stage, &mut sent, shows.clone()), Some(shows));
    }

    #[test]
    fn a_window_here_comes_before_the_first_one_in_the_tray() {
        let mut stage = Stage {
            first: First::Hidden,
            here: Some(7),
            starts: Some(9),
            ..Stage::default()
        };
        let mut sent = Vec::new();
        let asked = open(&[target("C:\\a", None)]);
        assert_eq!(take(&stage, &mut sent, asked.clone()), None);
        assert_eq!(*stage.handed.borrow(), [(7, asked.clone())]);
        stage.here = None;
        assert_eq!(
            take(&stage, &mut sent, asked.clone()),
            Some(asked),
            "it comes out of the tray"
        );
        assert!(stage.started.borrow().is_empty());
    }

    #[gpui_kit::test]
    fn it_goes_by_the_setting(cx: &mut TestAppContext) {
        use fg_views::choices::{self, Choices};
        let _guard = glint_views::testing::lock();
        cx.update(|cx| {
            follow(cx);
            for on in [false, true] {
                choices::change(cx, |choices| choices.same_desktop = on);
            }
        });
        cx.run_until_parked();
        assert!(WANTED.load(Ordering::Relaxed));
        cx.update(|cx| choices::change(cx, |choices| choices.same_desktop = false));
        cx.run_until_parked();
        assert!(!WANTED.load(Ordering::Relaxed));
        cx.update(|cx| choices::change(cx, |choices| *choices = Choices::default()));
    }
}
