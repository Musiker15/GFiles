//! What Files can do with files and folders and Glint can't: shortcuts, a folder with the selection in it, flattening a
//! folder, converting, installing, running in another way, pictures on the screen. [`rules`] says where each fits.

mod convert;
pub(crate) mod extract;
mod new_database;
mod new_folders;
mod new_item;
mod new_shortcut;
mod new_stream;
mod packages;
pub(crate) mod pdf;
pub(crate) mod rows;
pub(crate) mod rules;
mod system;

use crate::actions::explorer;
use crate::git::{self, Command};
use crate::keys;
use crate::locked;
use crate::window::FilesWindow;
use extract::Where;
use fg_actions::{Failure, Plan, Setup};
use glint_core::shift::{Folder, Shift};
use glint_explorer::explorer::{self, NavOptions, OPENED_UNASKED, Tab, UndoAction, UndoWhat};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::english;
use glint_model::entries::FileEntry;
use glint_model::format::plural;
use glint_model::location::Location;
use glint_model::merged;
use glint_model::paths::into_text;
use glint_views::dialogs::{self, Question};
use rules::Shown;
use std::path::{Path, PathBuf};
pub(crate) use system::Job;
#[cfg(test)]
pub(crate) use system::{System, Uses};

macro_rules! file_actions {
    ($($which:ident, $action:ident, $words:expr, $icon:ident;)*) => {
        /// One of the actions.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub(crate) enum FileAction {
            $($which,)*
        }

        impl FileAction {
            pub(crate) const ALL: [Self; [$(Self::$which),*].len()] = [$(Self::$which),*];

            /// Its command, for keys and the palette.
            pub(crate) fn command(self) -> Box<dyn Action> {
                match self {
                    $(Self::$which => Box::new(keys::$action),)*
                }
            }

            /// What it is called, in English.
            pub(crate) const fn words(self) -> &'static str {
                match self {
                    $(Self::$which => $words,)*
                }
            }

            pub(crate) const fn icon(self) -> IconName {
                match self {
                    $(Self::$which => IconName::$icon,)*
                }
            }
        }

        /// Its commands, as the palette offers them.
        pub(crate) static OFFERED: &[glint_kit::actions::Offered] = &[
            $((|| Box::new(keys::$action), $words),)*
        ];

        /// Answers the commands of all of them on the window's root.
        pub(crate) fn on_root(root: Stateful<Div>, cx: &mut Context<FilesWindow>) -> Stateful<Div> {
            root$(.on_action(cx.listener(|_, _: &keys::$action, window, cx| run(FileAction::$which, window, cx))))*
        }
    };
}

