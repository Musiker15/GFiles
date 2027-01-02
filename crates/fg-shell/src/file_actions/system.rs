//! What the actions have Windows do, off the window's thread. Tests put a fake in its place: nothing there starts a
//! program or changes a setting of the PC.

use fg_actions::{Failure, Plan, Setup, Target};
use glint_core::host::async_runtime::spawn_blocking;
use glint_core::thumbs::folder_icon;
use glint_explorer::core_bridge;
use glint_kit::kit::prelude::*;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Something for Windows to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Job {
    /// A shortcut to each of `items`, beside it or all in `folder`, called as `usual` has it unless Windows is set to
    /// something else.
    Shortcuts {
        items: Vec<PathBuf>,
        folder: Option<PathBuf>,
        usual: String,
    },
    /// One shortcut called `name` in `folder`.
    Shortcut {
        target: Target,
        folder: PathBuf,
        name: String,
    },
    /// An empty stream called `name` in each of `files`.
    Stream {
        files: Vec<PathBuf>,
        name: String,
    },
    /// What each of `paths` has as this verb in its menu.
    Verb {
        verb: &'static str,
        paths: Vec<PathBuf>,
    },
    Certificates(Vec<PathBuf>),
    Fonts(Vec<PathBuf>),
    Driver(PathBuf),
    /// What Windows' installer is to do with this package.
    Package(Setup, PathBuf),
    PowerShell(PathBuf),
    TerminalAsAdmin(PathBuf),
    Notepad(Vec<PathBuf>),
    LockScreen(PathBuf),
    Slideshow(Vec<PathBuf>),
}

/// Does [`Job`]s.
pub(crate) trait System: Send + Sync {
    /// Does `job` over the window `owner` and says what it made. Blocks.
    ///
    /// # Errors
    ///
    /// When Windows can't, or the person said no.
    fn run(&self, owner: isize, job: Job) -> Result<Vec<PathBuf>, Failure>;

    /// What flattening `root` comes to ([`fg_actions::plan`]).
    ///
    /// # Errors
    ///
    /// When `root` can't be read.
    fn plan(&self, root: &Path) -> io::Result<Plan> {
        fg_actions::plan(root, folder_icon::file_inside)
    }

    /// The code of the product that the package at `path` installs.
    ///
    /// # Errors
    ///
    /// When the file can't be opened.
    fn product_code(&self, path: &Path) -> io::Result<Option<String>> {
        glint_core::archive::product_code(path)
    }

    /// Whether the product with this code is installed.
    fn is_installed(&self, product: &str) -> bool {
        glint_win::installer::is_installed(product)
    }

    /// Where a new folder called `name` can be in `folder`: with a number where that is taken.
    fn free_folder(&self, folder: &Path, name: &str) -> PathBuf {
        fg_actions::free_name(folder, name.as_ref(), "")
    }

    /// Where what someone typed leads ([`fg_actions::target_of`]).
    fn target_of(&self, typed: &str) -> Option<Target> {
        fg_actions::target_of(typed, &|path| path.exists(), &fg_actions::find_program)
    }
}

/// What the app does them with. The app has [`Pc`].
pub(crate) struct Uses(pub Arc<dyn System>);

impl Global for Uses {}

/// This PC.
pub(crate) struct Pc;

impl System for Pc {
    fn run(&self, owner: isize, job: Job) -> Result<Vec<PathBuf>, Failure> {
        match job {
            Job::Shortcuts { items, folder, usual } => {
                let mut made = Vec::with_capacity(items.len());
                for path in items {
                    let beside = path.parent().map(Path::to_path_buf).unwrap_or_default();
                    let target = Target::Item {
                        path,
                        arguments: String::new(),
                    };
                    let name = fg_actions::link_name(&target.name(), &usual);
                    let folder = folder.as_ref().unwrap_or(&beside);
                    match fg_actions::make(&target, folder, &name) {
                        Ok(link) => made.push(link),
                        // Those that were made stay, and can be taken back.
                        Err(error) if made.is_empty() => return Err(error.into()),
                        Err(_) => break,
                    }
                }
                Ok(made)
            }
            Job::Shortcut { target, folder, name } => Ok(vec![fg_actions::make(&target, &folder, name.as_ref())?]),
            Job::Stream { files, name } => {
                for file in &files {
                    fg_actions::add_stream(file, &name)?;
                }
                Ok(Vec::new())
            }
            Job::Verb { verb, paths } => {
                for path in &paths {
                    fg_actions::verb(owner, verb, path)?;
                }
                Ok(Vec::new())
            }
            Job::Certificates(paths) => {
                for path in &paths {
                    fg_actions::certificate(owner, path)?;
                }
                Ok(Vec::new())
            }
            Job::Fonts(paths) => fg_actions::install_fonts(&paths).map(|()| Vec::new()),
            Job::Driver(path) => fg_actions::driver(owner, &path).map(|()| Vec::new()),
            Job::Package(what, path) => fg_actions::set_up(owner, what, &path).map(|()| Vec::new()),
            Job::PowerShell(path) => {
                let folder = path.parent().map(Path::to_path_buf).unwrap_or_default();
                fg_actions::power_shell(&path, &folder).map(|()| Vec::new())
            }
            Job::TerminalAsAdmin(folder) => fg_actions::terminal_as_admin(owner, &folder).map(|()| Vec::new()),
            Job::Notepad(files) => fg_actions::notepad(&files).map(|()| Vec::new()),
            Job::LockScreen(path) => Ok(fg_actions::lock_screen(&path).map(|()| Vec::new())?),
            Job::Slideshow(paths) => Ok(fg_actions::slideshow(&paths).map(|()| Vec::new())?),
        }
    }
}

/// Runs `work`, which waits for Windows, on a thread that may.
fn off_the_window<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, cx: &App) -> Task<Option<T>> {
    let working = spawn_blocking(work);
    cx.background_spawn(async move { core_bridge::call(working).await.ok() })
}

pub(super) fn system(cx: &App) -> Arc<dyn System> {
    match cx.try_global::<Uses>() {
        Some(uses) => uses.0.clone(),
        None => Arc::new(Pc),
    }
}

/// Has `job` done over `window`.
pub(super) fn start(job: Job, window: &Window, cx: &App) -> Task<Result<Vec<PathBuf>, Failure>> {
    let system = system(cx);
    let owner = core_bridge::hwnd_of(window).map_or(0, glint_win::window::Hwnd::raw);
    let working = off_the_window(move || system.run(owner, job), cx);
    cx.background_spawn(async move { working.await.unwrap_or(Err(Failure::Declined)) })
}

pub(super) fn plan_flatten(root: PathBuf, cx: &App) -> Task<io::Result<Plan>> {
    let system = system(cx);
    let working = off_the_window(move || system.plan(&root), cx);
    cx.background_spawn(async move { working.await.unwrap_or_else(|| Err(io::ErrorKind::Interrupted.into())) })
}

pub(super) fn free_folder(folder: PathBuf, name: String, cx: &App) -> Task<PathBuf> {
    let system = system(cx);
    let usual = folder.join(&name);
    let working = off_the_window(move || system.free_folder(&folder, &name), cx);
    cx.background_spawn(async move { working.await.unwrap_or(usual) })
}

pub(super) fn target_of(typed: String, cx: &App) -> Task<Option<Target>> {
    let system = system(cx);
    let working = off_the_window(move || system.target_of(&typed), cx);
    cx.background_spawn(async move { working.await.flatten() })
}
