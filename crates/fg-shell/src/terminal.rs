//! `gfiles` in a terminal: the command line itself, and what the windows answer it (crates/fg-cli).

use crate::actions::explorer;
use crate::{background, keeps, profiles};
use fg_cli::pipe::{self, Copy, Found};
use fg_cli::{Answer, Ask, Home, Name, Pane, Tab, Whose};
use glint_core::host::PathResolver;
use glint_core::{fsx, packaged, profile, verbs};
use glint_explorer::core_bridge;
use glint_explorer::explorer::{self as explorers, Explorer};
use glint_explorer::platform::{launch, secondary};
use glint_kit::kit::prelude::*;
use glint_model::location::Location;
use glint_model::paths::into_text;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// How long a window that has much to do may take to answer.
const ANSWERS: Duration = Duration::from_secs(9);

/// Runs the command line if `args`, the program's without its name, are one for the terminal. Returns the exit code.
pub fn run_command_line(args: impl Iterator<Item = OsString>) -> Option<i32> {
    let args = fg_cli::asked(args)?;
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(error) => {
            eprintln!("gfiles: {error}");
            return Some(1);
        }
    };
    // What GFiles downloaded once is there for all profiles.
    if let Ok(data) = PathResolver.shared_local_data_dir() {
        glint_core::tools::set_dir(data.join("tools"));
    }
    let home = Home {
        // The Microsoft Store's copy goes by an alias: what this process starts itself would be the command to Windows and
        // not the app.
        exe: verbs::launch_exe().filter(|_| packaged()).unwrap_or(exe),
        profile_argument: profile::own_argument(),
        profile: profile::id().map(String::from),
        copy: launch::copy_name().to_owned(),
        version: env!("CARGO_PKG_VERSION"),
    };
    Some(fg_cli::run(args, &home))
}

/// Has `window` answer from now on. Its first folders are there.
pub(crate) fn serve(window: AnyWindowHandle, cx: &mut App) {
    if !keeps(cx) {
        return;
    }
    let (sink, asked) = async_channel::unbounded::<(Ask, mpsc::Sender<Answer>, Instant)>();
    let this = Found {
        process: std::process::id(),
        profile: profile::id().map(String::from),
        whose: if secondary::is_secondary() {
            Whose::Further
        } else {
            Whose::First
        },
    };
    let served = Copy::of_this_account(launch::copy_name()).and_then(|copy| {
        pipe::serve(&copy, &this, move |ask| {
            let (tell, told) = mpsc::channel();
            let sent = sink.try_send((ask, tell, Instant::now())).is_ok();
            let answer = sent.then(|| told.recv_timeout(ANSWERS).ok()).flatten();
            answer.unwrap_or_else(|| Answer::Not("the window has too much to do".into()))
        })
    });
    if let Err(error) = served {
        // Everything else works without it.
        glint_core::crash::note(format_args!("the terminal can't ask this window: {error}"));
        return;
    }
    cx.spawn(async move |cx| {
        while let Ok((ask, tell, since)) = asked.recv().await {
            // Whoever asked was told that nothing came of it.
            if since.elapsed() >= ANSWERS {
                continue;
            }
            let comes_forward = matches!(ask, Ask::Select(_));
            let answer = window.update(cx, |_, window, cx| answer(&ask, window, cx));
            // Whoever asked may be gone.
            let _ = tell.send(answer.unwrap_or_else(|_| Answer::Not("the window is closing".into())));
            if comes_forward {
                core_bridge::post_to_ui(background::reveal);
            }
        }
    })
    .detach();
}

/// Does what `ask` says.
pub(crate) fn answer(ask: &Ask, window: &mut Window, cx: &mut App) -> Answer {
    match ask {
        Ask::State => return Answer::State(state(window, cx)),
        Ask::Select(items) => select(items, cx),
        Ask::NewWindows(folders) => {
            let mut folders: Vec<Location> = folders
                .iter()
                .map(PathBuf::from)
                .map(|folder| {
                    let named = folder.to_str().and_then(launch::named_folder);
                    named.unwrap_or_else(|| Location::from_path(folder))
                })
                .collect();
            if folders.is_empty() {
                folders.push(Location::parse(""));
            }
            for folder in &folders {
                secondary::open_window(window, cx, folder, None, |_, _| ());
            }
        }
    }
    Answer::Done
}

/// Shows the folder of each of `items` in a tab of its own, with those of one folder selected together.
fn select(items: &[Name], cx: &mut App) {
    let mut folders: Vec<(Location, Vec<PathBuf>)> = Vec::new();
    for item in items {
        let item = PathBuf::from(item);
        // A drive is in This PC.
        let folder = item.parent().map_or_else(|| Location::parse(""), Location::from_path);
        match folders.iter_mut().find(|(known, _)| known.same(&folder)) {
            Some((_, others)) => others.push(item),
            None => folders.push((folder, vec![item])),
        }
    }
    explorer(cx, |e, cx| {
        for (folder, items) in folders {
            e.open_selecting(folder, &items, cx);
        }
    });
}

/// What is open here. Of a folder with a password nothing is said but that there is one.
fn state(window: &Window, cx: &App) -> fg_cli::Window {
    let model = explorers::explorer(cx).read(cx);
    let panes = model.on_screen().into_iter().filter_map(|number| {
        let pane = model.panes().get(number)?;
        Some(Pane {
            active: number == model.active_pane(),
            tabs: pane
                .tabs
                .iter()
                .filter_map(|id| Some(tab(model, model.tab(*id)?, *id == pane.active)))
                .collect(),
        })
    });
    let id = profile::id();
    let list = profiles::can_here(cx).then(|| profiles::read(cx).ok()).flatten();
    let name = list.and_then(|list| match id {
        None => list.first,
        Some(_) => Some(list.name(id, "")),
    });
    fg_cli::Window {
        process: std::process::id(),
        profile: name,
        visible: core_bridge::hwnd_of(window).is_some_and(glint_win::window::Hwnd::is_visible),
        panes: panes.collect(),
    }
}

fn tab(model: &Explorer, tab: &explorers::Tab, active: bool) -> Tab {
    let place = tab.location.to_path_buf();
    if fsx::in_locked_folder(&place) {
        return Tab {
            active,
            locked: true,
            ..Tab::default()
        };
    }
    let is_path = tab.location.is_folder_path() || tab.location.is_on_device();
    let selected = tab.selected_paths().into_iter();
    Tab {
        active,
        name: model.tab_name(&tab.location),
        path: is_path.then(|| into_text(place)),
        locked: false,
        // The recent files can be of such a folder.
        selected: selected
            .filter(|path: &PathBuf| !fsx::in_locked_folder(Path::new(path)))
            .map(into_text)
            .collect(),
    }
}
