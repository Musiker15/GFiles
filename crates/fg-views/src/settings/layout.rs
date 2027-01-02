//! How folders are sorted and grouped, the columns and rows of the list, and the info pane.

use super::rows::{self, Row};
use crate::choices::{self, choices};
use crate::layout_menu::{first_layouts, row_size, set_row_size};
use glint_explorer::state;
use glint_kit::kit::prelude::*;
use glint_kit::{i18n, t};
use glint_model::columns::{ColumnId, offered, switched};
use glint_model::entries::{Folders, SortKey, Then};
use glint_model::groups::{DateUnit, GroupBy};
use glint_views::components::row_facts::column_name;

/// What a list can be sorted by: its name, or any of its columns.
fn sorts(now: SortKey, cx: &App) -> Vec<(SortKey, SharedString)> {
    let columns = offered(false)
        .into_iter()
        .map(|column| (column.def().sort, i18n::translate(column.def().label)));
    let mut sorts: Vec<_> = std::iter::once((SortKey::Name, t!("Name"))).chain(columns).collect();
    // A property that a list was sorted by is there while it is chosen.
    if let SortKey::Property(prop) = now {
        sorts.push((now, column_name(ColumnId::Property(prop), cx)));
    }
    sorts
}

/// A switch for each column. The last one shown stays.
fn columns(cx: &App) -> Row {
    let settings = state::settings(cx);
    let (shown, own) = (&settings.list_columns, settings.folder.per_folder_views);
    let row = |column: ColumnId| {
        let on = shown.contains(&column);
        let name = i18n::translate(column.def().label);
        rows::switch(format!("column-{}", column.as_str()), name, on, move |on, cx| {
            state::update(cx, |settings| {
                settings.list_columns = switched(&settings.list_columns, column, on);
            });
        })
        .fixed(on && shown.len() == 1)
    };
    rows::expander("columns", t!("Columns"), offered(false).into_iter().map(row).collect())
        .hint(if own {
            t!("For every folder where you haven't chosen others with a right-click on the list's header. Folders of pictures, videos or music begin with columns that suit them.")
        } else {
            t!("What the list shows beside the name")
        })
        .sign(IconName::Columns3)
}

/// Whether the adaptive layout has photos for folders of pictures and videos.
fn adaptive_photos(cx: &App) -> Row {
    rows::habit(
        "adaptive-photos",
        t!("Show pictures and videos as photos in the adaptive layout"),
        |h| &mut h.adaptive_photos,
        cx,
    )
    .hint(t!(
        "Side by side, each whole and in its own shape. Off, they are shown as a grid."
    ))
    .sign(IconName::Images)
}

/// The layout of folders without one of their own; there are such only while each can have one.
fn first_layout(cx: &App) -> Row {
    let own = state::settings(cx).folder.per_folder_views;
    rows::choice(
        "first-layout",
        t!("Default layout"),
        &choices(cx).habits.first_layout,
        first_layouts().into(),
        |layout, cx| choices::change(cx, |choices| choices.habits.first_layout = layout),
    )
    .hint(if own {
        t!("How a folder opens that has no layout of its own yet. Adaptive shows pictures, videos and music as a grid and other files with their details.")
    } else {
        t!("All folders share one layout. To choose a default for new ones, turn off the sync above.")
    })
    .fixed(!own)
    .sign(IconName::WandSparkles)
}

/// Where folders stand among the files.
fn folders(cx: &App) -> Row {
    let places = [
        (Folders::First, t!("Folders first")),
        (Folders::Last, t!("Files first")),
        (Folders::Mixed, t!("Files and folders together")),
    ];
    let now = state::settings(cx).folders();
    rows::choice(
        "folders",
        t!("Order of files and folders"),
        &now,
        places.into(),
        |place, cx| {
            state::update(cx, |settings| settings.set_folders(place));
        },
    )
}

/// What it is called that groups stand from the last to the first, from the first to the last, or as usual.
#[must_use]
pub fn group_order_name(desc: Option<bool>) -> SharedString {
    match desc {
        None => t!("Usual, with the newest dates first"),
        Some(false) => t!("Ascending"),
        Some(true) => t!("Descending"),
    }
}

/// Which way round the groups stand.
fn group_order(cx: &App) -> Row {
    let orders = [None, Some(false), Some(true)].map(|desc| (desc, group_order_name(desc)));
    let now = state::settings(cx).list.groups_desc;
    rows::choice(
        "group-order",
        t!("Order of the groups"),
        &now,
        orders.into(),
        |desc, cx| {
            state::update(cx, |settings| settings.list.groups_desc = desc);
        },
    )
}

