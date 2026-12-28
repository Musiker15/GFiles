//! The connections to servers and clouds: which there are, how each stands, and what is done with one. Reaching them is
//! `fg-remote`'s. Only the first window's process has them, as they end with it.

pub(crate) mod dialog;

use crate::actions::explorer;
use fg_remote::{Connected, Connection, Counter, Error, List, Place, With};
use fg_views::connections::{self as sidebar, Shown, State};
use fg_views::sidebar::Ask;
use glint_core::host::async_runtime::spawn_blocking;
use glint_explorer::explorer::NavOptions;
use glint_explorer::platform::{file_dialog, secondary};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::format::plural;
use glint_model::location::Location;
use glint_model::paths::into_text;
use glint_views::dialogs;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How often it is looked whether a connection is still there.
const LOOKS: Duration = Duration::from_secs(3);
/// How often it is looked whether one has stopped.
const STOPS: Duration = Duration::from_millis(50);

/// How one stands. One that isn't in the list is off.
enum Live {
    /// On its way there or away from it; it stops when this is set.
    Busy(Arc<AtomicBool>),
    On {
        there: Box<Connected>,
        /// Files were on their way to the server when that was last asked.
        sends: bool,
    },
    Failed,
}

/// All of them.
struct Connections {
    folder: PathBuf,
    list: List,
    live: HashMap<String, Live>,
    /// Looks whether they are still there.
    watching: Option<Task<()>>,
}

impl Global for Connections {}

/// Why there is no list of them, when it can't be read.
struct Unreadable(SharedString);

impl Global for Unreadable {}

/// Reads which there are, and connects those that are wanted at the start.
pub(crate) fn init(cx: &mut App) {
    if secondary::is_secondary() || file_dialog::is_one(cx) || !crate::keeps(cx) {
        return;
    }
    let Some(folder) = fg_remote::folder() else { return };
    let from = folder.clone();
    let reading = cx.background_spawn(async move {
        let list = List::load(&from)?;
        // What was changed here goes on its way to the server as soon as there is a connection again.
        let wanted = |one: &&Connection| one.at_start || fg_remote::unsent(&from, &one.id) > 0;
        let first: Vec<String> = list.all.iter().filter(wanted).map(|one| one.id.clone()).collect();
        // What an end without a goodbye left here of the server's files.
        for one in &list.all {
            fg_remote::tidy(&from, &one.id);
        }
        Ok::<_, io::Error>((list, first))
    });
    cx.spawn(async move |cx| {
        let read = reading.await;
        cx.update(|cx| {
            let (list, first) = match read {
                Ok(read) => read,
                Err(error) => {
                    glint_core::crash::note(format_args!("couldn't read the connections: {error}"));
                    cx.set_global(Unreadable(error.to_string().into()));
                    return;
                }
            };
            begin(folder, list, cx);
            for one in all(cx).into_iter().filter(|one| first.contains(&one.id)) {
                connect(one, With::default(), &Arc::default(), cx).detach();
            }
        });
    })
    .detach();
    fg_views::closing::count_sending(cx, sending);
}

/// Whether files are on their way to a server.
fn sending(cx: &App) -> bool {
    let own = cx.try_global::<Connections>();
    own.is_some_and(|own| {
        own.live
            .values()
            .any(|live| matches!(live, Live::On { sends: true, .. }))
    })
}

/// Has those of `list`, which are kept in `folder`. None is connected yet.
pub(crate) fn begin(folder: PathBuf, list: List, cx: &mut App) {
    cx.set_global(Connections {
        folder,
        list,
        live: HashMap::new(),
        watching: None,
    });
    show(cx);
}

/// The connections there are.
fn all(cx: &App) -> Vec<Connection> {
    list(cx).all
}

/// [`all`], as they are saved.
fn list(cx: &App) -> List {
    cx.try_global::<Connections>()
        .map(|own| own.list.clone())
        .unwrap_or_default()
}

/// The folder with what is kept of them.
fn folder(cx: &App) -> PathBuf {
    let own = cx.try_global::<Connections>();
    own.map(|own| own.folder.clone()).unwrap_or_default()
}

/// The one called `id`.
fn get(id: &str, cx: &App) -> Option<Connection> {
    cx.try_global::<Connections>()?
        .list
        .all
        .iter()
        .find(|one| one.id == id)
        .cloned()
}