file_actions! {
    NewItem, NewItem, english!("New item…"), FilePlus;
    NewShortcut, NewShortcut, english!("New shortcut…"), Link;
    NewFolders, NewFolders, english!("New folders from a list…"), ListTree;
    NewDatabase, NewDatabase, english!("New SQLite database"), Database;
    Duplicate, DuplicateItems, english!("Duplicate"), CopyPlus;
    NewLocked, NewLockedFolder, english!("New folder with a password…"), FolderLock;
    Protect, ProtectFolder, english!("Protect with a password…"), FolderLock;
    Rules, FolderRules, english!("Rules…"), ListChecks;
    Shortcut, CreateShortcut, english!("Create shortcut"), Link;
    FolderWithSelection, FolderWithSelection, english!("Create folder with selection"), FolderPlus;
    Stream, CreateStream, english!("Create alternate data stream…"), Layers;
    Flatten, FlattenFolder, english!("Flatten folder…"), FolderInput;
    ExtractFiles, ExtractFiles, english!("Extract files…"), FolderArchive;
    ExtractHere, ExtractHere, english!("Extract here"), ArchiveRestore;
    ExtractSmart, ExtractSmart, english!("Extract here (smart)"), ArchiveRestore;
    ExtractToFolder, ExtractToFolder, english!("Extract to a folder of its own"), ArchiveRestore;
    Convert, ConvertFiles, english!("Convert…"), Repeat;
    PdfCombine, CombinePdfs, english!("Combine PDFs…"), Combine;
    PdfPages, EditPdfPages, english!("Pages of the PDF…"), LayoutGrid;
    PdfSmaller, ShrinkPdfs, english!("Make PDFs smaller…"), Shrink;
    PdfLock, LockPdf, english!("Set a password for the PDF…"), Lock;
    PdfUnlock, UnlockPdf, english!("Remove the password of the PDF…"), LockOpen;
    Database, EditDatabase, english!("Edit database"), Database;
    PinToStart, PinToStart, english!("Pin to Start"), Pin;
    WhoHolds, WhoHolds, english!("Who has it open?"), Lock;
    InstallCertificate, InstallCertificate, english!("Install certificate"), ShieldCheck;
    InstallFont, InstallFont, english!("Install font"), Type;
    InstallDriver, InstallDriver, english!("Install driver"), HardDrive;
    InstallPackage, InstallPackage, english!("Install package"), Package;
    RepairPackage, RepairPackage, english!("Repair package"), Wrench;
    UninstallPackage, UninstallPackage, english!("Uninstall package"), CircleX;
    RunAsAnotherUser, RunAsAnotherUser, english!("Run as another user"), UserRound;
    RunWithPowerShell, RunWithPowerShell, english!("Run with PowerShell"), SquareTerminal;
    TerminalAsAdmin, TerminalAsAdmin, english!("Open in Terminal as administrator"), SquareTerminal;
    PlayAll, PlayAll, english!("Play all"), Play;
    LockScreen, SetLockScreen, english!("Set as lock screen picture"), Lock;
    Slideshow, SetSlideshow, english!("Set as desktop slideshow"), Images;
    Notepad, EditInNotepad, english!("Edit in Notepad"), NotebookPen;
    GitFetch, GitFetch, english!("Git: Fetch"), RefreshCw;
    GitPull, GitPull, english!("Git: Pull"), ArrowDown;
    GitPush, GitPush, english!("Git: Push"), ArrowUp;
    GitSync, GitSync, english!("Git: Sync"), ArrowUpDown;
    GitNewBranch, GitNewBranch, english!("Git: Create branch…"), GitBranch;
    GitInit, GitInit, english!("Git: Initialize repository"), FolderGit2;
    GitClone, GitClone, english!("Git: Clone repository…"), Download;
    OpenInEditor, OpenInEditor, english!("Open the folder in the code editor"), Code;
    OpenRepoInEditor, OpenRepoInEditor, english!("Open the repository in the code editor"), Code;
    OpenLog, OpenLog, english!("Open the log"), FileText;
    OpenLogFolder, OpenLogFolder, english!("Open the log's folder"), FolderOpen;
    OpenSettingsFile, OpenSettingsFile, english!("Edit the settings file"), FileCog;
}

/// Whether `tab` shows a folder that tools and programs can work in: none in an archive or on a phone, no results, and one
/// that Windows lets us in.
pub(crate) fn is_on_disk(tab: &Tab) -> bool {
    let is_there = tab.archive().is_none() && !tab.is_closed() && !tab.is_recycle_bin() && !tab.location.is_on_device();
    tab.shows_a_folder() && is_there
}

/// What the active tab shows, for the rules.
pub(crate) fn shown(cx: &App) -> Shown {
    let explorer = explorer::explorer(cx).read(cx);
    explorer.active_tab().map_or_else(Shown::default, |tab| {
        let folder = is_on_disk(tab);
        Shown {
            folder,
            nothing: tab.is_this_pc(),
            git: git::place(folder, cx),
            editor: fg_views::settings::editor(cx).is_some(),
            pdf: fg_views::choices::choices(cx).pdf_tools,
        }
    })
}

/// What is selected in the active tab.
pub(crate) fn chosen(cx: &App) -> Vec<FileEntry> {
    let explorer = explorer::explorer(cx).read(cx);
    let tab = explorer.active_tab();
    tab.map(|tab| tab.rows.chosen(&tab.selection).into_iter().cloned().collect())
        .unwrap_or_default()
}

