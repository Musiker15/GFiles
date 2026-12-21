//! A file dropped on another ("File Lego"): two files compared, an archive added to, a checksum verified (after
//! `Workspace::run_file_lego`).

use crate::actions::explorer;
use glint_core::file_lego::{SingleCheckResult, verify_single_against_sums};
use glint_explorer::core_bridge;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::file_lego::{LegoAction, LegoRecipe};
use glint_model::paths::{base_name, into_text};
use glint_views::dialogs;

pub(crate) fn run(recipe: LegoRecipe, window: &mut Window, cx: &mut App) {
    match recipe.action {
        LegoAction::CompareFiles { left, right } => {
            dialogs::compare_files::open(window, cx, into_text(left), into_text(right));
        }
        LegoAction::PackArchive { files, target_archive } => {
            explorer(cx, |e, cx| e.add_to_archive(files, target_archive, cx).detach());
        }
        LegoAction::VerifyChecksum { file, sums_file } => {
            let name = base_name(&into_text(&file)).to_string();
            window
                .spawn(cx, async move |cx| {
                    let checked = core_bridge::call(verify_single_against_sums(file, sums_file)).await;
                    let note = match checked {
                        Ok(check) if check.matched => Notification::success(said(&name, check)),
                        Ok(check) => Notification::error(said(&name, check)),
                        Err(error) => Notification::error(error.to_string()).title(t!("Couldn't verify checksum")),
                    };
                    cx.update(|window, cx| window.push_notification(note, cx)).ok();
                })
                .detach();
        }
    }
}

fn said(name: &str, check: SingleCheckResult) -> SharedString {
    let algo = check.algo.name();
    if check.matched {
        t!("{name} matches its {algo} checksum", name = name, algo = algo)
    } else {
        t!("{name} doesn't match its {algo} checksum", name = name, algo = algo)
    }
}