fn is_on(id: &str, cx: &App) -> bool {
    let live = cx.try_global::<Connections>().and_then(|own| own.live.get(id));
    matches!(live, Some(Live::On { .. }))
}

/// The flag that stops the connection `id`, while it is on its way.
fn busy(id: &str, cx: &App) -> Option<Arc<AtomicBool>> {
    match cx.try_global::<Connections>()?.live.get(id)? {
        Live::Busy(stop) => Some(stop.clone()),
        _ => None,
    }
}

/// Whether there can be any here.
pub(crate) fn has_any_way(cx: &App) -> bool {
    cx.has_global::<Connections>()
}

/// Tells the sidebar and glint-core how they stand.
fn show(cx: &mut App) {
    let Some(own) = cx.try_global::<Connections>() else {
        return;
    };
    let shown = own.list.all.iter().map(|one| Shown {
        id: one.id.clone(),
        name: one.name.clone(),
        cloud: one.service.in_browser(),
        state: match own.live.get(&one.id) {
            None => State::Off,
            Some(Live::Busy(_)) => State::Busy,
            Some(Live::On { there, .. }) => State::On(Location::from_path(there.place())),
            Some(Live::Failed) => State::Failed,
        },
    });
    let shown: Vec<Shown> = shown.collect();
    let places = own.live.values().filter_map(|live| match live {
        Live::On { there, .. } => Some(there.place()),
        _ => None,
    });
    // A drive says itself that it is on another computer.
    let folders: Vec<String> = places.filter(|place| place.parent().is_some()).map(into_text).collect();
    glint_core::fsx::set_remote_folders(&folders);
    sidebar::show(shown, cx);
}

fn put(id: &str, live: Option<Live>, cx: &mut App) {
    if !cx.has_global::<Connections>() {
        return;
    }
    let own = cx.global_mut::<Connections>();
    match live {
        Some(live) => own.live.insert(id.into(), live),
        None => own.live.remove(id),
    };
    show(cx);
}

/// Connects `one`, until `stop` is set. The place it is at then, or why it doesn't work.
fn connect(one: Connection, with: With, stop: &Arc<AtomicBool>, cx: &mut App) -> Task<Result<PathBuf, Error>> {
    let Some(folder) = cx.try_global::<Connections>().map(|own| own.folder.clone()) else {
        return Task::ready(Err(Error::Stopped));
    };
    let id = one.id.clone();
    if is_on(&id, cx) || busy(&id, cx).is_some() {
        return Task::ready(Err(Error::InUse));
    }
    put(&id, Some(Live::Busy(stop.clone())), cx);
    let working = spawn_blocking({
        let stop = stop.clone();
        move || {
            let there = fg_remote::connect(&folder, &one, &with, &stop)?;
            if stop.load(Ordering::SeqCst) {
                // Nobody wants it any more.
                let _ = there.disconnect();
                return Err(Error::Stopped);
            }
            Ok(there)
        }
    });
    cx.spawn(async move |cx| {
        let done = working
            .await
            .unwrap_or_else(|error| Err(Error::Io(io::Error::other(error))));
        cx.update(|cx| match done {
            // Stopped in the last moment, it is there all the same: whoever stopped it takes it away.
            Ok(there) => {
                let place = there.place().to_path_buf();
                let there = Box::new(there);
                put(&id, Some(Live::On { there, sends: false }), cx);
                explorer(cx, |e, cx| e.refresh_drives(cx).detach());
                watch(cx);
                Ok(place)
            }
            Err(Error::Stopped) => {
                put(&id, None, cx);
                Err(Error::Stopped)
            }
            Err(error) => {
                put(&id, Some(Live::Failed), cx);
                Err(error)
            }
        })
    })
}

/// Looks from time to time whether those that are on still are, and whether they send something, for as long as there is
/// one.
fn watch(cx: &mut App) {
    if cx.global::<Connections>().watching.is_some() {
        return;
    }
    let watching = cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(LOOKS).await;
            let counters = cx.update(look);
            if counters.is_empty() {
                break;
            }
            let asking = spawn_blocking(move || {
                let asked = counters
                    .into_iter()
                    .map(|(id, counter)| (id, counter.count().is_some_and(|files| files > 0)));
                asked.collect::<Vec<_>>()
            });
            let sending = asking.await.unwrap_or_default();
            cx.update(|cx| {
                let own = cx.global_mut::<Connections>();
                for (id, now) in sending {
                    if let Some(Live::On { sends, .. }) = own.live.get_mut(&id) {
                        *sends = now;
                    }
                }
            });
        }
    });
    cx.global_mut::<Connections>().watching = Some(watching);
}