/// Whether the command called `name` can do something now. None for a command that isn't one of these.
pub(crate) fn can(name: &str, cx: &App) -> Option<bool> {
    let action = FileAction::ALL.into_iter().find(|one| one.command().name() == name)?;
    let explorer = explorer::explorer(cx).read(cx);
    let rows = explorer
        .active_tab()
        .map(|tab| tab.rows.chosen(&tab.selection))
        .unwrap_or_default();
    Some(rules::fits(action, shown(cx), &rows))
}

/// Where the app keeps its settings and its log.
fn data_folder() -> PathBuf {
    glint_core::host::PathResolver.app_data_dir().unwrap_or_default()
}

/// The folder the active tab shows. Of a library it is the one that gets what is made in it.
pub(crate) fn folder(cx: &App) -> Option<PathBuf> {
    let explorer = explorer::explorer(cx).read(cx);
    explorer
        .active_tab()
        .map(|tab| merged::target(&tab.location.to_path_buf()))
}

/// Does `action` with what is selected, if it fits.
pub(crate) fn run(action: FileAction, window: &mut Window, cx: &mut App) {
    let chosen = chosen(cx);
    if !rules::fits(action, shown(cx), &chosen.iter().collect::<Vec<_>>()) {
        return;
    }
    let paths: Vec<PathBuf> = chosen.iter().map(|entry| entry.path.clone()).collect();
    let words = glint_kit::i18n::translate(action.words());
    let verb = |verb: &'static str| Job::Verb {
        verb,
        paths: paths.clone(),
    };
    let first = paths.first().cloned().unwrap_or_default();
    let job = match action {
        FileAction::Shortcut => return shortcuts(paths, window, cx),
        FileAction::FolderWithSelection => return with_selection(paths, window, cx),
        FileAction::Flatten => return ask_to_flatten(first, window, cx),
        // As Enter does, which asks before many.
        FileAction::PlayAll => return explorer(cx, |e, cx| e.open_selection(e.active_pane(), cx)),
        FileAction::NewItem => return new_item::open(window, cx),
        FileAction::NewFolders => return new_folders::open(window, cx),
        FileAction::Duplicate => return explorer(cx, |e, cx| e.duplicate(cx).detach()),
        FileAction::NewShortcut => return new_shortcut::open(folder(cx).unwrap_or_default(), window, cx),
        FileAction::NewDatabase => return new_database::open(folder(cx).unwrap_or_default(), window, cx),
        FileAction::NewLocked => {
            return locked::ask_for_new(folder(cx).unwrap_or_default(), window, cx);
        }
        FileAction::Protect => return locked::ask_to_protect(first, window, cx),
        FileAction::Rules => {
            // Without anything selected they are the shown folder's.
            let of = paths.into_iter().next().or_else(|| folder(cx)).unwrap_or_default();
            return crate::rules::open(of, window, cx);
        }
        FileAction::Stream => return new_stream::open(paths, window, cx),
        FileAction::WhoHolds => return dialogs::held::who(first, window, cx),
        FileAction::Convert => return convert::open(paths, window, cx),
        FileAction::PdfCombine => return pdf::combine(paths, window, cx),
        FileAction::PdfPages => return pdf::pages(paths, window, cx),
        FileAction::PdfSmaller => return pdf::smaller(paths, window, cx),
        FileAction::PdfLock => return pdf::lock(paths, window, cx),
        FileAction::PdfUnlock => return pdf::unlock(paths, window, cx),
        FileAction::Database => return crate::database::open(first, window, cx),
        FileAction::ExtractFiles => return extract::open(paths, window, cx),
        FileAction::ExtractHere => return extract::extract(paths, Where::Here, window, cx),
        FileAction::ExtractSmart => return extract::extract(paths, Where::Smart, window, cx),
        FileAction::ExtractToFolder => return extract::extract(paths, Where::OwnFolder, window, cx),
        FileAction::PinToStart => match folder(cx) {
            Some(folder) if paths.is_empty() => Job::Verb {
                verb: "pintostartscreen",
                paths: vec![folder],
            },
            _ => verb("pintostartscreen"),
        },
        FileAction::InstallCertificate => Job::Certificates(paths),
        FileAction::InstallFont => Job::Fonts(paths),
        FileAction::RunAsAnotherUser => verb("runasuser"),
        FileAction::InstallDriver => Job::Driver(first),
        FileAction::InstallPackage => Job::Package(Setup::Install, first),
        FileAction::RepairPackage => Job::Package(Setup::Repair, first),
        FileAction::UninstallPackage => Job::Package(Setup::Uninstall, first),
        FileAction::RunWithPowerShell => Job::PowerShell(first),
        FileAction::TerminalAsAdmin => Job::TerminalAsAdmin(folder(cx).unwrap_or_default()),
        FileAction::LockScreen => Job::LockScreen(first),
        FileAction::Slideshow => Job::Slideshow(paths),
        FileAction::Notepad if paths.len() > OPENED_UNASKED => return ask_for_notepad(paths, window, cx),
        FileAction::Notepad => Job::Notepad(paths),
        FileAction::GitFetch => return git::run(Command::Fetch, window, cx),
        FileAction::GitPull => return git::run(Command::Pull, window, cx),
        FileAction::GitPush => return git::run(Command::Push, window, cx),
        FileAction::GitSync => return git::run(Command::Sync, window, cx),
        FileAction::GitNewBranch => return git::run(Command::NewBranch, window, cx),
        FileAction::GitInit => return git::run(Command::Init, window, cx),
        FileAction::GitClone => return git::run(Command::Clone, window, cx),
        FileAction::OpenInEditor => return git::run(Command::OpenInEditor, window, cx),
        FileAction::OpenRepoInEditor => return git::run(Command::OpenRepoInEditor, window, cx),
        FileAction::OpenLog => Job::Notepad(vec![data_folder().join("panics.log")]),
        FileAction::OpenLogFolder => {
            let folder = Location::from_path(data_folder());
            return explorer(cx, |e, cx| e.navigate(folder, NavOptions::default(), cx));
        }
        FileAction::OpenSettingsFile => {
            let says = t!(
                "{app} writes this file while it runs. Close {app} before you save a change.",
                app = crate::NAME
            );
            window.push_notification(Notification::info(says), cx);
            Job::Notepad(vec![data_folder().join("state.json")])
        }
    };
    let doing = system::start(job, window, cx);
    window
        .spawn(cx, async move |cx| {
            let done = doing.await;
            cx.update(|window, cx| match (done, action) {
                (Err(failure), _) => tell(&words, &failure, window, cx),
                (Ok(_), FileAction::InstallFont) => said(t!("Installed for you"), window, cx),
                (Ok(_), FileAction::LockScreen) => said(t!("The lock screen shows this picture now"), window, cx),
                (Ok(_), FileAction::Slideshow) => said(t!("The pictures take turns on the desktop now"), window, cx),
                // Windows shows the rest itself.
                (Ok(_), _) => {}
            })
            .ok();
        })
        .detach();
}

