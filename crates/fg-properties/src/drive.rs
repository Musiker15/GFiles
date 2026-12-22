//! Changing a drive: its label, and Windows' own window that formats it. Nothing here formats anything itself.

use crate::DriveAbout;
use std::io;
use std::path::Path;
use windows::Win32::Foundation::HWND;
use windows::Win32::Storage::FileSystem::SetVolumeLabelW;
use windows::Win32::UI::Shell::{SHFMT_ID_DEFAULT, SHFMT_OPT, SHFormatDrive};
use windows::core::PCWSTR;

impl DriveAbout {
    /// Whether to offer to format it: not the drive Windows runs from, another computer's or a disc.
    #[must_use]
    pub fn can_be_formatted(&self) -> bool {
        !self.windows && !self.network && !self.disc
    }

    /// Whether its label can be another one: not where it is another computer's to give, or written on a disc.
    #[must_use]
    pub fn can_be_named(&self) -> bool {
        !self.network && !self.disc
    }
}

/// Gives the drive with this `root` the label `label`. An empty one takes it away.
///
/// # Errors
///
/// When Windows won't, as without the rights to change the drive, or with a label its file system can't keep.
pub fn set_label(root: &Path, label: &str) -> io::Result<()> {
    let root = glint_win::text::wide(root);
    let label = glint_win::text::wide(label);
    // SAFETY: both end in a zero and outlive the call.
    unsafe { SetVolumeLabelW(PCWSTR(root.as_ptr()), PCWSTR(label.as_ptr())) }?;
    Ok(())
}

/// Shows Windows' window that formats the drive `letter`, over the window `owner`, until it is closed. It asks before it
/// does anything. For a thread of its own.
pub fn format_dialog(owner: isize, letter: char) {
    let Some(drive) = number_of(letter) else { return };
    glint_win::com::sta();
    // SAFETY: the call takes any handle and any number of a drive, and this thread has COM.
    unsafe { SHFormatDrive(HWND(owner as *mut _), drive, SHFMT_ID_DEFAULT, SHFMT_OPT(0)) };
}

/// The number Windows has for a drive's letter: 0 for A.
pub(crate) fn number_of(letter: char) -> Option<u32> {
    letter
        .is_ascii_alphabetic()
        .then(|| u32::from(letter.to_ascii_uppercase()) - u32::from('A'))
}