/// Finds those that ended by themselves. What counts the files on their way, for the others.
fn look(cx: &mut App) -> Vec<(String, Counter)> {
    let own = cx.global_mut::<Connections>();
    let (mut gone, mut there) = (Vec::new(), Vec::new());
    for (id, live) in &mut own.live {
        let Live::On { there: one, .. } = live else { continue };
        if one.is_there() {
            there.push((id.clone(), one.counter()));
        } else {
            gone.push(one.place().to_path_buf());
            *live = Live::Failed;
        }
    }
    if there.is_empty() {
        own.watching = None;
    }
    if !gone.is_empty() {
        show(cx);
        explorer(cx, |e, cx| {
            for place in &gone {
                e.leave_place(&into_text(place), cx);
            }
            e.refresh_drives(cx).detach();
        });
    }
    there
}

fn open(place: &Path, cx: &mut App) {
    explorer(cx, |e, cx| {
        e.navigate(Location::from_path(place), NavOptions::default(), cx);
    });
}

/// Saves which there are.
fn save(cx: &mut App) -> Task<io::Result<()>> {
    let own = cx.global::<Connections>();
    let (folder, list) = (own.folder.clone(), own.list.clone());
    cx.background_spawn(async move { list.save(&folder) })
}

/// Keeps `one`, in the place of the one called `old`, whose things go when it was another.
fn keep(one: Connection, old: Option<String>, window: &mut Window, cx: &mut App) {
    let id = one.id.clone();
    let own = cx.global_mut::<Connections>();
    let before = own.list.all.iter_mut().find(|kept| Some(&kept.id) == old.as_ref());
    match before {
        Some(kept) => *kept = one,
        None => own.list.all.push(one),
    }
    show(cx);
    let saving = save(cx);
    let doing = cx.spawn(async move |cx| {
        saving.await?;
        if let Some(old) = old.filter(|old| *old != id) {
            cx.update(|cx| forget_attempt(old, cx));
        }
        Ok::<_, io::Error>(())
    });
    say_if(doing, t!("Couldn't save the connection"), window, cx);
}

/// Says why `doing` failed, if it does.
fn say_if<E: std::fmt::Display + 'static>(
    doing: Task<Result<(), E>>,
    title: SharedString,
    window: &mut Window,
    cx: &mut App,
) {
    window
        .spawn(cx, async move |cx| {
            if let Err(error) = doing.await {
                cx.update(|window, cx| {
                    window.push_notification(Notification::error(error.to_string()).title(title), cx);
                })
                .ok();
            }
        })
        .detach();
}

/// What the sidebar and the commands ask for.
pub(crate) fn asked(ask: &Ask, window: &mut Window, cx: &mut App) {
    if *ask == Ask::Map {
        crate::network_drive::open(window, cx);
        return;
    }
    if !cx.has_global::<Connections>() {
        if let Some(Unreadable(why)) = cx.try_global() {
            let title = t!("The list of connections can't be read");
            window.push_notification(Notification::error(why.clone()).title(title), cx);
            return;
        }
        let says = t!("Connections are made in the first window of GFiles.");
        window.push_notification(Notification::info(says), cx);
        return;
    }
    match ask {
        Ask::Add => dialog::open(None, None, window, cx),
        Ask::Map => {}
        Ask::Edit(id) => {
            if let Some(one) = get(id, cx) {
                dialog::open(Some(one), None, window, cx);
            }
        }
        Ask::Connect(id) => connect_and_open(id, window, cx),
        Ask::Disconnect(id) => disconnect(id.clone(), false, window, cx),
        Ask::Remove(id) => ask_to_remove(id.clone(), window, cx),
    }
}

