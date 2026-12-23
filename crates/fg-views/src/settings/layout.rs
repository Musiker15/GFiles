//! How folders are sorted and grouped, the columns and rows of the list, and the info pane.

use super::rows::{self, Row};
use crate::choices::{self, choices};
use crate::layout_menu::{LayoutChoice, row_size, set_row_size};
use glint_explorer::state;
use glint_kit::kit::prelude::*;
use glint_kit::{i18n, t};
use glint_model::columns::{COLUMN_ORDER, ColumnId, in_order};
use glint_model::entries::SortKey;
use glint_model::groups::GROUP_BYS;
use glint_model::habits::FirstLayout;

/// What a list can be sorted by: its name, or any of its columns.
fn sorts() -> Vec<(SortKey, SharedString)> {
    let columns = COLUMN_ORDER.map(|column| (column.def().sort, i18n::translate(column.def().label)));
    std::iter::once((SortKey::Name, t!("Name"))).chain(columns).collect()
}

/// A switch for each column. The last one shown stays, and none does anything while each folder has columns of its own.
fn columns(cx: &App) -> Row {
    let settings = state::settings(cx);
    let (shown, own) = (&settings.list_columns, settings.folder.per_folder_views);
    let row = |column: ColumnId| {
        let on = shown.contains(&column);
        let name = i18n::translate(column.def().label);
        rows::switch(format!("column-{}", column.as_str()), name, on, move |on, cx| {
            state::update(cx, |settings| {
                let mut columns: Vec<&str> = settings.list_columns.iter().map(|one| one.as_str()).collect();
                columns.retain(|one| *one != column.as_str());
                if on {
                    columns.push(column.as_str());
                }
                settings.list_columns = in_order(&columns);
            });
        })
        .fixed(own || on && shown.len() == 1)
    };
    rows::expander("columns", t!("Columns"), COLUMN_ORDER.map(row).into())
        .hint(if own {
            t!("Each folder has its own, under a right-click on the list's header. To choose them here for all folders, turn on the sync above.")
        } else {
            t!("What the list shows beside the name")
        })
        .sign(IconName::Columns3)
}

/// The layout of folders without one of their own; there are such only while each can have one.
fn first_layout(cx: &App) -> Row {
    let own = state::settings(cx).folder.per_folder_views;
    let layouts = [
        (FirstLayout::Details, LayoutChoice::Details),
        (FirstLayout::Names, LayoutChoice::List),
        (FirstLayout::Cards, LayoutChoice::Cards),
        (FirstLayout::Grid, LayoutChoice::Grid),
        (FirstLayout::Columns, LayoutChoice::Columns),
        (FirstLayout::Adaptive, LayoutChoice::Adaptive),
    ];
    let layouts = layouts.map(|(layout, choice)| (layout, choice.name()));
    rows::choice(
        "first-layout",
        t!("Default layout"),
        &choices(cx).habits.first_layout,
        layouts.into(),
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

/// The page's own rows.
pub(super) fn rows(cx: &App) -> Vec<Row> {
    let settings = state::settings(cx);
    let groups = GROUP_BYS.map(|option| (option.by, i18n::translate(option.label)));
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
        rows::choice("sort", t!("Sort by"), &settings.sort.key, sorts(), |key, cx| {
            state::update(cx, |settings| settings.sort.key = key);
        })
        .sign(IconName::ArrowDownAZ),
        rows::flag("descending", t!("Sort in descending order"), |s| &mut s.sort.desc, cx),
        rows::flag("folders-first", t!("Folders first"), |s| &mut s.folders_first, cx),
        rows::choice("group", t!("Group by"), &settings.group_by, groups.into(), |by, cx| {
            state::update(cx, |settings| settings.group_by = by);
        })
        .sign(IconName::Layers),
        columns(cx),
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
    ]
}
