//! Taking archives apart as Files does: into a folder chosen in a dialog, right into the folder they are in, or there with
//! a folder of their own only where several items would lie about. One with a password asks for it first.

use crate::actions::explorer;
use fg_views::check_box::check_box;
use glint_core::{archive, fsx};
use glint_explorer::core_bridge;
use glint_explorer::explorer::ExtractTo;
use glint_explorer::platform::pickers;
use glint_kit::kit::isolate;
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_model::archives::{is_browsed_ext, split_name, unpacked_name};
use glint_model::paths::{into_text, is_device_path};
use glint_views::components::menus::{Entry, Node};
use glint_views::dialogs::{self, cancel_button, last_line, main_action};
use std::path::{Path, PathBuf};

/// An archive, and where what is in it goes.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Job {
    archive: PathBuf,
    /// Without one it gets a new folder beside it, named after it.
    to: Option<ExtractTo>,
    /// Whether the folder is opened after.
    open: bool,
}

/// Where a command puts what is in an archive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Where {
    /// Right into the folder the archive is in.
    Here,
    /// There too, but several items get a folder of their own.
    Smart,
    /// Into a new folder beside the archive, named after it.
    OwnFolder,
}

/// Archives that were dropped on a folder with the right button, to extract there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Dropped {
    pub(crate) archives: Vec<PathBuf>,
    pub(crate) folder: PathBuf,
    /// Each gets a folder of its own there.
    pub(crate) own: bool,
}

/// The archives that `paths` are by their names, each once: one in several files comes with all of them. `None` when
/// something else is among them.
fn archives_of(paths: &[PathBuf]) -> Option<Vec<PathBuf>> {
    let named = |path: &&PathBuf| {
        let name = into_text(path.file_name().unwrap_or_default());
        let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
        is_browsed_ext(ext) || split_name(&name).is_some()
    };
    let mut archives: Vec<PathBuf> = Vec::new();
    for path in paths.iter().filter(named) {
        if !archives.iter().any(|first| archive::goes_with(path, first)) {
            archives.push(path.clone());
        }
    }
    let known = |path: &PathBuf| {
        archives
            .iter()
            .any(|first| path == first || archive::goes_with(path, first))
    };
    (!archives.is_empty() && paths.iter().all(known)).then_some(archives)
}

/// The rows for `paths` that were dropped on `folder`, when all of them are archives.
pub(super) fn dropped(paths: &[PathBuf], folder: &Path, _: &App) -> Vec<Node> {
    let on_disk = |path: &Path| !is_device_path(&into_text(path)) && path.is_absolute();
    let Some(archives) = archives_of(paths) else {
        return Vec::new();
    };
    let fits = on_disk(folder)
        && paths.iter().all(|path| on_disk(path))
        // Nor is what is in an archive, or a folder that is only called like one.
        && folder.is_dir()
        && paths.iter().all(|path| path.is_file());
    if !fits {
        return Vec::new();
    }
    let row = |label, icon, own| {
        let run = Dropped {
            archives: archives.clone(),
            folder: folder.to_path_buf(),
            own,
        };
        Entry::pick(label, icon, run).node()
    };
    let own = match archives.as_slice() {
        [one] => t!("Extract to “{name}”", name = isolate(folder_name(one))),
        _ => t!("Extract each to a folder of its own"),
    };
    vec![
        row(t!("Extract here"), IconName::ArchiveRestore, false),
        row(own, IconName::FolderArchive, true),
    ]
}

impl Dropped {
    /// Extracts them.
    pub(super) fn extract(self, window: &mut Window, cx: &mut App) {
        let Self { archives, folder, own } = self;
        let jobs = archives.into_iter().map(|archive| Job {
            archive,
            to: Some(if own {
                ExtractTo::Own(folder.clone())
            } else {
                ExtractTo::Into(folder.clone())
            }),
            open: false,
        });
        start(jobs.collect(), window, cx);
    }
}

/// What an archive's own folder is called.
pub(super) fn folder_name(archive: &Path) -> String {
    unpacked_name(&into_text(archive.file_name().unwrap_or_default())).to_owned()
}

/// Extracts each of `archives` in the way `how` says.
pub(crate) fn extract(archives: Vec<PathBuf>, how: Where, window: &mut Window, cx: &mut App) {
    let jobs = archives.into_iter().map(|archive| {
        let folder = archive.parent().unwrap_or(&archive).to_path_buf();
        let to = match how {
            Where::Here => Some(ExtractTo::Into(folder)),
            Where::Smart => Some(ExtractTo::Smart(folder)),
            Where::OwnFolder => None,
        };
        Job {
            archive,
            to,
            open: false,
        }
    });
    start(jobs.collect(), window, cx);
}