/// How long a stretch of time each group by a date is.
fn date_groups(cx: &App) -> Row {
    let units = [
        (DateUnit::Year, t!("Year")),
        (DateUnit::Month, t!("Month")),
        (DateUnit::Day, t!("Day")),
    ];
    let now = state::settings(cx).group_unit;
    rows::choice("date-groups", t!("Group dates by"), &now, units.into(), |unit, cx| {
        state::update(cx, |settings| settings.group_unit = unit);
    })
}

/// What a list can be grouped by: nothing, its name, the kind of file, or a column.
fn groups(now: GroupBy, cx: &App) -> Vec<(GroupBy, SharedString)> {
    let first = [
        (GroupBy::None, t!("Nothing")),
        (GroupBy::Name, t!("Name")),
        (GroupBy::Kind, t!("Kind")),
    ];
    let columns = offered(false)
        .into_iter()
        .filter_map(|column| GroupBy::of(column).map(|by| (by, i18n::translate(column.def().label))));
    let mut groups: Vec<_> = first.into_iter().chain(columns).collect();
    if let GroupBy::Column(id @ ColumnId::Property(_)) = now {
        groups.push((now, column_name(id, cx)));
    }
    groups
}

/// The page's own rows.
pub(super) fn rows(cx: &App) -> Vec<Row> {
    let settings = state::settings(cx);
    let sizes = [t!("Compact"), t!("Small"), t!("Medium"), t!("Large"), t!("Extra large")];
    let sizes = (1..).zip(sizes).collect();
    vec![
        rows::switch(
            "one-layout",
            t!("Sync layout and sorting preferences across folders"),
            !settings.folder.per_folder_views,
            |on, cx| state::update(cx, |settings| settings.folder.per_folder_views = !on),
        )
        .hint(t!(
            "Off, each folder keeps its columns, its sorting, its groups and its layout as you last set them there"
        ))
        .sign(IconName::LayoutGrid),
        first_layout(cx),
        adaptive_photos(cx),
        rows::choice(
            "sort",
            t!("Sort by"),
            &settings.sort.key,
            sorts(settings.sort.key, cx),
            |key, cx| {
                state::update(cx, |settings| {
                    settings.sort.key = key;
                    settings.then = Then::default();
                });
            },
        )
        .sign(IconName::ArrowDownAZ),
        rows::flag("descending", t!("Sort in descending order"), |s| &mut s.sort.desc, cx),
        folders(cx),
        rows::choice(
            "group",
            t!("Group by"),
            &settings.group_by,
            groups(settings.group_by, cx),
            |by, cx| {
                state::update(cx, |settings| settings.group_by = by);
            },
        )
        .sign(IconName::Layers),
        group_order(cx),
        date_groups(cx),
        columns(cx),
        rows::flag(
            "fit-columns",
            t!("Fit the columns to what is in them"),
            |s| &mut s.list.fit_columns,
            cx,
        )
        .hint(t!(
            "Each time a folder opens. A column you drag to another width keeps it until you leave the folder."
        )),
        rows::flag(
            "keep-columns",
            t!("Keep all columns"),
            |s| &mut s.list.keep_columns,
            cx,
        )
        .hint(t!(
            "Where they don't fit, the list scrolls sideways past the names, with Shift and the wheel, the arrow keys or the bar at its foot. Off, a narrow list leaves columns out"
        )),
        rows::choice("row-height", t!("Row height"), &row_size(cx), sizes, |step, cx| {
            set_row_size(cx, step);
            // No setting of Glint's, so nobody hears of it.
            cx.refresh_windows();
        })
        .sign(IconName::Rows3),
        rows::flag(
            "info-pane",
            t!("Show the info pane"),
            |s| &mut s.preview.show_preview_pane,
            cx,
        )
        .hint(t!(
            "Beside the files, with a preview and the details of what is selected"
        ))
        .sign(IconName::PanelRight),
        rows::flag(
            "windows-previewers",
            t!("Use Windows' previewers"),
            |s| &mut s.preview.windows_previewers,
            cx,
        )
        .hint(t!(
            "For files that GFiles can't show itself, such as older Office documents and fonts"
        )),
        rows::flag(
            "preview-edits-text",
            t!("Edit text files in the preview"),
            |s| &mut s.texts.edited,
            cx,
        )
        .hint(t!("An Edit button over the text, in the preview pane and in Quick Look. Ctrl+S saves"))
        .sign(IconName::Pencil),
    ]
}
