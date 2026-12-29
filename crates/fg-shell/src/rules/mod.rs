//! Rules for the files of a folder: the dialog for them, and those that run by themselves while GFiles does. What a rule
//! is and what it leaves alone is in `fg-rules`.

mod dialog;
mod words;

#[cfg(test)]
pub(crate) use dialog::{Does, Page, Range, RulesDialog, shown};

use crate::background;
use fg_rules::{Action, AtThem, Becomes, Chosen, File, Folder, Handled, Refused, Rule, Saved, Settling, Step, Why};
use glint_core::recycle::is_taken;
use glint_explorer::core_bridge;
use glint_explorer::explorer::{self, Tidied, Tidy};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::format::{now_ms, plural};
use glint_model::paths::into_text;
use glint_views::dialogs::batch_rename::{Item, Media, core_source, lacks_details, name_by, wants_details};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

/// How often the folders whose rules run by themselves are looked at.
pub(crate) const LOOKS: Duration = Duration::from_secs(20);

/// How long a file that couldn't be tidied is left alone before it is tried again.
const TRIES_AGAIN: Duration = Duration::from_mins(10);

/// What rules that run by themselves know of the files. The rules and what they did are read anew each time: every
/// window of GFiles is a process of its own, and all of them can change the rules.
struct Rules {
    /// Where they are kept.
    place: PathBuf,
    watched: HashMap<PathBuf, Watched>,
}

impl Global for Rules {}

/// What was seen of a folder.
#[derive(Default)]
struct Watched {
    /// By these rules. Others begin anew.
    rules: Vec<Rule>,
    settling: Settling,
    /// The files that couldn't be tidied, and since when.
    failed: HashMap<PathBuf, (File, Instant)>,
}

/// Has rules be kept in `place`.
pub(crate) fn begin(place: PathBuf, cx: &mut App) {
    cx.set_global(Rules {
        place,
        watched: HashMap::new(),
    });
}

/// Where the rules are kept.
fn place(cx: &mut App) -> Option<PathBuf> {
    if !cx.has_global::<Rules>() {
        begin(fg_rules::folder()?, cx);
    }
    Some(cx.global::<Rules>().place.clone())
}

/// Has those rules run by themselves that are to, for as long as the app does.
pub(crate) fn start(cx: &mut App) {
    if place(cx).is_none() {
        return;
    }
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(LOOKS).await;
            round(cx).await;
        }
    })
    .detach();
}

/// What the dialog begins with, or why there is none.
enum Begin {
    Refused(Refused),
    Failed(String),
    /// A newer GFiles made rules that this one can't read.
    Newer,
    With(Box<Folder>, AtThem),
}

/// Opens the dialog for the rules of `folder`, or says why that can't have any.
pub(crate) fn open(folder: PathBuf, window: &mut Window, cx: &mut App) {
    let Some(place) = place(cx) else { return };
    // A share that is asleep takes a while.
    let looking = cx.background_spawn(async move {
        if let Some(why) = fg_rules::refused(&folder) {
            return Begin::Refused(why);
        }
        // First of all, so that no rule runs with what is changed then.
        let begun = AtThem::begin(&place).and_then(|at_them| Ok((Saved::load(&place)?, at_them)));
        match begun {
            Ok((saved, _)) if saved.is_strange(&folder) => Begin::Newer,
            Ok((saved, at_them)) => Begin::With(Box::new(saved.of(&folder)), at_them),
            Err(error) => Begin::Failed(error.to_string()),
        }
    });
    window
        .spawn(cx, async move |cx| {
            let begin = looking.await;
            cx.update(|window, cx| {
                let says = match begin {
                    Begin::With(rules, at_them) => return dialog::show(*rules, at_them, window, cx),
                    Begin::Refused(why) => Notification::info(words::refused(why)).title(t!("Rules")),
                    Begin::Newer => {
                        Notification::error(t!("A newer GFiles made them.")).title(t!("Couldn't read the rules"))
                    }
                    Begin::Failed(why) => Notification::error(why).title(t!("Couldn't read the rules")),
                };
                window.push_notification(says, cx);
            })
            .ok();
        })
        .detach();
}

/// Keeps `folder` as its rules are now, which were `before`. `anew` when a rule changed: what the ones before made of a
/// file then doesn't keep it from these. When another window changed them since, those that hold come back instead.
///
/// # Errors
///
/// Why they couldn't be written.
fn keep(before: &Folder, folder: &Folder, anew: bool, cx: &mut App) -> Result<Option<Folder>, String> {
    let place = place(cx).unwrap_or_default();
    let others = Saved::change(&place, before, folder.clone()).map_err(|error| error.to_string())?;
    if anew && others.is_none() {
        Handled::change(&place, |handled| handled.rules_changed(&folder.folder)).map_err(|error| error.to_string())?;
    }
    Ok(others)
}

