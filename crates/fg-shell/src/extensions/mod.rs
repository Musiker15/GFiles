//! Extensions (`fg_extensions`) in the window: their commands in the menus and the palette, their previews, and the dialog
//! that installs them. What one may do is decided in `fg_extensions`, whatever is offered here.

pub(crate) mod dialog;

use crate::file_actions::{chosen, folder, shown};
use crate::keeps;
use fg_extensions::{Command, Error, Installed, Item, Job, On, Outcome, Part, Store};
use glint_core::archive::StageProgress;
use glint_core::doctext::Reading;
use glint_core::host::PathResolver;
use glint_core::host::async_runtime::spawn_blocking;
use glint_explorer::explorer::{self, Doing};
use glint_explorer::platform::file_dialog;
use glint_kit::kit::prelude::*;
use glint_kit::{i18n, t};
use glint_model::entries::FileEntry;
use glint_model::paths::into_text;
use glint_views::components::menus::{Entry, Node, Run, on_disk};
use glint_views::components::palette::{self, commands::Also};
use glint_views::components::preview;
use gpui_kit::ClipboardItem;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// How one is run: `fg_extensions::run`. Tests have their own.
pub(crate) type Runs = fn(&Job<'_>, &AtomicBool, &dyn Fn(f64, f64), &mut String) -> Result<Outcome, Error>;

/// The extensions of this window.
pub(crate) struct Extensions {
    pub(crate) store: Store,
    pub(crate) runs: Runs,
    /// Those that are installed, as last read.
    all: Vec<Arc<Installed>>,
    /// The ids of those that can't be used, and why.
    wrong: Vec<(String, SharedString)>,
    /// What the last one that ran wrote down.
    log: Arc<Mutex<String>>,
}

impl Extensions {
    fn log(&self) -> String {
        self.log.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// Keeps what the last one that ran wrote down.
fn keep(log: String, kept: &Mutex<String>) {
    *kept.lock().unwrap_or_else(PoisonError::into_inner) = log;
}

impl Global for Extensions {}

/// A row of one of the menus.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Pick {
    extension: String,
    command: String,
}

/// Whether this window has extensions: not one that keeps nothing, or that answers another program.
pub(crate) fn can_here(cx: &App) -> bool {
    cx.has_global::<Extensions>()
}

pub(crate) fn init(cx: &mut App) {
    if !keeps(cx) || file_dialog::is_one(cx) {
        return;
    }
    let Ok(data) = PathResolver.app_data_dir() else { return };
    init_in(Store::new(data.join("extensions")), fg_extensions::run, cx);
    let store = cx.global::<Extensions>().store.clone();
    drop(spawn_blocking(move || store.tidy()));
    reload(cx);
}

/// Reads anew what is installed, off the window's thread, and has the menus and the preview follow.
pub(crate) fn reload(cx: &mut App) {
    let store = cx.global::<Extensions>().store.clone();
    let read = spawn_blocking(move || store.all());
    cx.spawn(async move |cx| {
        if let Ok(read) = read.await {
            cx.update(|cx| take(read, cx));
        }
    })
    .detach();
}

/// [`init`] with those in `store`, which aren't read yet.
pub(crate) fn init_in(store: Store, runs: Runs, cx: &mut App) {
    cx.set_global(Extensions {
        store,
        runs,
        all: Vec::new(),
        wrong: Vec::new(),
        log: Arc::default(),
    });
    palette::also(cx, in_the_palette);
}

/// [`reload`], done when it returns.
#[cfg(test)]
pub(crate) fn refresh(cx: &mut App) {
    let read = cx.global::<Extensions>().store.all();
    take(read, cx);
}

type Read = Result<(Vec<Installed>, Vec<fg_extensions::Wrong>), Error>;

pub(crate) fn take(read: Read, cx: &mut App) {
    let (all, wrong) = match read {
        Ok((all, wrong)) => (all, wrong),
        // None of them, as nothing says what they are allowed.
        Err(error) => (Vec::new(), vec![(String::new(), error)]),
    };
    let endings: BTreeSet<String> = all
        .iter()
        .filter(|one| one.on)
        .flat_map(|one| &one.manifest.previews)
        .flat_map(|preview| preview.endings.iter().cloned())
        .collect();
    let own = cx.global_mut::<Extensions>();
    own.all = all.into_iter().map(Arc::new).collect();
    own.wrong = wrong.into_iter().map(|(id, error)| (id, words(&error))).collect();
    preview::show_for(cx, endings, read_file);
    cx.refresh_windows();
}

/// Those that are on.
fn on(cx: &App) -> impl Iterator<Item = &Arc<Installed>> {
    let own = cx.try_global::<Extensions>();
    own.into_iter().flat_map(|own| &own.all).filter(|one| one.on)
}

/// Why, in words.
pub(crate) fn words(error: &Error) -> SharedString {
    match error {
        Error::NoManifest => t!("There is no extension in it: the file extension.json is missing."),
        Error::Manifest(why) => t!("Its extension.json can't be used: {reason}", reason = why),
        Error::TooLarge => t!("It is too large for an extension."),
        Error::Zip => t!("The zip file is damaged, or isn't one."),
        Error::NotGitHub => t!("This isn't the address of a repository on GitHub."),
        Error::NotThere => t!("There is no public repository at this address."),
        Error::Network(why) => t!("Couldn't fetch it: {reason}", reason = why),
        Error::Stopped => t!("The extension took too long or broke off."),
        Error::TooMany => t!("Too much is selected for an extension. Select less at once."),
        Error::Cancelled => t!("Stopped"),
        Error::Threw(why) => why.clone().into(),
        Error::Io(error) => error.to_string().into(),
    }
}

/// The commands that can do something with `items` of the folder shown, or with that when there are none.
fn fitting<'a>(items: &[&FileEntry], cx: &'a App) -> Vec<(&'a Arc<Installed>, &'a Command)> {
    let there = if items.is_empty() {
        shown(cx).folder
    } else {
        // Nothing of an archive or the Recycle Bin is a file that could be read.
        items.iter().all(|entry| on_disk(entry))
    };
    if !there {
        return Vec::new();
    }
    let fits = |command: &&Command| command.fits(items.iter().map(|entry| (entry.dir, entry.ext())));
    on(cx)
        .flat_map(|one| {
            one.manifest
                .commands
                .iter()
                .filter(fits)
                .map(move |command| (one, command))
        })
        .collect()
}

fn pick(one: &Installed, command: &Command) -> Pick {
    Pick {
        extension: one.manifest.id.clone(),
        command: command.id.clone(),
    }
}

fn language() -> &'static str {
    i18n::language().code()
}

