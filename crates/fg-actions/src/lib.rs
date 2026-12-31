//! What Files can have Windows do with files and folders, and Glint can't. It has no window of its own: every call
//! here blocks, and is made off the UI thread.
//!
//! A path goes to Windows as a path or in the environment, and where only a command line will do, taken apart into the
//! same again. Nothing is ever put into a script.

#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

mod flatten;
mod fonts;
mod onedrive;
mod pictures;
mod shortcut;
mod start;
mod stream;

pub use flatten::{Plan, plan};
pub use fonts::install_fonts;
pub use onedrive::{one_drive, personal_folder, says_folders, start_one_drive, takes_care_of};
pub use pictures::{lock_screen, slideshow};
pub use shortcut::{Target, find_program, free_name, link_name, make, target_of};
pub use start::{
    Failure, Setup, certificate, driver, notepad, power_shell, set_up, terminal_as_admin, unlock_drive, verb,
};
pub use stream::{add_stream, is_stream_name};
