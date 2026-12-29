//! What is known of the repositories of the folders on screen, and the one thing that is being done with one of them. It
//! is read off the window's thread, again when Git's own files say that something happened.

use super::backend::{Backend, Look, OnPc};
use super::{columns, editors};
use fg_git::{Branch, Error, Head, Progress, Repo};
use fg_views::choices::choices;
use glint_explorer::core_bridge;
use glint_explorer::explorer;
use glint_kit::kit::prelude::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How often Git's own files are looked at while a window with a repository is in front.
const LOOKS: Duration = Duration::from_secs(3);

/// The repository of a folder on screen.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shown {
    pub(crate) look: Look,
    /// The branch that is checked out, once it is known how far it is from the server's.
    pub(crate) branch: Option<Branch>,
}

impl Shown {
    /// What is checked out, to be read by people.
    pub(crate) fn name(&self) -> SharedString {
        match &self.look.head {
            Head::Branch(name) | Head::Commit(name) => name.clone().into(),
        }
    }
}

/// What is being done with a repository.
#[derive(Clone)]
pub(crate) struct Running {
    /// What it is called.
    pub(crate) name: SharedString,
    /// Where: the folder with the files of the repository, or the one that is made.
    pub(crate) root: PathBuf,
    pub(crate) progress: Option<Progress>,
    /// Whether it can be ended halfway.
    pub(crate) stops: bool,
    stop: Arc<AtomicBool>,
}

