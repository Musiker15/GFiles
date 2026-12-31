//! What a list shows of files and folders.

use super::rows::{self, Row};
use crate::aliases;
use crate::choices::{self, choices};
use glint_explorer::state;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::habits::Sizes;

/// What a format for sizes is called.
#[must_use]
pub fn size_name(sizes: Sizes) -> SharedString {
    match sizes {
        Sizes::Windows => t!("As in Windows (1 KB is 1024 bytes)"),
        Sizes::Binary => t!("Binary (1 KiB is 1024 bytes)"),
        Sizes::Decimal => t!("Decimal (1 KB is 1000 bytes)"),
    }
}

/// The page's own rows.
pub(super) fn rows(cx: &App) -> Vec<Row> {
    let mut rows = shown(cx);
    rows.extend(clicks(cx));
    rows.push(short_names(cx));
    rows
}

/// The folders that the address knows by a short name.
fn short_names(cx: &App) -> Row {
    let mut inside: Vec<Row> = aliases::now(cx)
        .into_iter()
        .enumerate()
        .map(|(at, alias)| {
            let picks = vec![
                rows::pick(t!("Change…"), move |window, cx| {
                    aliases::open(Some(at), window, cx);
                }),
                rows::pick(t!("Remove"), move |_, cx| aliases::remove(at, cx)),
            ];
            let name = isolate(format!("@{}", alias.name));
            rows::menu(format!("alias-{at}"), name, (t!("Change"), IconName::PenLine), picks).hint(isolate(alias.path))
        })
        .collect();
    let picks = vec![
        rows::pick(t!("Add alias…"), |window, cx| {
            aliases::open(None, window, cx);
        }),
        rows::pick(t!("Restore defaults"), |_, cx| aliases::restore(cx)),
    ];
    let more = t!("Type @ and the name in the address bar to go to the folder");
    inside.push(rows::menu("alias-add", more, (t!("Add"), IconName::Plus), picks));
    rows::expander("aliases", t!("Folder aliases"), inside)
        .hint(t!("Short names for folders, such as @documents"))
        .sign(IconName::Link)
}

/// What a click opens, and what the pointer and a new tab do.
fn clicks(cx: &App) -> Vec<Row> {
    let one_click = vec![
        rows::habit("click-files", t!("Files"), |h| &mut h.click_opens_files, cx),
        rows::habit("click-folders", t!("Folders"), |h| &mut h.click_opens_folders, cx),
    ];
    vec![
        rows::expander("one-click", t!("Open items with a single click"), one_click)
            .hint(t!("Ctrl and Shift still select"))
            .sign(IconName::MousePointerClick),
        rows::habit(
            "check-boxes",
            t!("Show check boxes when selecting items"),
            |h| &mut h.check_boxes,
            cx,
        )
        .hint(t!("Also on the item the pointer is on"))
        .sign(IconName::CircleCheck),
        rows::habit(
            "hover-selects",
            t!("Select files and folders when hovering over them"),
            |h| &mut h.hover_selects,
            cx,
        )
        .hint(t!("Once the pointer has rested on one for a second"))
        .sign(IconName::ListChecks),
        rows::habit(
            "blank-goes-up",
            t!("Double-click a blank space to go up one folder"),
            |h| &mut h.blank_goes_up,
            cx,
        )
        .sign(IconName::ArrowUp),
        rows::habit(
            "folders-in-new-tab",
            t!("Open folders in a new tab"),
            |h| &mut h.folders_in_new_tab,
            cx,
        )
        .sign(IconName::FolderOpen),
        rows::habit(
            "select-left-folder",
            t!("Select the previous folder when going up"),
            |h| &mut h.select_left_folder,
            cx,
        )
        .hint(t!("The list scrolls to it"))
        .sign(IconName::FolderInput),
    ]
}

/// Which items a list shows, and what of their names.
fn names(cx: &App) -> Vec<Row> {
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
    ]
}

/// What a list shows of an item, and what is done with one there.
fn shown(cx: &App) -> Vec<Row> {
    let more = vec![
        rows::habit(
            "slow-click",
            t!("Rename with a second click on the name"),
            |h| &mut h.slow_click_renames,
            cx,
        )
        .hint(t!("A slow one, on the name of the item that is selected"))
        .sign(IconName::MousePointerClick),
        rows::habit(
            "recycle-extracted",
            t!("Move an archive to the Recycle Bin after extracting it"),
            |h| &mut h.recycle_extracted,
            cx,
        )
        .hint(t!("Only when everything came out of it. Ctrl+Z brings it back"))
        .sign(IconName::ArchiveRestore),
        rows::habit(
            "mark-names",
            t!("Show the names of labels and tags after the item's name"),
            |h| &mut h.mark_names,
            cx,
        )
        .hint(t!("They tell labels of the same color apart"))
        .sign(IconName::Tag),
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
        rows::switch(
            "folder-head",
            t!("Show what is in the folder over the list"),
            choices(cx).folder_head,
            |on, cx| choices::change(cx, |choices| choices.folder_head = on),
        )
        .hint(t!(
            "Its name, what it holds, and a button for each kind that shows only that"
        ))
        .sign(IconName::ListFilter),
        rows::flag(
            "readme",
            t!("A folder's README above the list"),
            |s| &mut s.folder.show_readme,
            cx,
        )
        .hint(t!("Its README.md, folded to its title until you open it"))
        .sign(IconName::FileText),
    ];
    names(cx).into_iter().chain(more).collect()
}
