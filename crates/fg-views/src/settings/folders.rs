//! What a list shows of files and folders.

use super::rows::{self, Row};
use crate::choices::{self, choices};
use glint_explorer::state;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::habits::Sizes;

/// What a format for sizes is called.
fn size_name(sizes: Sizes) -> SharedString {
    match sizes {
        Sizes::Windows => t!("As in Windows (1 KB is 1024 bytes)"),
        Sizes::Binary => t!("Binary (1 KiB is 1024 bytes)"),
        Sizes::Decimal => t!("Decimal (1 KB is 1000 bytes)"),
    }
}

/// The page's own rows.
pub(super) fn rows(cx: &App) -> Vec<Row> {
    let hidden = state::settings(cx).show_hidden;
    vec![
        rows::flag("hidden", t!("Show hidden items"), |s| &mut s.show_hidden, cx)
            .hint(t!("Files and folders that Windows marks as hidden"))
            .sign(IconName::Eye),
        rows::habit(
            "system-files",
            t!("Show protected system files"),
            |h| &mut h.system_files,
            cx,
        )
        .hint(t!("Hidden files that Windows itself needs, such as desktop.ini"))
        .sign(IconName::Shield)
        .fixed(!hidden),
        rows::habit(
            "dot-files",
            t!("Show files starting with a dot"),
            |h| &mut h.dot_files,
            cx,
        )
        .hint(t!("Files and folders such as .gitignore and .config"))
        .sign(IconName::Ellipsis),
        rows::habit(
            "extensions",
            t!("Show extensions for known file types"),
            |h| &mut h.extensions,
            cx,
        )
        .hint(t!(
            "Without them the whole name is in the tooltip and in the rename box"
        ))
        .sign(IconName::FileType),
        rows::habit(
            "warn-extension",
            t!("Show warning when changing file extensions"),
            |h| &mut h.warn_extension,
            cx,
        )
        .hint(t!("When a file is renamed in the list or among the tiles"))
        .sign(IconName::TriangleAlert),
        rows::choice(
            "sizes",
            t!("Size format"),
            &choices(cx).habits.sizes,
            Sizes::ALL.map(|sizes| (sizes, size_name(sizes))).to_vec(),
            |sizes, cx| choices::change(cx, |choices| choices.habits.sizes = sizes),
        )
        .sign(IconName::HardDrive),
        rows::flag(
            "thumbnails",
            t!("Thumbnails in the list"),
            |s| &mut s.preview.list_thumbnails,
            cx,
        )
        .hint(t!("Pictures and videos show a small one in place of their type's icon"))
        .sign(IconName::Image),
        rows::flag("stripes", t!("Stripes in the list"), |s| &mut s.list.stripes, cx)
            .hint(t!("A light shade on every other row"))
            .sign(IconName::Rows2),
        rows::flag(
            "readme",
            t!("A folder's README above the list"),
            |s| &mut s.folder.show_readme,
            cx,
        )
        .hint(t!("Its README.md, folded to its title until you open it"))
        .sign(IconName::FileText),
    ]
}
