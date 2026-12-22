//! How big an archive is unpacked, as the archive itself says it.

use super::GeneralPage;
use crate::properties::parts::{in_full, text_line};
use fg_properties::About;
use fg_theme::FilesPalette;
use glint_core::archive::{folder_sizes, is_archive_name};
use glint_core::fsx::on_other_computer;
use glint_kit::kit::prelude::*;
use glint_kit::t;

/// What is known of it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Unpacked {
    /// The item is no archive, or it doesn't say.
    Unknown,
    Reading,
    Bytes(u64),
}

/// The size of what is in the archive at `path`. None where it is on another computer, encrypted or can't be read.
fn size_in(path: &str) -> Option<u64> {
    if on_other_computer(path) {
        return None;
    }
    let (bytes, ..) = folder_sizes(path)?.ok()?;
    // Some don't say how big what they hold is.
    (bytes > 0).then_some(bytes)
}

impl GeneralPage {
    /// Reads how big the item is unpacked, if it is an archive. That is read to its end even once the window is gone:
    /// it is kept for whoever opens the archive, and a tab may wait for the same.
    pub(super) fn unpack(&mut self, items: &[About], cx: &mut Context<Self>) {
        let [one] = items else { return };
        if one.folder || one.online_only || !is_archive_name(&one.name) {
            return;
        }
        let Some(path) = one.path.to_str().map(str::to_owned) else {
            return;
        };
        self.unpacked = Unpacked::Reading;
        let read = cx.background_spawn(async move { size_in(&path) });
        cx.spawn(async move |this, cx| {
            let size = read.await;
            this.update(cx, |this, cx| {
                this.unpacked = size.map_or(Unpacked::Unknown, Unpacked::Bytes);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The line that says it.
    pub(super) fn unpacked_line(&self, p: &FilesPalette) -> Option<AnyElement> {
        let size = match self.unpacked {
            Unpacked::Unknown => return None,
            Unpacked::Reading => t!("Calculating…"),
            Unpacked::Bytes(bytes) => in_full(bytes),
        };
        Some(text_line("unpacked", t!("Uncompressed size"), size, p))
    }
}