/// What becomes of each of `chosen` by the rules of `folder`.
async fn steps(folder: Folder, chosen: Vec<Chosen>, cx: &mut AsyncApp) -> Vec<Step> {
    let pattern = |chosen: &Chosen| match &folder.rules.get(chosen.rule)?.then {
        Action::Rename(pattern) => Some(pattern),
        _ => None,
    };
    let read = chosen
        .iter()
        .filter(|chosen| pattern(chosen).is_some_and(|pattern| wants_details(pattern)))
        .map(|chosen| into_text(&chosen.file.path));
    let read: Vec<String> = read.collect();
    let details = if read.is_empty() {
        Vec::new()
    } else {
        // Those that couldn't be read say nothing, and stay.
        core_bridge::call((core_source().details)(read.clone()))
            .await
            .unwrap_or_default()
    };
    let details: HashMap<String, Option<Media>> = read.into_iter().zip(details).collect();
    let now = now_ms();
    let planning = cx.background_spawn(async move {
        let names = |file: &File, pattern: &str, number: i64| {
            let item = Item {
                path: into_text(&file.path),
                name: file.name.clone(),
                dir: false,
                modified: file.modified,
            };
            let details = details.get(&item.path).and_then(Option::as_ref);
            if lacks_details(pattern, details) {
                return Err(Why::NoDetail);
            }
            name_by(&item, pattern, number, details, now).ok_or(Why::NoName)
        };
        let mut steps = fg_rules::plan(&folder, chosen, &names);
        for step in &mut steps {
            if step.becomes == Becomes::Recycled && !is_taken(&step.file.path, step.file.size) {
                step.becomes = Becomes::Stays(Why::NoBin);
            }
        }
        steps
    });
    planning.await
}

/// Does `steps`, those that can still be done as planned, as one step of Undo. Gives those that were done, too.
async fn carry_out(steps: Vec<Step>, cx: &mut AsyncApp) -> (Vec<Step>, Tidied) {
    let steps = cx.background_spawn(async move { fg_rules::still_there(steps) }).await;
    let mut tidy = Tidy::default();
    for step in &steps {
        let path = step.file.path.clone();
        match &step.becomes {
            Becomes::At(place) => tidy.moves.push((path, place.clone())),
            Becomes::Recycled => tidy.recycle.push(path),
            Becomes::Stays(_) => {}
        }
    }
    let tidying = cx.update(|cx| explorer::explorer(cx).update(cx, |e, cx| e.tidy(tidy, cx)));
    let tidied = tidying.await;
    let left: HashSet<&PathBuf> = tidied.left.iter().map(|(path, _)| path).collect();
    let is_done = |step: &Step| !left.contains(&step.file.path) && !matches!(step.becomes, Becomes::Stays(_));
    let done = steps.into_iter().filter(is_done).collect();
    (done, tidied)
}

/// Does `steps` for someone who saw them. What was done isn't done again by itself once it is taken back, and `stays`
/// aren't touched by rules that run by themselves. None of these runs before all is done and known.
async fn carry_out_asked(steps: Vec<Step>, stays: Vec<File>, at_them: Option<AtThem>, cx: &mut AsyncApp) -> Tidied {
    // First, as GFiles may end while files are on their way to another drive.
    remember(Vec::new(), stays, cx).await;
    let (done, tidied) = carry_out(steps, cx).await;
    remember(done, Vec::new(), cx).await;
    drop(at_them);
    tidied
}

/// Has `stays` stay as they are when rules run by themselves, which none does before that is known.
fn leave(stays: Vec<File>, at_them: Option<AtThem>, cx: &mut App) {
    cx.spawn(async move |cx| {
        remember(Vec::new(), stays, cx).await;
        drop(at_them);
    })
    .detach();
}

/// Remembers what was `done`, and which files are to stay as they are.
async fn remember(done: Vec<Step>, stays: Vec<File>, cx: &mut AsyncApp) {
    let Some(place) = cx.update(place) else { return };
    let keeping = cx.background_spawn(async move {
        Handled::change(&place, |handled| {
            handled.leave(&stays);
            handled.add(&done);
        })
    });
    if let Err(error) = keeping.await {
        glint_core::crash::note(format_args!("couldn't keep what the rules did: {error}"));
    }
}

/// Runs the rules once that run by themselves. None does while someone is at the rules, in whichever window.
pub(crate) async fn round(cx: &mut AsyncApp) {
    let Some(place) = cx.update(place) else { return };
    let from = place.clone();
    let reading = cx.background_spawn(async move {
        if AtThem::is_any(&from) {
            return Vec::new();
        }
        // Those that can't be read run once they can. The dialog says so.
        let saved = Saved::load(&from).unwrap_or_default();
        saved.by_themselves().cloned().collect::<Vec<Folder>>()
    });
    let folders = reading.await;
    cx.update(|cx| {
        let watched = &mut cx.global_mut::<Rules>().watched;
        watched.retain(|own, _| folders.iter().any(|folder| folder.folder == *own));
    });
    for folder in folders {
        by_itself(folder, &place, cx).await;
    }
}

