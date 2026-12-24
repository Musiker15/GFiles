//! The updates' rows for the settings: "Check for updates" with how the last check went (and when it was), or the newer
//! version with What's new and its button: Install (a percent while it downloads), Restart now once it has come in by
//! itself, Update for a copy Scoop installed. Below it, Install updates automatically (the setting the model follows).

use crate::i18n::{self, Separator};
use crate::kit::prelude::*;
use crate::{Available, Install, InstallError, Policy, Status, Updater, Waits, notes_text, publisher, t, theme};
use glint_explorer::state;
use glint_views::components::settings::widgets;
use std::time::SystemTime;

/// The title, the sentence under it and the button's label for a newer version, by where the install stands and what
/// the update waits for once it is in (`waits`).
#[must_use]
pub fn install_words(
    available: &Available,
    policy: Policy,
    install: &Install,
    quiet: bool,
    waits: Option<Waits>,
) -> (SharedString, SharedString, SharedString) {
    let version = available.version.clone();
    let is_out = t!("Version {version} is available", version = version.clone());
    let installable = available.installer.is_some() && policy == Policy::SelfUpdating;
    let restarts = t!("Installing it restarts the app");
    let downloading = match install.percent() {
        Some(percent) => t!("Downloading {percent}%", percent = percent),
        None => t!("Downloading…"),
    };
    match install {
        _ if policy == Policy::Scoop => (
            is_out,
            t!("Glint updates through Scoop, then starts again"),
            if *install == Install::Launching {
                t!("Updating…")
            } else {
                t!("Update")
            },
        ),
        Install::Ready if installable => (
            t!("Version {version} is ready to install", version = version.clone()),
            match waits {
                Some(Waits::Quit) => t!("It installs when you quit Glint, or restart now"),
                Some(Waits::Retry) => t!("It didn't install last time. Restart now to try again"),
                Some(Waits::Restart) | None => t!("Restart Glint to install it"),
            },
            t!("Restart now"),
        ),
        Install::Downloading { .. } if quiet => (
            t!("Version {version} is coming in", version = version.clone()),
            if waits == Some(Waits::Quit) {
                t!("It installs when you quit Glint")
            } else {
                restarts
            },
            downloading,
        ),
        Install::Downloading { .. } => (is_out, restarts, downloading),
        Install::Verifying => (is_out, restarts, t!("Checking…")),
        Install::Launching => (is_out, restarts, t!("Installing…")),
        _ if installable => (is_out, restarts, t!("Install")),
        _ if glint_core::portable::is_portable() => (
            is_out,
            t!("Get Glint-portable.zip, quit Glint, and unpack the zip over Glint's folder"),
            t!("Download"),
        ),
        _ => (is_out, t!("Download the installer from GitHub"), t!("Download")),
    }
}

/// The row of the check for updates, with how the last check went.
fn check_row(status: &Status, checked: Option<SystemTime>, model: Entity<Updater>, t: &theme::Tokens) -> AnyElement {
    let hint: Option<SharedString> = match status {
        Status::Idle | Status::Store | Status::Off => None,
        Status::Checking => Some(t!("Checking…")),
        Status::Latest => Some(match checked {
            Some(checked) => i18n::join(
                &[t!("You have the latest version"), checked_ago(checked)],
                Separator::Dot,
            )
            .into(),
            None => t!("You have the latest version"),
        }),
        Status::Failed(error) if error.looks_offline() => Some(t!("Couldn't reach GitHub to check. Are you online?")),
        Status::Failed(error) => Some(t!("Couldn't check: {reason}", reason = error.message())),
    };
    let checking = matches!(status, Status::Checking);
    widgets::setting_row(
        t!("Updates"),
        hint,
        vec![
            widgets::button("about-update", t!("Check for updates"), Some(IconName::RefreshCw))
                .loading(checking)
                .disabled(checking)
                .on_click(move |_, _, cx| model.update(cx, |updater, cx| updater.check(true, cx)))
                .into_any_element(),
        ],
        t,
    )
}