/// Asks before a window of the editor opens for each of `files`.
fn ask_for_notepad(files: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    let what = plural(files.len(), "file");
    let (question, open) = (t!("Open {what}?", what = what), t!("Open {what}", what = what));
    dialogs::confirm(
        window,
        cx,
        t!("Open files"),
        question,
        open,
        Question::Plain,
        move |window, cx| {
            system::start(Job::Notepad(files.clone()), window, cx).detach();
        },
    );
}

fn said(words: SharedString, window: &mut Window, cx: &mut App) {
    window.push_notification(Notification::success(words), cx);
}

/// Says that what is called `words` didn't work, unless someone said no to Windows' question themself.
fn tell(words: &SharedString, failure: &Failure, window: &mut Window, cx: &mut App) {
    if !matches!(failure, Failure::Declined) {
        failed(words, failure.to_string(), window, cx);
    }
}

fn failed(words: &SharedString, reason: String, window: &mut Window, cx: &mut App) {
    let title = t!("It didn't work: {action}", action = words);
    window.push_notification(Notification::error(reason).title(title), cx);
}

/// Selects `paths` in the folder shown, if that is still `folder`, and starts renaming the first with `rename`.
fn select(folder: &Path, paths: Vec<PathBuf>, rename: bool, cx: &mut App) {
    let here = Location::from_path(folder);
    let explorer = explorer::explorer(cx);
    let showing = explorer.update(cx, |e, cx| {
        let there = e
            .active_tab()
            .is_some_and(|tab| tab.shows_a_folder() && tab.location.same(&here));
        there.then(|| {
            let options = NavOptions {
                select: Some(paths.clone()),
                no_history: true,
                quiet: true,
                ..NavOptions::default()
            };
            e.navigate_task(here, options, cx)
        })
    });
    let Some(showing) = showing else { return };
    cx.spawn(async move |cx| {
        if showing.await && rename {
            explorer.update(cx, |e, cx| e.begin_rename(paths.first().map(PathBuf::as_path), cx));
        }
    })
    .detach();
}

