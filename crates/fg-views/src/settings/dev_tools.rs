//! What Files' page "Dev Tools" has: Git, and the code editor that folders open in. Files also signs in to GitHub there;
//! here Git does that with what it is set up with.

use super::rows::{self, Row};
use crate::choices::{self, choices};
use glint_kit::kit::prelude::*;
use glint_kit::t;

/// What of these tools is on this PC. The shell looks for them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DevTools {
    /// The version of Git, or none without one. `None` until that is known.
    pub git: Option<Option<String>>,
    /// The code editors, by their id and name.
    pub editors: Vec<(&'static str, &'static str)>,
}

impl Global for DevTools {}

/// The editor that folders open in: the one chosen, or the first there is. None where there is none, or none is wanted.
#[must_use]
pub fn editor(cx: &App) -> Option<(&'static str, &'static str)> {
    let editors = &cx.try_global::<DevTools>()?.editors;
    match &choices(cx).editor {
        Some(id) => editors.iter().find(|(own, _)| own == id).copied(),
        None => editors.first().copied(),
    }
}

/// The page's own rows.
pub(super) fn rows(cx: &App) -> Vec<Row> {
    let now = choices(cx);
    let tools = cx.try_global::<DevTools>().cloned().unwrap_or_default();
    let found = match &tools.git {
        Some(Some(version)) => t!("Git {version} is installed.", version = version),
        Some(None) => t!("Git isn't installed. GFiles uses the one from git-scm.com."),
        None => t!("Looking for Git…"),
    };
    let mut editors: Vec<(Option<String>, SharedString)> = vec![(None, t!("The first one found"))];
    let name = |(id, name): &(&str, &str)| (Some((*id).to_string()), SharedString::from((*name).to_string()));
    editors.extend(tools.editors.iter().map(name));
    editors.push((Some(String::new()), t!("None")));
    let places = vec![(false, t!("In Git repositories")), (true, t!("In every folder"))];
    vec![
        rows::switch("git", t!("Show Git in repositories"), now.git, |on, cx| {
            choices::change(cx, |choices| choices.git = on);
        })
        .hint(found)
        .sign(IconName::GitBranch),
        rows::choice(
            "editor",
            t!("Code editor for folders"),
            &now.editor,
            editors,
            |editor, cx| {
                choices::change(cx, |choices| choices.editor = editor);
            },
        )
        .hint(t!("The button is at the end of the status bar"))
        .sign(IconName::Code),
        rows::choice(
            "editor-places",
            t!("Show the button for the code editor"),
            &now.editor_everywhere,
            places,
            |everywhere, cx| choices::change(cx, |choices| choices.editor_everywhere = everywhere),
        )
        .sign(IconName::PanelBottom)
        .fixed(editor(cx).is_none()),
    ]
}