fn connect_and_open(id: &str, window: &mut Window, cx: &mut App) {
    let Some(one) = get(id, cx) else { return };
    if is_on(id, cx) || busy(id, cx).is_some() {
        return;
    }
    let connecting = connect(one.clone(), With::default(), &Arc::default(), cx);
    window
        .spawn(cx, async move |cx| {
            let done = connecting.await;
            cx.update(|window, cx| match done {
                Ok(place) => open(&place, cx),
                Err(Error::Stopped) => {}
                // What helps is in the dialog.
                Err(error) if dialog::helps(&error) => dialog::open(Some(one), Some(error), window, cx),
                Err(error) => {
                    let title = t!("Couldn't connect “{name}”", name = one.name);
                    window.push_notification(Notification::error(words(&error)).title(title), cx);
                }
            })
            .ok();
        })
        .detach();
}

/// Takes the connection `id` off this PC. Unless it is `sure`, someone is asked where files are still on their way.
fn disconnect(id: String, sure: bool, window: &mut Window, cx: &mut App) {
    let leaving = leave(id.clone(), sure, cx);
    window
        .spawn(cx, async move |cx| {
            let left = leaving.await;
            cx.update(|window, cx| match left {
                Ok(()) => {}
                Err(Stays::OnTheWay(files)) => {
                    let message = t!(
                        "{files} still on the way to the server. If you disconnect now, they go there at the next connection.",
                        files = plural(files, "file")
                    );
                    dialogs::confirm(
                        window,
                        cx,
                        t!("Disconnect"),
                        message,
                        t!("Disconnect"),
                        dialogs::Question::Plain,
                        move |window, cx| disconnect(id.clone(), true, window, cx),
                    );
                }
                Err(Stays::Failed(error)) => {
                    let title = t!("Couldn't disconnect");
                    window.push_notification(Notification::error(words(&error)).title(title), cx);
                }
            })
            .ok();
        })
        .detach();
}

/// Why a connection is still there.
enum Stays {
    /// This many files are still on their way to the server.
    OnTheWay(usize),
    Failed(Error),
}

/// Disconnects `id`, and waits for that. One on its way is stopped first; one that isn't connected is off already.
fn leave(id: String, sure: bool, cx: &mut App) -> Task<Result<(), Stays>> {
    cx.spawn(async move |cx| {
        while let Some(stop) = cx.update(|cx| busy(&id, cx)) {
            stop.store(true, Ordering::SeqCst);
            cx.background_executor().timer(STOPS).await;
        }
        let taken = cx.update(|cx| {
            if !is_on(&id, cx) {
                return None;
            }
            let there = cx.global_mut::<Connections>().live.remove(&id);
            put(&id, Some(Live::Busy(Arc::default())), cx);
            match there {
                Some(Live::On { there, .. }) => Some(there),
                _ => None,
            }
        });
        let Some(there) = taken else { return Ok(()) };
        let place = there.place().to_path_buf();
        let working = spawn_blocking(move || {
            let files = if sure { 0 } else { there.on_the_way() };
            if files > 0 {
                return Err((there, Stays::OnTheWay(files)));
            }
            there.disconnect().map_err(|both| {
                let (there, error) = *both;
                (Box::new(there), Stays::Failed(error))
            })
        });
        let done = working.await;
        cx.update(|cx| match done {
            Ok(Ok(())) => {
                put(&id, None, cx);
                explorer(cx, |e, cx| {
                    e.leave_place(&into_text(&place), cx);
                    e.refresh_drives(cx).detach();
                });
                Ok(())
            }
            Ok(Err((there, why))) => {
                put(&id, Some(Live::On { there, sends: true }), cx);
                watch(cx);
                Err(why)
            }
            Err(error) => {
                put(&id, Some(Live::Failed), cx);
                Err(Stays::Failed(Error::Io(io::Error::other(error))))
            }
        })
    })
}

fn ask_to_remove(id: String, window: &mut Window, cx: &mut App) {
    let Some(one) = get(&id, cx) else { return };
    let folder = cx.global::<Connections>().folder.clone();
    let counting = cx.background_spawn({
        let id = id.clone();
        async move { fg_remote::unsent(&folder, &id) }
    });
    window
        .spawn(cx, async move |cx| {
            let unsent = counting.await;
            cx.update(|window, cx| {
                let message = if unsent == 0 {
                    t!(
                        "Remove the connection “{name}”? Its password goes from this PC. Nothing on the server changes.",
                        name = one.name
                    )
                } else {
                    t!(
                        "{files} changed here and not yet on the server would be lost. Connect first to send them. Remove “{name}” all the same?",
                        files = plural(unsent, "file"),
                        name = one.name
                    )
                };
                dialogs::confirm(
                    window,
                    cx,
                    t!("Remove connection"),
                    message,
                    t!("Remove"),
                    dialogs::Question::Danger,
                    move |window, cx| remove(&id, window, cx),
                );
            })
            .ok();
        })
        .detach();
}