/// Starts the jobs whose archives open without a password, and asks for the others' one after the other.
fn start(jobs: Vec<Job>, window: &mut Window, cx: &mut App) {
    window
        .spawn(cx, async move |cx| {
            // All volumes of a RAR may be chosen, and it is extracted once.
            let archives: Vec<PathBuf> = jobs.iter().map(|job| job.archive.clone()).collect();
            let each = cx.background_spawn(async move { archive::one_each(archives) }).await;
            let jobs = jobs.into_iter().filter(|job| each.contains(&job.archive));
            let mut locked = Vec::new();
            for job in jobs {
                let asking = cx.update(|_, cx| {
                    let explorer = glint_explorer::explorer::explorer(cx);
                    explorer.update(cx, |e, cx| e.wants_password(&job.archive, cx))
                });
                let Ok(asking) = asking else { return };
                if let Some(inside) = asking.await {
                    locked.push((job, PathBuf::from(inside)));
                } else if cx.update(|_, cx| run(&job, cx)).is_err() {
                    return;
                }
            }
            cx.update(|window, cx| unlock(locked, window, cx)).ok();
        })
        .detach();
}

fn run(job: &Job, cx: &mut App) {
    explorer(cx, |e, cx| {
        match &job.to {
            Some(to) => e.extract_to(&job.archive, to.clone(), job.open, cx),
            None => e.extract_here(&job.archive, cx),
        }
        .detach();
    });
}

/// Asks for the password of the first of `locked`, each with what in it wants one, and goes on with the rest after it.
fn unlock(mut locked: Vec<(Job, PathBuf)>, window: &mut Window, cx: &mut App) {
    if locked.is_empty() {
        return;
    }
    let (job, inside) = locked.remove(0);
    dialogs::password::ask_archive_password(window, cx, inside, move |window, cx| {
        run(&job, cx);
        // One password can open several, those in one archive for example.
        start(locked.iter().map(|(job, _)| job.clone()).collect(), window, cx);
    });
}

struct Extract {
    archives: Vec<PathBuf>,
    folder: Entity<InputState>,
    open: bool,
    _typed: Subscription,
}

/// Opens the dialog for `archives`.
pub(super) fn open(archives: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    let title = match archives.as_slice() {
        [] => return,
        [one] => t!(
            "Extract “{name}”",
            name = into_text(one.file_name().unwrap_or_default())
        ),
        many => t!(
            "Extract {archives}",
            archives = glint_model::format::plural(many.len(), "archive")
        ),
    };
    let view = cx.new(|cx| Extract::new(archives, window, cx));
    let folder = view.read(cx).folder.clone();
    dialogs::show(window, cx, title, px(480.), view);
    folder.update(cx, |folder, cx| folder.focus(window, cx));
}