impl Running {
    /// Ends it. What was done by then stays as Git leaves it.
    pub(crate) fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub(crate) struct Hub {
    backend: Arc<dyn Backend>,
    /// The folders on screen that are in a repository.
    shown: HashMap<PathBuf, Shown>,
    /// The folders on screen.
    folders: Vec<PathBuf>,
    /// Those being looked at, each until its answer is in.
    looking: HashMap<PathBuf, Task<()>>,
    /// Whether there is a Git. `None` until that is known.
    installed: Option<bool>,
    running: Option<Running>,
    editors_asked: bool,
    _ticks: Task<()>,
}

struct Shared(Entity<Hub>);

impl Global for Shared {}

/// The app's.
pub(crate) fn hub(cx: &mut App) -> Entity<Hub> {
    if let Some(shared) = cx.try_global::<Shared>() {
        return shared.0.clone();
    }
    init_with(Arc::new(OnPc::default()), cx)
}

/// The app's, where there is one yet.
pub(crate) fn there_is(cx: &App) -> Option<&Hub> {
    cx.try_global::<Shared>().map(|shared| shared.0.read(cx))
}

/// Makes the app's, which reads from `backend`.
pub(crate) fn init_with(backend: Arc<dyn Backend>, cx: &mut App) -> Entity<Hub> {
    let hub = cx.new(|cx| Hub::new(backend, cx));
    cx.set_global(Shared(hub.clone()));
    hub
}

impl Hub {
    fn new(backend: Arc<dyn Backend>, cx: &mut Context<Self>) -> Self {
        let ticks = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(LOOKS).await;
                if this.update(cx, Self::tick).is_err() {
                    return;
                }
            }
        });
        Self {
            backend,
            shown: HashMap::new(),
            folders: Vec::new(),
            looking: HashMap::new(),
            installed: None,
            running: None,
            editors_asked: false,
            _ticks: ticks,
        }
    }

    pub(crate) fn backend(&self) -> Arc<dyn Backend> {
        self.backend.clone()
    }

    /// The repository that `folder`, which is on screen, is in.
    pub(crate) fn of(&self, folder: &Path) -> Option<&Shown> {
        self.shown.get(folder)
    }

    /// Whether a folder on screen is in one.
    pub(crate) fn shows_any(&self) -> bool {
        !self.shown.is_empty()
    }

    /// Tells the columns where they say something.
    fn tell_columns(&self) {
        columns::shows(self.shown.keys().cloned().collect());
    }

    pub(crate) fn installed(&self) -> Option<bool> {
        self.installed
    }

    pub(crate) fn running(&self) -> Option<&Running> {
        self.running.as_ref()
    }

    /// Looks for the repositories of the folders that are on screen now, those it hasn't looked at yet.
    pub(crate) fn follow(&mut self, cx: &mut Context<Self>) {
        let explorer = explorer::explorer(cx).read(cx);
        let mut folders = Vec::new();
        for pane in 0..explorer.panes().len() {
            let Some(tab) = explorer.pane_tab(pane) else { continue };
            let real = tab.shows_a_folder() && tab.archive().is_none() && !tab.is_closed() && !tab.is_recycle_bin();
            // A search stays in its folder, and so does the status line.
            if real && !tab.is_this_pc() {
                let folder = tab.location.to_path_buf();
                if !folders.contains(&folder) {
                    folders.push(folder);
                }
            }
        }
        // Once, and not at the start: nobody needs them before a folder is shown.
        if !folders.is_empty() && !std::mem::replace(&mut self.editors_asked, true) {
            cx.defer(editors::look);
        }
        if !choices(cx).git {
            folders.clear();
        }
        if folders == self.folders {
            return;
        }
        self.shown.retain(|folder, _| folders.contains(folder));
        self.tell_columns();
        self.looking.retain(|folder, _| folders.contains(folder));
        let new: Vec<PathBuf> = folders
            .iter()
            .filter(|folder| !self.shown.contains_key(*folder))
            .cloned()
            .collect();
        self.folders = folders;
        for folder in new {
            self.look(folder, cx);
        }
        cx.notify();
    }

    /// Looks again at every folder on screen: something was done with a repository, or it may have been.
    pub(crate) fn look_again(&mut self, cx: &mut Context<Self>) {
        for folder in self.folders.clone() {
            self.look(folder, cx);
        }
    }

    /// Looks at Git's files, and further only when they changed.
    fn tick(&mut self, cx: &mut Context<Self>) {
        let in_front = cx.active_window().is_some();
        if self.running.is_some() || !in_front {
            return;
        }
        for folder in self.folders.clone() {
            if self.shown.contains_key(&folder) && !self.looking.contains_key(&folder) {
                self.look_if_changed(folder, cx);
            }
        }
    }

    fn look_if_changed(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let (backend, at) = (self.backend.clone(), folder.clone());
        let looking = off_the_window(move || backend.look(&at), cx);
        let of = folder.clone();
        let task = cx.spawn(async move |this, cx| {
            let look = looking.await.flatten();
            this.update(cx, |this, cx| {
                this.looking.remove(&of);
                if this.shown.get(&of).map(|shown| &shown.look) != look.as_ref() {
                    this.look(of, cx);
                }
            })
            .ok();
        });
        self.looking.insert(folder, task);
    }

    /// Finds out which repository `folder` is in: first what its files say, then what `git` does.
    fn look(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let (backend, at) = (self.backend.clone(), folder.clone());
        let looking = off_the_window(move || backend.look(&at), cx);
        let of = folder.clone();
        let task = cx.spawn(async move |this, cx| {
            let look = looking.await.flatten();
            let asking = this.update(cx, |this, cx| {
                let Some(look) = look else {
                    this.shown.remove(&of);
                    this.looking.remove(&of);
                    this.tell_columns();
                    cx.notify();
                    return None;
                };
                let repo = look.repo.clone();
                // How far it was, until that is known again.
                let had = this.shown.get(&of).and_then(|shown| shown.branch.clone());
                let branch = had.filter(|branch| look.head == Head::Branch(branch.name.clone()));
                let same = this.shown.insert(of.clone(), Shown { look, branch });
                this.tell_columns();
                // Another branch, a commit: the files are no longer what they were for Git.
                let changed = same.map(|had| had.look) != this.shown.get(&of).map(|shown| shown.look.clone());
                if changed {
                    cx.defer(columns::refresh);
                }
                cx.notify();
                let backend = this.backend.clone();
                Some(off_the_window(
                    move || (backend.installed(), backend.current(&repo).ok().flatten()),
                    cx,
                ))
            });
            let Ok(Some(asking)) = asking else { return };
            let answer = asking.await;
            this.update(cx, |this, cx| {
                this.looking.remove(&of);
                if let Some((installed, branch)) = answer {
                    this.installed = Some(installed);
                    if let Some(shown) = this.shown.get_mut(&of) {
                        shown.branch = branch;
                    }
                    cx.notify();
                }
            })
            .ok();
        });
        self.looking.insert(folder, task);
    }

    /// Does `work` with the repository at `root`, called `name`, which can be ended halfway if it `stops`, unless something is being done: then there is none.
    /// Resolves how it went.
    pub(crate) fn run<T: Send + 'static>(
        &mut self,
        name: SharedString,
        root: PathBuf,
        stops: bool,
        work: impl FnOnce(&dyn Backend, &AtomicBool, &mut dyn FnMut(Progress)) -> Result<T, Error> + Send + 'static,
        cx: &mut Context<Self>,
    ) -> Option<Task<Result<T, Error>>> {
        if self.running.is_some() {
            return None;
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.running = Some(Running {
            name,
            root,
            progress: None,
            stops,
            stop: stop.clone(),
        });
        cx.notify();
        let (tells, told) = async_channel::unbounded();
        let backend = self.backend.clone();
        let working = off_the_window(
            move || {
                work(&*backend, &stop, &mut |progress| {
                    // Nobody listens once the window is gone.
                    let _ = tells.try_send(progress);
                })
            },
            cx,
        );
        Some(cx.spawn(async move |this, cx| {
            while let Ok(mut progress) = told.recv().await {
                // Only the last of those that came meanwhile.
                while let Ok(newer) = told.try_recv() {
                    progress = newer;
                }
                this.update(cx, |this, cx| {
                    if let Some(running) = &mut this.running {
                        running.progress = Some(progress);
                        cx.notify();
                    }
                })
                .ok();
            }
            let done = working.await.unwrap_or(Err(Error::Stopped));
            this.update(cx, |this, cx| {
                this.running = None;
                this.look_again(cx);
                cx.notify();
            })
            .ok();
            done
        }))
    }
}