/// The rows for `items` in their menu, or for the folder shown: one that has them all.
pub(crate) fn rows(items: &[&FileEntry], cx: &App) -> Vec<Node> {
    let mut rows = Vec::new();
    let mut last: Option<&str> = None;
    for (one, command) in fitting(items, cx) {
        let id = one.manifest.id.as_str();
        if last.is_some_and(|last| last != id) {
            rows.push(Node::Separator);
        }
        last = Some(id);
        let title = command.title.in_language(language()).to_owned();
        rows.push(Entry::pick(title.into(), IconName::Blocks, pick(one, command)).node());
    }
    if rows.is_empty() {
        return rows;
    }
    vec![Node::Menu {
        label: t!("Extensions"),
        icon: Some(IconName::Blocks),
        disabled: false,
        items: rows,
    }]
}

/// The commands that can do something now, for the palette.
fn in_the_palette(cx: &App) -> Vec<Also> {
    let chosen = chosen(cx);
    let chosen: Vec<&FileEntry> = chosen.iter().collect();
    let also = |(one, command): (&Arc<Installed>, &Command)| Also {
        id: ["extension", &one.manifest.id, &command.id].join("-"),
        label: t!(
            "{extension}: {command}",
            extension = one.manifest.name.in_language(language()),
            command = command.title.in_language(language())
        ),
        icon: IconName::Blocks,
        run: Run::pick(pick(one, command)),
    };
    let mut all: Vec<Also> = fitting(&chosen, cx).into_iter().map(also).collect();
    // What is for the folder stays there with something selected in it.
    if !chosen.is_empty() {
        let folders = fitting(&[], cx).into_iter();
        all.extend(folders.filter(|(_, command)| command.on == On::Background).map(also));
    }
    all
}

/// Runs what was chosen in a menu, if it was one of these.
pub(crate) fn chose(run: &Run, window: &mut Window, cx: &mut App) {
    if let Some(pick) = run.picked::<Pick>().cloned() {
        start(&pick, window, cx);
    }
}

/// The folders in which no extension makes anything: GFiles' own.
fn closed() -> Vec<PathBuf> {
    let data = [PathResolver.shared_data_dir(), PathResolver.shared_local_data_dir()];
    let exe = std::env::current_exe().ok();
    let program = exe.as_deref().and_then(Path::parent).map(PathBuf::from);
    data.into_iter().flatten().chain(program).collect()
}