/// A shortcut beside each of `items`. Where none can be made, the desktop is offered.
fn shortcuts(items: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    make_shortcuts(items, None, window, cx);
}

/// Shortcuts to `items`, each beside it or all in `folder`.
fn make_shortcuts(items: Vec<PathBuf>, folder: Option<PathBuf>, window: &mut Window, cx: &mut App) {
    // For translators: the name of a new shortcut, as File Explorer names it. {name} is what it leads to.
    let usual = t!("{name} - Shortcut", name = "{name}").to_string();
    let doing = system::start(
        Job::Shortcuts {
            items: items.clone(),
            folder: folder.clone(),
            usual,
        },
        window,
        cx,
    );
    let wanted = items.len();
    window
        .spawn(cx, async move |cx| {
            let done = doing.await;
            cx.update(|window, cx| match done {
                Ok(made) => {
                    if made.len() < wanted {
                        let some = t!(
                            "Only {made} of {all} could be made.",
                            made = made.len(),
                            all = plural(wanted, "shortcut")
                        );
                        failed(&t!("Create shortcut"), some.to_string(), window, cx);
                    }
                    made_shortcuts(made, cx);
                }
                Err(failure) if folder.is_none() => offer_desktop(items, &failure, window, cx),
                Err(failure) => tell(&t!("Create shortcut"), &failure, window, cx),
            })
            .ok();
        })
        .detach();
}

/// Ctrl+Z takes `made` away again, and they are selected.
fn made_shortcuts(made: Vec<PathBuf>, cx: &mut App) {
    let Some(first) = made.first() else { return };
    let what = match made.as_slice() {
        [one] => name_of(one),
        _ => plural(made.len(), "shortcut"),
    };
    let folder = first.parent().map(Path::to_path_buf).unwrap_or_default();
    explorer(cx, |e, cx| {
        e.remember_undo(UndoWhat::Link(what), UndoAction::Recycle(made.clone()), cx);
    });
    select(&folder, made, false, cx);
}

/// `Dialogs/DynamicDialogFactory`, `GetFor_ShortcutNotCreated`: the desktop always takes one.
fn offer_desktop(items: Vec<PathBuf>, failure: &Failure, window: &mut Window, cx: &mut App) {
    let Some(desktop) = desktop(cx).filter(|_| !matches!(failure, Failure::Declined)) else {
        return tell(&t!("Create shortcut"), failure, window, cx);
    };
    dialogs::confirm(
        window,
        cx,
        t!("Create shortcut"),
        t!(
            "Windows can't make a shortcut here: {reason} Put it on the desktop instead?",
            reason = failure
        ),
        t!("Put on the desktop"),
        Question::Plain,
        move |window, cx| make_shortcuts(items.clone(), Some(desktop.clone()), window, cx),
    );
}

fn desktop(cx: &App) -> Option<PathBuf> {
    let explorer = explorer::explorer(cx).read(cx);
    let known = explorer.known_folders().iter();
    let mut desktop = known.filter(|known| known.id == explorer::KnownId::Desktop);
    desktop.next().map(|known| known.path.clone())
}

fn name_of(path: &Path) -> String {
    glint_model::paths::base_name(&into_text(path)).to_owned()
}