impl Extract {
    fn new(archives: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let beside = archives
            .first()
            .and_then(|first| first.parent())
            .unwrap_or_else(|| Path::new(""));
        let suggested = match archives.as_slice() {
            [one] => beside.join(folder_name(one)),
            _ => beside.to_path_buf(),
        };
        let folder = cx.new(|cx| InputState::new(window, cx).default_value(into_text(suggested)));
        let typed = cx.subscribe_in(&folder, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.go(window, cx),
            _ => cx.notify(),
        });
        Self {
            archives,
            folder,
            open: false,
            _typed: typed,
        }
    }

    /// The folder that is typed, as a whole path.
    fn to(&self, cx: &App) -> Option<PathBuf> {
        let typed = self.folder.read(cx).value();
        let typed = typed.trim().trim_matches('"');
        // A name alone would be looked for in whatever folder this app was started in.
        let whole = Path::new(typed).is_absolute() || typed.starts_with(['%', '~']);
        whole.then(|| fsx::normalize(typed).ok()).flatten().map(PathBuf::from)
    }

    fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self.to(cx) else { return };
        let several = self.archives.len() > 1;
        let jobs = self.archives.iter().map(|archive| {
            let own = several.then(|| folder.join(folder_name(archive)));
            Job {
                archive: archive.clone(),
                to: Some(ExtractTo::Into(own.unwrap_or_else(|| folder.clone()))),
                // One tab can show one folder.
                open: self.open && !several,
            }
        });
        let jobs = jobs.collect();
        window.close_dialog(cx);
        start(jobs, window, cx);
        if self.open && several {
            let folder = glint_model::location::Location::from_path(&folder);
            explorer(cx, |e, cx| {
                e.navigate(folder, glint_explorer::explorer::NavOptions::default(), cx);
            });
        }
    }

    fn browse(window: &mut Window, cx: &mut Context<Self>) {
        let options = pickers::Options::new()
            .title(t!("Where to extract to").to_string())
            .owner(core_bridge::hwnd_of(window));
        let picked = pickers::open_folder(options);
        cx.spawn_in(window, async move |this, cx| {
            if let Some(path) = pickers::chosen(picked, cx).await {
                this.update_in(cx, |this, window, cx| {
                    this.folder.update(cx, |box_, cx| box_.set_value(path, window, cx));
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }
}

impl Render for Extract {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let can = self.to(cx).is_some();
        main_action(cx, can, Self::go);
        let several = self.archives.len() > 1;
        col()
            .id("fg-extract")
            .role(Role::Group)
            .aria_label(t!("Extract files"))
            .test_support()
            .gap(px(12.))
            .text_size(theme::size::SM)
            .text_start()
            .child(
                col()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(theme::size::XS)
                            .text_color(t.muted_foreground)
                            .child(t!("Folder")),
                    )
                    .child(Input::new(&self.folder).aria_label(t!("Folder")))
                    .child(
                        row_start().child(
                            Button::new("fg-extract-browse")
                                .label(t!("Choose a folder…"))
                                .on_click(cx.listener(|_, _, window, cx| Self::browse(window, cx))),
                        ),
                    ),
            )
            .children(several.then(|| {
                div()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(t!("Each archive gets a folder of its own there."))
            }))
            .child(
                check_box("fg-extract-open")
                    .label(t!("Open the folder afterwards"))
                    .checked(self.open)
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        this.open = *on;
                        cx.notify();
                    })),
            )
            .child(last_line([
                cancel_button("fg-extract-cancel"),
                Button::new("fg-extract-go")
                    .primary()
                    .label(t!("Extract"))
                    .disabled(!can)
                    .on_click(cx.listener(|this, _, window, cx| this.go(window, cx))),
            ]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::TestAppContext;

    #[test]
    fn an_archives_folder_is_called_like_it_without_its_endings() {
        for (archive, folder) in [
            ("a.zip", "a"),
            ("a.b.7z", "a.b"),
            ("photos.tar.gz", "photos"),
            ("photos.TAR.zst", "photos"),
            (".tar.gz", ".tar"),
            ("photos.7z.001", "photos"),
            ("Größe.zip", "Größe"),
        ] {
            assert_eq!(folder_name(&Path::new("C:\\x").join(archive)), folder);
        }
    }
    /// A folder with these files, deleted at the end.
    struct Files(PathBuf);

    impl Files {
        fn new(test: &str, names: &[&str]) -> Self {
            let folder = std::env::temp_dir().join(format!("gfiles-{test}-{}", std::process::id()));
            std::fs::create_dir_all(folder.join("folder.zip")).expect("folders");
            for name in names {
                std::fs::write(folder.join(name), b"x").expect("a file");
            }
            Self(folder)
        }
    }

    impl Drop for Files {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    #[gpui_kit::test]
    fn only_archives_that_are_dropped_can_be_extracted_there(cx: &mut TestAppContext) {
        let _guard = glint_views::testing::lock();
        let files = Files::new("dropped", &["a.zip", "b.tar.gz", "s.7z.001", "c.txt"]);
        let rows = |names: &[&str], to: &Path| -> Vec<String> {
            let paths: Vec<PathBuf> = names.iter().map(|name| files.0.join(name)).collect();
            let rows = cx.read(|cx| dropped(&paths, to, cx));
            let label = |node| match node {
                Node::Item(entry) => entry.label.to_string(),
                _ => String::new(),
            };
            rows.into_iter().map(label).collect()
        };
        let there = files.0.as_path();
        assert_eq!(rows(&["a.zip"], there), ["Extract here", "Extract to “a”"]);
        let several = ["Extract here", "Extract each to a folder of its own"];
        assert_eq!(rows(&["a.zip", "b.tar.gz", "s.7z.001"], there), several);
        for others in [&["a.zip", "c.txt"][..], &["folder.zip"], &["gone.zip"], &[]] {
            assert_eq!(rows(others, there), [""; 0], "{others:?}");
        }
        assert_eq!(rows(&["a.zip"], &there.join("b.tar.gz")), [""; 0], "into an archive");
    }

    #[test]
    fn an_archive_in_several_files_is_dropped_as_one() {
        let of = |names: &[&str]| {
            let paths: Vec<PathBuf> = names.iter().map(|name| Path::new("C:\\a").join(name)).collect();
            let name = |path: &PathBuf| into_text(path.file_name().unwrap_or_default());
            Some(archives_of(&paths)?.iter().map(name).collect::<Vec<_>>())
        };
        let one = |name: &str| Some(vec![name.to_owned()]);
        assert_eq!(of(&["s.7z.002", "s.7z.001", "s.7z.003"]), one("s.7z.001"));
        assert_eq!(of(&["old.r00", "old.rar", "old.r01"]), one("old.rar"));
        assert_eq!(of(&["b.part2.rar", "b.part1.rar"]), one("b.part2.rar"));
        assert_eq!(of(&["a.zip", "b.zip"]).map(|found| found.len()), Some(2));
        assert_eq!(of(&["s.7z.002"]), None, "its first file isn't there");
        assert_eq!(of(&["a.zip", "a.txt"]), None);
        assert_eq!(of(&[]), None);
    }
}