/// Runs the rules of `folder` for the files that are at rest.
async fn by_itself(folder: Folder, place: &Path, cx: &mut AsyncApp) {
    let mut watched = cx.update(|cx| {
        let watched = cx.global_mut::<Rules>().watched.remove(&folder.folder);
        watched
            .filter(|watched| watched.rules == folder.rules)
            .unwrap_or_else(|| Watched {
                rules: folder.rules.clone(),
                ..Watched::default()
            })
    });
    let now = cx.background_executor().now();
    let (asked, from) = (folder.clone(), place.to_path_buf());
    let looking = cx.background_spawn(async move {
        let chosen = at_rest(&asked, &mut watched, &from, now);
        (watched, chosen)
    });
    let (watched, chosen) = looking.await;
    cx.update(|cx| cx.global_mut::<Rules>().watched.insert(folder.folder.clone(), watched));
    if chosen.is_empty() {
        return;
    }
    let steps = steps(folder.clone(), chosen, cx).await;
    // Looked at again after a while: a folder that isn't there may be later, and what is in a file is slow to read.
    let (stay, steps): (Vec<Step>, Vec<Step>) = steps
        .into_iter()
        .partition(|step| matches!(step.becomes, Becomes::Stays(_)));
    let waits = |files: Vec<File>, cx: &mut AsyncApp| {
        cx.update(|cx| {
            if let Some(watched) = cx.global_mut::<Rules>().watched.get_mut(&folder.folder) {
                let files = files.into_iter().map(|file| (file.path.clone(), (file, now)));
                watched.failed.extend(files);
            }
        });
    };
    waits(stay.into_iter().map(|step| step.file).collect(), cx);
    let (asked, from) = (folder.clone(), place.to_path_buf());
    let still = cx.background_spawn(async move {
        !AtThem::is_any(&from) && Saved::load(&from).is_ok_and(|saved| saved.of(&asked.folder) == asked)
    });
    if steps.is_empty() || !still.await {
        return;
    }
    let tried: Vec<File> = steps.iter().map(|step| step.file.clone()).collect();
    let (done, tidied) = carry_out(steps, cx).await;
    let went: HashSet<PathBuf> = done.iter().map(|step| step.file.path.clone()).collect();
    waits(
        tried.into_iter().filter(|file| !went.contains(&file.path)).collect(),
        cx,
    );
    if tidied.done > 0 {
        cx.update(|cx| tell_hidden(&folder.folder, tidied.done, cx));
    }
    remember(done, Vec::new(), cx).await;
}

/// The files of `folder` that a rule takes now by itself: at rest for a while, open in no program, not left alone by
/// what was done before, and for the Recycle Bin only where there is one. `place` has what was done.
fn at_rest(folder: &Folder, watched: &mut Watched, place: &Path, now: Instant) -> Vec<Chosen> {
    if fg_rules::refused(&folder.folder).is_some() {
        return Vec::new();
    }
    // A stick that is away has none.
    let files = fg_rules::files(&folder.folder, folder.subfolders, &AtomicBool::new(false)).unwrap_or_default();
    let quiet = watched.settling.quiet(&files, now);
    let is_waiting = |file: &File| {
        let failed = watched.failed.get(&file.path);
        failed.is_some_and(|(own, since)| own == file && now.saturating_duration_since(*since) < TRIES_AGAIN)
    };
    let mut chosen = folder.chosen(quiet, now_ms());
    chosen.retain(|chosen| !is_waiting(&chosen.file));
    if chosen.is_empty() {
        return chosen;
    }
    let files: Vec<File> = chosen.iter().map(|chosen| chosen.file.clone()).collect();
    // Without knowing what was put back, nothing is taken.
    let Ok(handled) = Handled::load(place) else {
        return Vec::new();
    };
    let known = handled.known(&files, &folder.folder);
    if !known.back.is_empty()
        && let Err(error) = Handled::change(place, |handled| handled.were_put_back(&known.back))
    {
        glint_core::crash::note(format_args!("couldn't keep what was put back: {error}"));
    }
    chosen.retain(|chosen| {
        let path = &chosen.file.path;
        let recycled = folder.rules.get(chosen.rule).map(|rule| &rule.then) == Some(&Action::Recycle);
        !known.stay.contains(path) && (!recycled || is_taken(path, chosen.file.size)) && fg_rules::is_free(path)
    });
    chosen
}

/// Says with a notification of Windows' what was done while the window is hidden: its own can't be seen then.
fn tell_hidden(folder: &Path, count: usize, cx: &mut App) {
    if !crate::stays() || !background::is_hidden() {
        return;
    }
    cx.show_system_notification(SystemNotification {
        tag: "rules".into(),
        title: t!("Tidied {what} by your rules", what = plural(count, "file")),
        body: into_text(folder).into(),
        actions: Vec::new(),
    });
}