/// A new folder in the one shown, with `items` in it, whose name can be typed at once. One Ctrl+Z takes back both.
fn with_selection(items: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    let Some(mut shown) = folder(cx) else { return };
    // In a tree they may be further down: the new folder comes where they are, if that is one place.
    if let Some(around) = items.first().and_then(|first| first.parent())
        && items.iter().all(|item| item.parent() == Some(around))
    {
        shown = around.to_path_buf();
    }
    let naming = system::free_folder(shown.clone(), t!("New folder").to_string(), cx);
    window
        .spawn(cx, async move |cx| {
            let made = naming.await;
            let moves = items.into_iter().filter_map(|from| {
                let to = made.join(from.file_name()?);
                Some((from, to))
            });
            let shift = Shift {
                make: vec![Folder::new(made.clone())],
                moves: moves.collect(),
                remove: Vec::new(),
            };
            let Ok(shifting) = cx.update(|_, cx| shift_now(shift, cx)) else {
                return;
            };
            let shifted = shifting.await;
            cx.update(|window, cx| {
                if let Err(reason) = shifted {
                    failed(&t!("Create folder with selection"), reason, window, cx);
                }
                select(&shown, vec![made], true, cx);
            })
            .ok();
        })
        .detach();
}

fn shift_now(shift: Shift, cx: &mut App) -> Task<Result<(), String>> {
    explorer::explorer(cx).update(cx, |e, cx| e.shift(shift, cx))
}

/// Says what flattening `root` comes to and asks for it.
fn ask_to_flatten(root: PathBuf, window: &mut Window, cx: &mut App) {
    let planning = system::plan_flatten(root.clone(), cx);
    window
        .spawn(cx, async move |cx| {
            let planned = planning.await;
            cx.update(|window, cx| {
                let title = t!("Flatten folder");
                let plan = match planned {
                    Ok(plan) => plan,
                    Err(error) => return tell(&title, &Failure::Windows(error), window, cx),
                };
                let name = name_of(&root);
                if plan.moves.is_empty() {
                    let says = if plan.left.is_empty() && plan.closed.is_empty() {
                        t!("There are no files in the folders of “{name}”.", name = name)
                    } else {
                        t!("Nothing in the folders of “{name}” can move: “{name}” has files with the same names, or the folders can't be read.", name = name)
                    };
                    return window.push_notification(Notification::info(says).title(title), cx);
                }
                let files = plural(plan.moves.len(), "file");
                let mut says = t!(
                    "{files} move out of the folders in “{name}” into “{name}” itself. Folders that are empty then are removed.",
                    files = files,
                    name = name
                )
                .to_string();
                if !plan.left.is_empty() {
                    let stay = plural(plan.left.len(), "file");
                    says.push(' ');
                    says.push_str(&t!("{files} stay where they are, because there is one with that name already.", files = stay));
                }
                if !plan.closed.is_empty() {
                    let closed = plural(plan.closed.len(), "folder");
                    says.push(' ');
                    says.push_str(&t!("{folders} can't be read and stay as they are.", folders = closed));
                }
                dialogs::confirm(window, cx, title, says.into(), t!("Flatten"), Question::Plain, move |window, cx| {
                    flatten(&root, plan.clone(), window, cx);
                });
            })
            .ok();
        })
        .detach();
}

/// Does what `plan` says with the folder `root`. One Ctrl+Z takes it back, the folders that were removed too.
fn flatten(root: &Path, plan: Plan, window: &mut Window, cx: &mut App) {
    let moves = plan.moves.into_iter().filter_map(|from| {
        let to = root.join(from.file_name()?);
        Some((from, to))
    });
    let shift = Shift {
        make: Vec::new(),
        moves: moves.collect(),
        remove: plan.folders,
    };
    let shifting = shift_now(shift, cx);
    window
        .spawn(cx, async move |cx| {
            if let Err(reason) = shifting.await {
                cx.update(|window, cx| failed(&t!("Flatten folder"), reason, window, cx))
                    .ok();
            }
        })
        .detach();
}