/// Deletes what is kept of the connection `id`, once it is off. Nothing connects it meanwhile.
fn forget(id: String, cx: &mut App) -> Task<Result<(), Error>> {
    let leaving = leave(id.clone(), true, cx);
    cx.spawn(async move |cx| {
        if let Err(Stays::Failed(error)) = leaving.await {
            return Err(error);
        }
        let folder = cx.update(|cx| {
            put(&id, Some(Live::Busy(Arc::default())), cx);
            cx.global::<Connections>().folder.clone()
        });
        let its = id.clone();
        let forgetting = spawn_blocking(move || fg_remote::forget(&folder, &its));
        let done = forgetting
            .await
            .unwrap_or_else(|error| Err(Error::Io(io::Error::other(error))));
        cx.update(|cx| put(&id, None, cx));
        done
    })
}

/// [`forget`] of one that isn't in the list: an attempt that wasn't saved, or one that another took the place of.
fn forget_attempt(id: String, cx: &mut App) {
    if get(&id, cx).is_none() {
        forget(id, cx).detach();
    }
}

fn remove(id: &str, window: &mut Window, cx: &mut App) {
    let id = id.to_string();
    let forgetting = forget(id.clone(), cx);
    let doing: Task<Result<(), SharedString>> = cx.spawn(async move |cx| {
        forgetting.await.map_err(|error| words(&error))?;
        let saving = cx.update(|cx| {
            cx.global_mut::<Connections>().list.all.retain(|one| one.id != id);
            show(cx);
            save(cx)
        });
        saving.await.map_err(|error| error.to_string().into())
    });
    say_if(doing, t!("Couldn't remove the connection"), window, cx);
}

/// `error` as someone is told it.
pub(crate) fn words(error: &Error) -> SharedString {
    match error {
        Error::NoRclone => t!("rclone isn't installed."),
        Error::NoWinFsp => t!("WinFsp isn't installed."),
        Error::SignIn => t!("The server doesn't accept the user name, the password or the key."),
        Error::KeyFile => t!(
            "There is no private key in this file that GFiles can read. It takes key files of OpenSSH's and PuTTY's."
        ),
        Error::KeyPassword => {
            t!("This password doesn't open the key file. The file has one of its own, not the server's.")
        }
        Error::TooManyTries => t!(
            "The server stopped the sign-in after too many tries. If the SSH agent has many keys, choose the one for this server."
        ),
        Error::NotInAgent => t!("The SSH agent doesn't have this key."),
        Error::NoPublicKey => t!("This file isn't there or has no public key in it. Its name usually ends in .pub."),
        Error::SignInAgain => t!("The sign-in in the browser has run out. Sign in again."),
        Error::KeyIsGone => {
            t!(
                "Windows no longer has the key that opens the saved password. Type the password again, or sign in again."
            )
        }
        Error::AnotherServerKey(key) => t!(
            "The server shows another key than last time: {key}. That happens when it was set up anew, or when someone else answers in its place. Accept the new key only if you know why it changed.",
            key = key
        ),
        Error::TooOld => t!("This rclone is too old to check the server's key. Update it in Settings → Tools."),
        Error::NoServer => t!("There is no server at this address."),
        Error::NoAnswer => t!("The server doesn't answer."),
        Error::Certificate(why) => t!("This PC doesn't trust the server's certificate: {why}", why = why),
        Error::NoFolder => t!("The folder isn't on the server."),
        Error::DriveTaken => t!("The drive letter is taken."),
        Error::PlaceTaken(place) => t!("There is something in {folder} already.", folder = place),
        Error::InUse => t!("Another GFiles is using this connection."),
        Error::Unsent(files) => t!(
            "{files} changed here and not yet on the server. Connect without changing anything first, so that nothing is lost.",
            files = plural(*files, "file")
        ),
        Error::Stopped => t!("Stopped"),
        Error::Rclone(said) => said.clone().into(),
        Error::Tool(error) => error.to_string().into(),
        Error::Io(error) => error.to_string().into(),
    }
}
