//! Profiles: several GFiles beside each other, each with its own settings, tabs, pinned folders, tags and connections. Each
//! is a process of its own with a data folder of its own (`glint_core::profile`), so nothing of one can show up in
//! another. The first one is what was there before, in the folder it always had. The tools, the updates and what File
//! Explorer has of GFiles are the same for all.

pub(crate) mod dialog;
mod list;

#[cfg(test)]
pub(crate) use list::Whose;
pub use list::of_start;
pub(crate) use list::{List, Profile, Refused};

use crate::{NAME, again, keeps, look, notices};
use fg_views::profiles::{self as shown, Ask};
use glint_core::host::async_runtime::spawn_blocking;
use glint_core::profile;
use glint_explorer::platform::{file_dialog, launch, secondary};
use glint_explorer::{persistence, state};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::store::{AppState, persisted_json};
use std::io;
use std::path::{Path, PathBuf};

/// The folder with the list, and how another profile is started. Tests have their own.
pub(crate) struct Profiles {
    pub(crate) data: PathBuf,
    /// The folder for what stays on this PC.
    pub(crate) local: PathBuf,
    pub(crate) start: fn(&[String]) -> io::Result<()>,
}

impl Global for Profiles {}

/// What the first profile is called while it has no name.
pub(crate) fn first() -> SharedString {
    t!("Standard")
}

/// Whether this window has profiles: not one that keeps nothing, or that answers another program.
pub(crate) fn can_here(cx: &App) -> bool {
    cx.has_global::<Profiles>()
}

pub(crate) fn init(cx: &mut App) {
    if !keeps(cx) || file_dialog::is_one(cx) {
        return;
    }
    let shared = glint_core::host::PathResolver;
    let (Ok(data), Ok(local)) = (shared.shared_data_dir(), shared.shared_local_data_dir()) else {
        return;
    };
    let start = |args: &[String]| {
        std::process::Command::new(std::env::current_exe()?)
            .args(args)
            .spawn()
            .map(drop)
    };
    init_in(Profiles { data, local, start }, cx);
}

/// [`init`] with the folders and the start that `these` says.
pub(crate) fn init_in(these: Profiles, cx: &mut App) {
    cx.set_global(these);
    cx.set_global(shown::Asked(|ask, window, cx| match ask {
        Ask::Switch(id) => switch(id.as_deref(), window, cx),
        Ask::Beside(id) => beside(id.as_deref(), cx),
        Ask::New => drop(dialog::show(true, window, cx)),
        Ask::Manage => drop(dialog::show(false, window, cx)),
    }));
    if let Ok(list) = read(cx) {
        show(&list, cx);
    }
}

/// The list as it is now.
///
/// # Errors
///
/// When it can't be read.
pub(crate) fn read(cx: &App) -> io::Result<List> {
    list::read_in(&cx.global::<Profiles>().data)
}

/// Has the bar with the tabs show `list`.
fn show(list: &List, cx: &mut App) {
    let all = list.all(&first());
    shown::show(profile::id().map(String::from), all, cx);
}

/// Changes the list and shows it.
///
/// # Errors
///
/// When it can't be read or written.
pub(crate) fn change(cx: &mut App, change: impl FnOnce(&mut List)) -> io::Result<List> {
    let list = list::change_in(&cx.global::<Profiles>().data, change)?;
    show(&list, cx);
    Ok(list)
}

/// This window came to the front: its profile is the one that a start without one takes, such as Win+E's or that of a
/// folder in another program. The list may have changed meanwhile.
pub(crate) fn in_front(cx: &mut App) {
    if !can_here(cx) {
        return;
    }
    let data = cx.global::<Profiles>().data.clone();
    let mine = profile::id().map(String::from);
    let reading = spawn_blocking(move || {
        let list = list::read_in(&data)?;
        if list.last == mine || !list.has(mine.as_deref()) {
            return Ok(list);
        }
        list::change_in(&data, |list| list.last = mine)
    });
    cx.spawn(async move |cx| {
        if let Ok(Ok(list)) = reading.await {
            cx.update(|cx: &mut App| show(&list, cx));
        }
    })
    .detach();
}