/// The updates row: what the update `model` knows, with its buttons. `store` is whether this is the Microsoft Store's copy.
#[must_use]
pub fn update_row(model: Option<&Entity<Updater>>, store: bool, t: &theme::Tokens, cx: &App) -> AnyElement {
    let hint_only = |hint: SharedString| widgets::setting_row(t!("Updates"), Some(hint), Vec::new(), t);
    let Some(model) = model.cloned() else {
        // No model yet (a window made without the app's start-up): drawn, and waiting.
        if store {
            return hint_only(t!("The Microsoft Store keeps Glint up to date"));
        }
        return widgets::setting_row(
            t!("Updates"),
            None,
            vec![
                widgets::button("about-update", t!("Check for updates"), Some(IconName::RefreshCw))
                    .disabled(true)
                    .into_any_element(),
            ],
            t,
        );
    };
    let (policy, status, install, available, error, quiet, checked, waits) = {
        let model = model.read(cx);
        (
            model.policy(),
            model.status().clone(),
            model.install_state(),
            model.available().cloned(),
            model.install_error().map(InstallError::message),
            model.fetching_quietly(),
            model.last_checked(),
            model.waits(),
        )
    };
    if store || policy == Policy::Store {
        return hint_only(t!("The Microsoft Store keeps Glint up to date"));
    }
    if policy == Policy::Off {
        return hint_only(if publisher().public_key.is_empty() {
            t!("This version doesn't look for updates yet")
        } else {
            t!("Updates are off in a debug build")
        });
    }
    if let Some(available) = available {
        let (title, base, label) = install_words(&available, policy, &install, quiet, waits);
        // A failed install is said plainly; otherwise the notes, when the release has words for them.
        let hint: SharedString = match &error {
            Some(reason) => t!("Couldn't install: {reason}", reason = reason.clone()),
            None => with_notes(base, available.notes.as_deref().and_then(notes_text)),
        };
        let working = install.working();
        let url = available.url.clone();
        let install_model = model.clone();
        return widgets::setting_row(
            title,
            Some(hint),
            vec![
                widgets::quiet_button("about-whats-new", t!("What's new"))
                    .on_click(move |_, _, cx| cx.open_url(&url))
                    .into_any_element(),
                widgets::primary_button("about-install", label, Some(IconName::Sparkles))
                    .loading(working)
                    .disabled(working)
                    .on_click(move |_, _, cx| install_model.update(cx, Updater::install))
                    .into_any_element(),
            ],
            t,
        );
    }
    check_row(&status, checked, model, t)
}

/// Install updates automatically, for the copies that install them (the setup program's, Scoop's).
#[must_use]
pub fn auto_row(model: Option<&Entity<Updater>>, store: bool, t: &theme::Tokens, cx: &App) -> Option<AnyElement> {
    // Before the model exists (a window made without the app's start-up) the setting shows as it is.
    let policy = model.map(|model| model.read(cx).policy());
    if store || policy.is_some_and(|policy| !policy.installs()) {
        return None;
    }
    let hint = if policy == Some(Policy::Scoop) {
        t!("Scoop updates Glint when you quit it, or when it starts with Windows")
    } else {
        t!("New versions download in the background and install when you quit Glint, or when it starts with Windows")
    };
    Some(
        widgets::switch_row(
            "auto-update",
            t!("Install updates automatically"),
            Some(hint),
            state::settings(cx).app.auto_update,
            false,
            |on, _, cx| state::update(cx, |settings| settings.app.auto_update = on),
            t,
        )
        .into_any_element(),
    )
}

/// "checked just now", "checked 5 min ago": when the last look was, by the clock.
fn checked_ago(checked: SystemTime) -> SharedString {
    let seconds = checked.elapsed().map_or(0, |ago| ago.as_secs());
    match seconds {
        0..60 => t!("checked just now"),
        60..3600 => t!("checked {minutes} min ago", minutes = seconds / 60),
        3600..86_400 => t!("checked {hours} h ago", hours = seconds / 3600),
        _ => t!("checked {days} d ago", days = seconds / 86_400),
    }
}

/// What installing a version does, then the release's notes when it has words for them, joined as the language
/// joins facts on one line.
#[must_use]
pub fn with_notes(base: SharedString, notes: Option<&str>) -> SharedString {
    match notes {
        Some(notes) => i18n::join(&[base.as_ref(), notes], Separator::Dot).into(),
        None => base,
    }
}
