//! What a list shows of files and folders.

use super::rows::{self, Row};
use glint_kit::kit::prelude::*;
use glint_kit::t;

/// The page's own rows.
pub(super) fn rows(cx: &App) -> Vec<Row> {
    vec![
        rows::flag("hidden", t!("Show hidden items"), |s| &mut s.show_hidden, cx)
            .hint(t!("Files and folders that Windows marks as hidden"))
            .sign(IconName::Eye),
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
