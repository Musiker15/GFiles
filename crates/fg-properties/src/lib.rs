//! What the properties window shows of files, folders and drives, and how it changes them. It has no window of its own:
//! every call here blocks, and is made off the UI thread.
//!
//! Nothing here reads the contents of a file that is only online, which would download it.

#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

mod accounts;
mod change;
mod com;
mod combined;
mod compatibility;
mod count;
mod cover;
mod details;
mod drive;
mod elevated;
mod hashes;
mod icons;
mod library;
mod link;
mod overview;
mod rights;
mod signatures;
mod subject;
mod window;

#[cfg(test)]
mod tests;

pub use accounts::{Account, AccountKind, Sid, account, pick_account};
pub use change::{Flags, Stream, named_streams, remove_stream, set_flags, unblock};
pub use com::{in_sta, os_error};
pub use combined::{Combined, combine};
pub use compatibility::{
    Colors, Compatibility, DpiBy, DpiFrom, Flag, Layers, Mode, compatibility, compatibility_worker, copy_layers,
    is_outdated, is_program, layers, parse, set_layers, set_layers_for_everyone, troubleshooter,
};
pub use count::{Totals, count};
pub use cover::{Cover, CoverKind, picture, set_cover, takes_cover};
pub use details::{Detail, Section, Value, clearable, details, place_of, write_details};
pub use drive::{format_dialog, set_label};
pub use elevated::{change_owner, command_line, item_number, owner_worker};
pub use hashes::{Algorithm, HashError, expected, hash, matching};
pub use icons::{Icon, Picked, PictureError, icons_in, picture_to_ico, set_folder_icon, set_link_icon};
pub use library::{Library, LibraryFile, libraries, libraries_in, library, library_file, write_library};
pub use link::{Link, Show, read_link, read_web_link, target_path, web_address, write_link, write_web_link};
pub use overview::{About, COMPRESSED, DriveAbout, LinkKind, about, drive, has_windows};
pub use rights::{
    Entry, Reach, Rights, RightsError, Verdict, holds, is_special, mask, press, press_single, rights, set_owner,
    write_entries, write_rights,
};
pub use signatures::{Signature, SignedIn, show_certificate, signatures};
pub use subject::{Page, Subject, pages, subject};
pub use window::never_maximized;
