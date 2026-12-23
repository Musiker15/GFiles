//! What the dialog asks of the PC.

use fg_import::{Files, Source};
use glint_core::host;
use glint_core::host::async_runtime::{JoinError, spawn_blocking};
use glint_explorer::core_bridge;
use glint_explorer::platform::pickers::{self, Filter, Options};
use glint_kit::t;
use glint_views::dialogs::action_run::{CoreError, Fut, prompted};
use glint_win::window::Hwnd;
use std::path::Path;

/// What the dialog asks of the PC. [`Pc`] is the real one, tests give a fake.
pub(crate) trait Reader: Send + Sync {
    /// Whether there is a Files on this PC.
    fn find(&self) -> Fut<bool, CoreError>;
    /// What the Files on this PC has. None when there is no Files.
    fn read(&self) -> Fut<Option<Source>, CoreError>;
    /// What is in the export of Files' settings at `path`.
    fn read_archive(&self, path: String) -> Fut<Source, CoreError>;
    /// An export the person chooses. None when cancelled.
    fn pick_archive(&self, owner: Option<Hwnd>) -> Fut<Option<String>, CoreError>;
}

/// This PC's Files, and Windows' picker.
pub(crate) struct Pc;

impl Reader for Pc {
    fn find(&self) -> Fut<bool, CoreError> {
        off_the_window(|| Ok(files().is_some()))
    }

    fn read(&self) -> Fut<Option<Source>, CoreError> {
        off_the_window(|| Ok(files().map(|files| fg_import::read(&files, &host::PathResolver.temp_dir()))))
    }

    fn read_archive(&self, path: String) -> Fut<Source, CoreError> {
        off_the_window(move || {
            fg_import::read_archive(Path::new(&path)).map_err(|error| match error {
                fg_import::Error::NotAnExport => CoreError::failed(t!("This file isn't an export of Files' settings.")),
                fg_import::Error::Unreadable(error) => {
                    CoreError::failed(t!("Couldn't read this file: {error}", error = error))
                }
            })
        })
    }

    fn pick_archive(&self, owner: Option<Hwnd>) -> Fut<Option<String>, CoreError> {
        prompted(pickers::open_file(
            Options::new()
                .title(t!("Choose Files' export").to_string())
                .filter(Filter::new(t!("Files' settings").to_string(), &["zip"]))
                .filter(Filter::new(t!("All files").to_string(), &["*"]))
                .owner(owner),
        ))
    }
}

fn files() -> Option<Files> {
    fg_import::packages().and_then(|packages| fg_import::find(&packages))
}

/// Runs `work`, which waits for the disk, on a thread of its own.
fn off_the_window<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, CoreError> + Send + 'static,
) -> Fut<T, CoreError> {
    let working = spawn_blocking(work);
    core_bridge::call(async move { working.await.map_err(|error: JoinError| CoreError::failed(error))? })
}