/// The arguments that start the profile `id`.
fn line(id: Option<&str>) -> Vec<String> {
    vec![profile::argument(id)]
}

/// Opens the window of the profile `id` beside this one, or brings it to the front.
pub(crate) fn beside(id: Option<&str>, cx: &mut App) {
    let start = cx.global::<Profiles>().start;
    if let Err(error) = start(&line(id)) {
        let note = Notification::error(error.to_string()).title(t!("Couldn't open the profile"));
        cx.defer(move |cx| notices::say(note, cx));
    }
}

/// Opens the window of the profile `id` in the place of this one, which ends as when someone quits it. A second window
/// goes with its first one, so there the profile opens beside it.
pub(crate) fn switch(id: Option<&str>, window: &mut Window, cx: &mut App) {
    if id == profile::id() {
        return;
    }
    if secondary::is_secondary() || launch::is_running_as(id) {
        // It has its tabs already.
        return beside(id, cx);
    }
    let start = cx.global::<Profiles>().start;
    let line = [line(id), vec![again::after_this()]].concat();
    again::end_and(move || start(&line), window, cx);
}

/// Makes a profile called `name`, with this one's settings and look if it `takes_settings`. Its tabs, pinned folders,
/// searches and connections begin empty.
///
/// # Errors
///
/// When its folder or the list can't be written.
pub(crate) fn make(name: String, takes_settings: bool, cx: &mut App) -> io::Result<String> {
    let id = list::new_id(&read(cx)?);
    let folder = profile::folder_in(&cx.global::<Profiles>().data, Some(&id));
    std::fs::create_dir_all(&folder)?;
    if takes_settings {
        // Those in use, as one that just changed is saved a little later.
        let mut settings = state::settings(cx).clone();
        // The first profile alone says what Windows starts.
        settings.startup.start_with_windows = false;
        let state = AppState {
            settings,
            ..AppState::default()
        };
        let text = persisted_json(&state).map_err(io::Error::other)?;
        persistence::write_atomic(&folder.join("state.json"), text.as_bytes()).map_err(io::Error::other)?;
        look::copy_to(&folder, cx)?;
    }
    let new = Profile { id: id.clone(), name };
    change(cx, |list| list.profiles.push(new))?;
    Ok(id)
}

/// Deletes the profile `id` with all that it keeps. Files with tags stay as they are.
///
/// # Errors
///
/// When it is open, or something of it can't be deleted. It is out of the list only once its folders are gone.
pub(crate) fn delete(id: &str, cx: &mut App) -> io::Result<()> {
    if !profile::is_id(id) || profile::id() == Some(id) || launch::is_running_as(Some(id)) {
        return Err(io::Error::other(
            t!("The profile is open. Close its window first.").to_string(),
        ));
    }
    let these = cx.global::<Profiles>();
    for data in [these.data.clone(), these.local.clone()] {
        remove(&profile::folder_in(&data, Some(id)))?;
    }
    if let Err(error) = profile::forget_secrets(id) {
        glint_core::crash::note(format_args!("{NAME} couldn't delete a profile's passwords: {error}"));
    }
    change(cx, |list| {
        list.profiles.retain(|one| one.id != id);
        list.last.take_if(|last| last == id);
    })?;
    Ok(())
}

/// Deletes `folder`, if it is there.
///
/// # Errors
///
/// When it can't be deleted.
fn remove(folder: &Path) -> io::Result<()> {
    match std::fs::remove_dir_all(folder) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Opens the dialog with all profiles, with the keyboard in the box for a `new` one or on the list.
pub(crate) fn manage(new: bool, window: &mut Window, cx: &mut App) {
    if can_here(cx) {
        dialog::show(new, window, cx);
    }
}
