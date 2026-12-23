//! What a list shows of files and folders.

use super::rows::{self, Row};
use glint_explorer::state;
use glint_kit::kit::prelude::*;
use glint_kit::t;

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
