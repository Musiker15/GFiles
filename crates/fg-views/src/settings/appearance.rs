//! The bars of the window. Colors, text and the picture behind it are Glint's.

use super::rows::{self, Row};
use crate::choices::{self, Coloring, Material, choices};
use crate::themes;
use fg_import::PRESETS;
use glint_explorer::platform::secondary;
use glint_explorer::state;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::store::Backdrop;

/// What of the desktop shows through the window.
fn material(cx: &App) -> Row {
    let all = Material::ALL.map(|material| (material, themes::material_name(material)));
    rows::choice(
        "material",
        t!("Backdrop material"),
        &choices(cx).material,
        all.into(),
        |material, cx| choices::change(cx, |choices| choices.material = material),
    )
    .hint(t!(
        "What of the desktop shows through the window. Windows 10 shows nothing"
    ))
    .sign(IconName::Layers)
    .fixed(state::settings(cx).backdrop == Backdrop::Solid)
}

/// The colors of the window, and the themes with them.
fn colors(cx: &App) -> Row {
    let now = choices(cx);
    let mut all = vec![(Coloring::Usual, t!("Usual"))];
    all.extend(now.themes.iter().map(|theme| {
        let name = isolate(theme.name.clone());
        (Coloring::Own(theme.name.clone()), name)
    }));
    let presets = PRESETS.iter().filter_map(|(word, ..)| {
        let name = themes::preset_name(word)?;
        Some((Coloring::Preset((*word).into()), name))
    });
    all.extend(presets);
    let mut picks = vec![
        rows::pick(t!("New theme…"), |window, cx| {
            themes::open(None, window, cx);
        }),
        rows::pick(t!("Take in a theme…"), themes::take_in),
    ];
    if let Some(at) = themes::chosen(cx) {
        picks.push(rows::pick(t!("Change this theme…"), move |window, cx| {
            themes::open(Some(at), window, cx);
        }));
        picks.push(rows::pick(t!("Save this theme as a file…"), themes::save_as_file));
        picks.push(rows::pick(t!("Remove this theme"), |_, cx| themes::remove(cx)));
    }
    rows::choice(
        "coloring",
        t!("Colors of the window"),
        &now.coloring,
        all,
        |coloring, cx| choices::change(cx, |choices| choices.coloring = coloring),
    )
    .hint(t!("A color over the window, or a theme with one for each part of it"))
    .sign(IconName::Palette)
    .over(vec![
        rows::menu(
            "themes",
            t!("Make themes of your own, or take them from a file"),
            (t!("Themes"), IconName::Palette),
            picks,
        )
        // Another window keeps no settings: what is made there would be gone with it.
        .fixed(secondary::is_secondary()),
    ])
}

/// The page's own rows.
pub(super) fn rows(cx: &App) -> Vec<Row> {
    let now = choices(cx);
    vec![
        material(cx),
        colors(cx),
        rows::switch("toolbar", t!("Show toolbar"), now.toolbar, |on, cx| {
            choices::change(cx, |choices| choices.toolbar = on);
        })
        .sign(IconName::PanelTop),
        rows::switch("status-bar", t!("Show status bar"), now.status_bar, |on, cx| {
            choices::change(cx, |choices| choices.status_bar = on);
        })
        .sign(IconName::PanelBottom),
        rows::choice(
            "count",
            t!("Item count format"),
            &now.files_and_folders,
            vec![
                (false, t!("Total item count")),
                (true, t!("Separate file and folder counts")),
            ],
            |split, cx| choices::change(cx, |choices| choices.files_and_folders = split),
        )
        .hint(t!("What the status bar says of a folder"))
        .sign(IconName::Hash)
        .fixed(!now.status_bar),
        rows::choice(
            "tabs",
            t!("Tabs"),
            &now.side_tabs,
            vec![(false, t!("At the top")), (true, t!("At the side"))],
            |aside, cx| choices::change(cx, |choices| choices.side_tabs = aside),
        )
        .hint(t!("At the side they stand below each other, with room for long names"))
        .sign(IconName::Rows3),
        rows::switch(
            "tab-actions",
            t!("Show the button for tab actions"),
            now.tab_actions,
            |on, cx| {
                choices::change(cx, |choices| choices.tab_actions = on);
            },
        )
        .sign(IconName::PanelsTopLeft),
        rows::switch(
            "shelf-button",
            t!("Show the button for the Shelf"),
            now.shelf_button,
            |on, cx| choices::change(cx, |choices| choices.shelf_button = on),
        )
        .hint(t!(
            "The Shelf keeps files of any folder at hand, at the end of the window"
        ))
        .sign(IconName::Inbox),
        rows::choice(
            "status-center",
            t!("Button for running operations"),
            &now.status_center,
            vec![(true, t!("Always")), (false, t!("While something runs"))],
            |always, cx| choices::change(cx, |choices| choices.status_center = always),
        )
        .sign(IconName::Copy),
    ]
}
