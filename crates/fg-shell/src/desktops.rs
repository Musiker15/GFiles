//! Folders that other programs open, on Windows' virtual desktops: they come to the window on the desktop in front, or to
//! a new one there, and not to one on another desktop, which would take the person there.

use fg_views::choices::{Chosen, choices};
use fg_views::tab_bar;
use glint_core::profile;
use glint_explorer::platform::launch::{self, Elsewhere, Request, Target};
use glint_explorer::platform::secondary::{self, SecondaryWindow};
use glint_kit::kit::prelude::*;
use glint_model::location::Location;
use glint_win::virtual_desktop;
use glint_win::window::{Hwnd, allow_to_front, each_top_level};
use std::ops::ControlFlow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

/// Whether the settings want it. Process-wide, as it is asked off the UI thread.
static WANTED: AtomicBool = AtomicBool::new(false);
/// Where folders went last that another window took. Process-wide, as each request is looked at on a thread of its own.
static LAST: Mutex<Option<Sent>> = Mutex::new(None);

/// Folders that another window took.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Sent {
    /// The process of that window.
    window: u32,
    /// The folders, as they were asked for.
    folders: Vec<String>,
}

/// The windows of this copy and the desktops they are on.
trait Desktops {
    /// Whether the first window is on another desktop than the one in front. One in the tray is on none.
    fn first_is_away(&self) -> bool;
    /// The further window used last of those on the desktop in front, by its process.
    fn window_here(&self) -> Option<u32>;
    /// Starts a window on `folder`, which opens on the desktop in front, and gives its process.
    fn start(&self, folder: &Location) -> Option<u32>;
    /// Gives `request` to the window of that process: whether it took it.
    fn hand(&self, window: u32, request: &Request) -> bool;
}

/// Those of this PC.
struct Pc;

impl Desktops for Pc {
    fn first_is_away(&self) -> bool {
        launch::main_window().is_some_and(is_away)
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

/// Whether `window` is shown, but not on the desktop in front.
fn is_away(window: Hwnd) -> bool {
    window.is_visible() && virtual_desktop::is_on_current(window) == Some(false)
}

/// Takes `request` to a window on the desktop in front, where the first one isn't there, and gives back what is left for
/// that. What an app asks of folders that went to another window follows them.
fn take(desktops: &dyn Desktops, last: &mut Option<Sent>, mut request: Request) -> Option<Request> {
    if request.open.is_empty() {
        let went = |sent: &&Sent| {
            let there = |target: &Target| sent.folders.contains(&target.path);
            !request.reveal.is_empty() && request.reveal.iter().all(there)
        };
        let taken = last
            .as_ref()
            .filter(went)
            .is_some_and(|sent| desktops.hand(sent.window, &request));
        return (!taken).then_some(request);
    }
    *last = None;
    if request.quick_search || !desktops.first_is_away() {
        return Some(request);
    }
    let folders: Vec<String> = request.open.iter().map(|target| target.path.clone()).collect();
    let open = Request {
        open: request.open.clone(),
        ..Request::default()
    };
    if let Some(window) = desktops.window_here()
        && desktops.hand(window, &open)
    {
        *last = Some(Sent { window, folders });
        return None;
    }
    let mut targets = open.open.into_iter();
    let first = targets.next()?;
    let Some(window) = desktops.start(&Location::parse(&first.path)) else {
        return Some(request);
    };
    *last = Some(Sent { window, folders });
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
            let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
            take(&Pc, &mut last, request)
        } else {
            Some(request)
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// Windows that aren't there, and what they were asked for.
    #[derive(Default)]
    struct Stage {
        away: bool,
        here: Option<u32>,
        starts: Option<u32>,
        deaf: bool,
        started: RefCell<Vec<Location>>,
        handed: RefCell<Vec<(u32, Request)>>,
    }

    impl Desktops for Stage {
        fn first_is_away(&self) -> bool {
            self.away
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
        let mut last = None;
        assert_eq!(take(&stage, &mut last, asked.clone()), Some(asked));
        assert!(stage.handed.borrow().is_empty() && stage.started.borrow().is_empty());
    }

    #[test]
    fn it_goes_to_the_window_here_and_what_an_app_asks_of_it_follows() {
        let stage = Stage {
            away: true,
            here: Some(7),
            ..Stage::default()
        };
        let mut last = None;
        let asked = open(&[target("C:\\a", None), target("C:\\b", None)]);
        assert_eq!(take(&stage, &mut last, asked.clone()), None);
        let shows = reveal(target("C:\\b", Some("C:\\b\\x.txt")));
        assert_eq!(take(&stage, &mut last, shows.clone()), None);
        assert_eq!(*stage.handed.borrow(), [(7, asked), (7, shows)]);
        assert!(stage.started.borrow().is_empty());
        let other = reveal(target("C:\\c", Some("C:\\c\\x.txt")));
        assert_eq!(
            take(&stage, &mut last, other.clone()),
            Some(other),
            "that folder is in the first window"
        );
    }

    #[test]
    fn without_one_here_a_window_starts_and_gets_the_rest() {
        let stage = Stage {
            away: true,
            starts: Some(9),
            ..Stage::default()
        };
        let mut last = None;
        let file = target("C:\\a", Some("C:\\a\\x.txt"));
        let asked = open(&[file.clone(), target("C:\\b", None)]);
        assert_eq!(take(&stage, &mut last, asked), None);
        assert_eq!(*stage.started.borrow(), [Location::parse("C:\\a")]);
        let more = Request {
            reveal: vec![file],
            ..open(&[target("C:\\b", None)])
        };
        assert_eq!(*stage.handed.borrow(), [(9, more)]);
        assert_eq!(take(&stage, &mut last, open(&[target("", None)])), None);
        assert_eq!(stage.handed.borrow().len(), 1, "one folder alone needs nothing more");
    }

    #[test]
    fn nothing_is_lost_when_no_window_comes_or_it_doesnt_answer() {
        let mut stage = Stage {
            away: true,
            ..Stage::default()
        };
        let asked = open(&[target("C:\\a", None), target("C:\\b", None)]);
        let mut last = None;
        assert_eq!(take(&stage, &mut last, asked.clone()), Some(asked.clone()));
        assert_eq!(last, None);
        stage.starts = Some(9);
        stage.deaf = true;
        assert_eq!(
            take(&stage, &mut last, asked),
            Some(open(&[target("C:\\b", None)])),
            "the first is in the window that started"
        );
    }

    #[test]
    fn starting_the_app_again_or_the_settings_are_for_the_first_window() {
        let stage = Stage {
            away: true,
            here: Some(7),
            ..Stage::default()
        };
        let mut last = None;
        assert_eq!(take(&stage, &mut last, Request::default()), Some(Request::default()));
        assert!(stage.handed.borrow().is_empty());
    }
}