/// Runs `work`, which waits for the disk or for `git`, on a thread that may.
pub(super) fn off_the_window<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    cx: &App,
) -> Task<Option<T>> {
    let working = glint_core::host::async_runtime::spawn_blocking(work);
    #[cfg(test)]
    let waiting = under_way::Waiting::new();
    cx.background_spawn(async move {
        let answer = core_bridge::call(working).await.ok();
        #[cfg(test)]
        drop(waiting);
        answer
    })
}

/// The repository of the folder the active tab shows.
pub(crate) fn active(cx: &App) -> Option<&Shown> {
    let folder = explorer::explorer(cx).read(cx).active_tab()?.location.to_path_buf();
    there_is(cx)?.of(&folder)
}

/// The repository itself of the folder the active tab shows.
pub(crate) fn active_repo(cx: &App) -> Option<Repo> {
    active(cx).map(|shown| shown.look.repo.clone())
}

/// How much work [`off_the_window`] has under way, for tests that have to wait for it.
#[cfg(test)]
pub(crate) mod under_way {
    use std::sync::atomic::{AtomicUsize, Ordering};

    static WORK: AtomicUsize = AtomicUsize::new(0);

    pub(super) struct Waiting;

    impl Waiting {
        pub(super) fn new() -> Self {
            WORK.fetch_add(1, Ordering::SeqCst);
            Self
        }
    }

    impl Drop for Waiting {
        fn drop(&mut self) {
            WORK.fetch_sub(1, Ordering::SeqCst);
        }
    }

    pub(crate) fn any() -> bool {
        WORK.load(Ordering::SeqCst) > 0
    }
}
