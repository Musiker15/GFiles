//! Windows' own context menu, File Explorer's "Show more options": the shell's verbs and every app's (7-Zip,
//! Git, an editor, an antivirus…) for what's chosen or for a folder's empty space, drawn by Windows and run by the shell,
//! as there.
//!
//! [`shell_menu`] shows it alone, on the UI thread. [`SideMenu`] shows it beside a menu of Glint's, on a thread of its
//! own.

mod side;

pub use glint_win::menu::{MenuKey, has_pointer};
pub use side::{Area, Place, Said, SideMenu};

use crate::host::Window;
use crate::host::async_runtime::spawn_blocking;
use crate::newmenu::{self, NewKind};
use crate::remote::smb::Refusal;
use crate::shell::{self, Error};
use glint_model::num::saturating_i32;
use glint_win::input;
use glint_win::shell::{Chosen, ContextMenu, FilledMenu, MenuItems, ShellItems};
use glint_win::window::{Hwnd, Point};
use std::path::PathBuf;
use std::sync::Arc;

/// What Windows' menu is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subject {
    /// The items, all in one folder, or the folder alone.
    paths: Arc<[PathBuf]>,
    kind: Kind,
}

/// What the paths of a [`Subject`] are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Items chosen in a list. Glint renames and deletes them itself.
    Chosen,
    /// A folder or a drive that isn't in the list shown, such as one in the sidebar. The shell does all with it.
    Place,
    /// The folder that is shown, for the empty space in it. Glint makes what is new there itself.
    Space,
}

impl Subject {
    /// Items chosen in a list, all of them in one folder.
    #[must_use]
    pub fn chosen(paths: Arc<[PathBuf]>) -> Self {
        Self {
            paths,
            kind: Kind::Chosen,
        }
    }

    /// The folder or drive at `path`, which isn't in the list shown.
    #[must_use]
    pub fn place(path: PathBuf) -> Self {
        Self {
            paths: [path].into(),
            kind: Kind::Place,
        }
    }

    /// The empty space in `folder`, the one that is shown.
    #[must_use]
    pub fn space(folder: PathBuf) -> Self {
        Self {
            paths: [folder].into(),
            kind: Kind::Space,
        }
    }

    /// Whether it is several items.
    #[must_use]
    pub fn is_several(&self) -> bool {
        self.paths.len() > 1
    }

    /// This with its paths as Windows reaches them ([`shell::reached`]).
    ///
    /// # Errors
    ///
    /// As [`shell::reached`].
    fn reached(self) -> Result<Self, Refusal> {
        let paths = shell::reached(self.paths.to_vec())?.into();
        Ok(Self { paths, ..self })
    }
}

/// What was chosen in Windows' menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Rename, which is left to Glint's own, with Undo.
    Rename,
    /// Delete, which is left to Glint's own, with Undo.
    Delete,
    /// A new folder, which is left to Glint's own, with Undo.
    NewFolder,
    /// A new text document, which is left to Glint's own, with Undo.
    NewTextDocument,
    /// A new file of a kind that Glint makes too, which is left to its own, with Undo.
    NewFile(NewKind),
    /// Any other item, which the shell runs.
    Run,
}

/// The shell's menu, with what it is for.
#[derive(Debug)]
struct WholeMenu {
    kind: Kind,
    filled: FilledMenu,
}

impl WholeMenu {
    /// What `chosen` is.
    fn choice(&self, chosen: Chosen) -> Choice {
        let verb = self.filled.verb(chosen).unwrap_or_default();
        match (self.kind, verb.as_str()) {
            (Kind::Chosen, "rename") => Choice::Rename,
            (Kind::Chosen, "delete") => Choice::Delete,
            (Kind::Space, "newfolder") => Choice::NewFolder,
            (Kind::Space, ".txt") => Choice::NewTextDocument,
            // The New menu names each kind of file by its extension.
            (Kind::Space, ext) if ext.starts_with('.') => newmenu::kind(ext).map_or(Choice::Run, Choice::NewFile),
            _ => Choice::Run,
        }
    }
}

/// Windows' context menu for `subject` at a point in the window, in logical pixels. The shell runs what's chosen, except
/// what is Glint's own. `None` when nothing was chosen.
///
/// # Errors
///
/// When the shell can't make the menu or run what was chosen, or the window's thread fails.
pub async fn shell_menu(window: Window, subject: Subject, x: f64, y: f64) -> Result<Option<Choice>, Error> {
    let owner = shell::owner(&window);
    let scale = window.scale_factor().unwrap_or(1.0);
    let at = Point {
        x: saturating_i32((x * scale).round()),
        y: saturating_i32((y * scale).round()),
    };
    // The UI thread would stand still while Windows looks for what isn't there.
    let subject = spawn_blocking(move || subject.reached()).await??;
    shell::on_main(&window, move || show(Hwnd::from_raw(owner), &subject, at)).await?
}

/// Runs on the UI thread: the window that owns the menu gets its messages there, and COM is set up.
///
/// # Errors
///
/// When the items can't be found, or Windows can't make or show the menu or run its command.
fn show(owner: Hwnd, subject: &Subject, at: Point) -> Result<Option<Choice>, Error> {
    let (shift, control) = (input::shift_down(), input::control_down());
    let menu = read(subject, shift)?;
    let Some(chosen) = menu.filled.choose(owner, at) else {
        return Ok(None);
    };
    let choice = menu.choice(chosen);
    if choice == Choice::Run {
        menu.filled.run(owner, chosen, shift, control)?;
    }
    Ok(Some(choice))
}

/// The shell's menu for `subject`, with every app's items in it, which can take a second. `extended` adds the items that
/// File Explorer has while Shift is held (Copy as path, Open in Terminal…).
///
/// # Errors
///
/// When the items can't be found, or Windows can't make the menu.
fn read(subject: &Subject, extended: bool) -> Result<WholeMenu, Error> {
    let Subject { paths, kind } = subject;
    let first = paths.first().ok_or(Error::ItemsNotFound)?;
    let mut items = MenuItems::NORMAL;
    if *kind == Kind::Chosen {
        // Rename as File Explorer has it: it comes back for Glint's own.
        items = items | MenuItems::RENAME;
    }
    if extended {
        items = items | MenuItems::EXTENDED;
    }
    let menu = match kind {
        Kind::Chosen | Kind::Place => ContextMenu::of(&ShellItems::from_paths(paths)?)?,
        Kind::Space => ContextMenu::of_space(first)?,
    };
    Ok(WholeMenu {
        kind: *kind,
        filled: menu.fill(items)?,
    })
}