fn start(pick: &Pick, window: &mut Window, cx: &mut App) {
    let Some(one) = on(cx).find(|one| one.manifest.id == pick.extension).cloned() else {
        return;
    };
    let Some(command) = one.manifest.commands.iter().find(|command| command.id == pick.command) else {
        return;
    };
    let mut chosen = chosen(cx);
    if command.on == On::Background {
        chosen.clear();
    }
    // Something else may be selected since the menu opened.
    let still = fitting(&chosen.iter().collect::<Vec<_>>(), cx);
    if !still
        .iter()
        .any(|(other, own)| Arc::ptr_eq(other, &one) && own.id == command.id)
    {
        return;
    }
    let items: Vec<Item> = chosen
        .iter()
        .map(|entry| Item {
            path: entry.path.clone(),
            folder: entry.dir,
            size: entry.size,
        })
        .collect();
    // Of results and other lists the folder isn't one that things are made in.
    let folder = shown(cx).folder.then(|| folder(cx)).flatten();
    let title: SharedString = command.title.in_language(language()).to_owned().into();
    let doing = Doing::Own(t!("{command} is running", command = title).to_string());
    let (runs, id, language) = (cx.global::<Extensions>().runs, command.id.clone(), language());
    let shows = folder.clone();
    let work = move |stop: &AtomicBool, sink: &async_channel::Sender<StageProgress>| {
        let job = Job {
            extension: &one,
            part: Part::Command(&id),
            items: &items,
            folder: folder.as_deref(),
            language,
            closed: &closed(),
        };
        let mut log = String::new();
        let far = |done, total| {
            sink.try_send(far(done, total)).ok();
        };
        (runs(&job, stop, &far, &mut log), log)
    };
    let running = explorer::explorer(cx).update(cx, |e, cx| e.run_work(doing, work, cx));
    window
        .spawn(cx, async move |cx| {
            let Some((done, log)) = running.await else { return };
            cx.update(|window, cx| {
                keep(log, &cx.global::<Extensions>().log);
                if let Some(folder) = shows {
                    explorer::explorer(cx).update(cx, |e, cx| e.reload_folder(&into_text(folder), cx));
                }
                tell(done, title, window, cx);
            })
            .ok();
        })
        .detach();
}

/// How far it is, in thousandths, whatever it counts in.
fn far(done: f64, total: f64) -> StageProgress {
    let part = if total > 0. { (done / total).clamp(0., 1.) } else { 0. };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "between 0 and 1000, or 0 for what is no number"
    )]
    let done = (part * 1000.) as u64;
    StageProgress { done, total: 1000 }
}

/// Says how it went.
fn tell(done: Result<Outcome, Error>, title: SharedString, window: &mut Window, cx: &mut App) {
    match done {
        Ok(done) => {
            if let Some(text) = done.copied {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
            let says = done.message.map_or_else(|| t!("Done"), SharedString::from);
            window.push_notification(Notification::success(says).title(title), cx);
        }
        // Who stopped it knows.
        Err(Error::Cancelled) => {}
        Err(error) => {
            let title = t!("It didn't work: {action}", action = title);
            window.push_notification(Notification::error(words(&error)).title(title), cx);
        }
    }
}

/// Ends a preview that nobody waits for any more.
struct Ends(Arc<AtomicBool>);

impl Drop for Ends {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// What the extension for `entry` makes of it, for the preview.
fn read_file(entry: &FileEntry, cx: &mut App) -> preview::sources::Fut<Result<Reading, SharedString>> {
    let found = on(cx).find_map(|one| {
        let preview = one.manifest.previews.iter();
        let preview = preview
            .into_iter()
            .find(|preview| preview.endings.iter().any(|ending| ending == entry.ext()))?;
        Some((one.clone(), preview.id.clone()))
    });
    let Some((one, id)) = found else {
        return Box::pin(async { Ok(Reading::default()) });
    };
    let own = cx.global::<Extensions>();
    let (runs, kept) = (own.runs, own.log.clone());
    let item = Item {
        path: entry.path.clone(),
        folder: false,
        size: entry.size,
    };
    let language = language();
    let ends = Ends(Arc::new(AtomicBool::new(false)));
    let stop = ends.0.clone();
    let running = spawn_blocking(move || {
        let job = Job {
            extension: &one,
            part: Part::Preview(&id),
            items: &[item],
            folder: None,
            language,
            closed: &[],
        };
        let mut log = String::new();
        let done = runs(&job, &stop, &|_, _| {}, &mut log);
        if !log.is_empty() {
            keep(log, &kept);
        }
        done
    });
    Box::pin(async move {
        let _ends = ends;
        let done = running.await.map_err(|error| SharedString::from(error.to_string()))?;
        let done = done.map_err(|error| words(&error))?;
        Ok(Reading {
            text: done.markdown,
            more: done.more,
            ..Reading::default()
        })
    })
}

/// Shows the dialog with all of them.
pub(crate) fn manage(window: &mut Window, cx: &mut App) {
    if can_here(cx) {
        drop(dialog::show(window, cx));
    }
}

/// Also says for the menus which rows are left.
#[cfg(test)]
pub(crate) fn titles(nodes: &[Node]) -> Vec<String> {
    let mut titles = Vec::new();
    for node in nodes {
        match node {
            Node::Menu { items, .. } => titles.extend(self::titles(items)),
            Node::Item(entry) => titles.push(entry.label.to_string()),
            _ => {}
        }
    }
    titles
}
