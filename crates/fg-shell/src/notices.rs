//! What the explorer has to say, as notifications in the window. The words are Glint's own, from
//! `glint-ui/src/startup/toasts.rs` (`notice_for`, private there), so its translations hold.

use crate::NAME;
use glint_explorer::explorer::{self, Notice};
use glint_explorer::persistence::{self, SaveError};
use glint_kit::actions;
use glint_kit::i18n::{self, Separator};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::location::Location;
use glint_views::notices::{name_of, on_server_only};

/// "Windows keeps it closed": one at a time.
struct ClosedToast;
/// "It opens with 7-Zip": one at a time.
struct SevenZipToast;

/// Says `notice` in `window`: a notification, or for an archive whose list of files is encrypted the password
/// question.
pub(crate) fn show(notice: &Notice, window: &mut Window, cx: &mut App) {
    if let Notice::ArchivePassword { path, tab, select, .. } = notice {
        glint_views::dialogs::password::ask_for_notice(window, cx, path.clone(), *tab, select.clone());
    } else if let Some(note) = notification(notice) {
        window.push_notification(note, cx);
    }
}

fn closed_words(from_index: bool, can_get_access: bool) -> String {
    let why = if from_index {
        t!("Glint shows what's in it from instant search, but your account may not open or change anything there.")
            .to_string()
    } else {
        t!("Your account may not open or change anything there.").to_string()
    };
    if can_get_access {
        i18n::join(&[why, t!("Get access to open it.").to_string()], Separator::Sentence)
    } else {
        why
    }
}

fn notification(notice: &Notice) -> Option<Notification> {
    Some(match notice {
        Notice::ArchivePassword { .. } => return None,
        Notice::CannotOpen { path, message } => {
            Notification::error(message.clone()).title(t!("Can't open “{name}”", name = name_of(path)))
        }
        Notice::NeedsSevenZip { path, .. } => Notification::info(t!("Settings, under Tools, installs 7-Zip."))
            .title(t!("“{name}” opens with 7-Zip", name = name_of(path.os_text())))
            .id::<SevenZipToast>()
            .action(|_, _, _| {
                Button::new("fg-open-settings")
                    .label(t!("Settings"))
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(actions::OpenSettings), cx))
            }),
        Notice::NoLongerAvailable { path } => {
            Notification::info(t!("“{name}” is no longer available", name = name_of(path)))
        }
        Notice::Closed {
            path,
            tab,
            from_index,
            can_get_access,
        } => {
            let note = Notification::info(closed_words(*from_index, *can_get_access))
                .title(t!("Windows keeps “{name}” closed", name = name_of(path)))
                .id::<ClosedToast>();
            if !*can_get_access {
                return Some(note);
            }
            let tab = *tab;
            note.action(move |_, _, _| {
                Button::new("fg-get-access")
                    .label(t!("Get access"))
                    .on_click(move |_, window, cx| {
                        window.remove_notification::<ClosedToast>(cx);
                        explorer::explorer(cx).update(cx, |e, cx| e.get_access(Some(tab), cx).detach());
                    })
            })
        }
        Notice::InRecycleBin => Notification::info(t!(
            "Restore an item to use it again: it goes back to the folder it was deleted from."
        ))
        .title(t!("In the Recycle Bin")),
        Notice::ReadOnly => Notification::info(t!(
            "Glint opens archives to look inside and copy out. To change what's in one, copy it out first."
        ))
        .title(t!("Archives are read-only")),
        Notice::SharedBy { server } => {
            Notification::info(on_server_only(server)).title(t!("Shared by {server}", server = server))
        }
        Notice::CouldNotOpenFile { path, message } => {
            Notification::error(message.clone()).title(t!("Couldn't open “{name}”", name = name_of(path)))
        }
        Notice::CouldNotGetAccess { path, message } => {
            Notification::error(message.clone()).title(t!("Couldn't get access to “{name}”", name = name_of(path)))
        }
        Notice::Message(text) => Notification::info(text.clone()),
    })
}

/// Says `note` in the app's window.
pub(crate) fn say(note: Notification, cx: &mut App) {
    if let Some(window) = cx.windows().first() {
        window
            .update(cx, |_, window, cx| window.push_notification(note, cx))
            .ok();
    }
}

/// Says that the settings couldn't be saved, and why (`notify_save_failed` in `glint-ui/src/startup.rs`).
pub(crate) fn save_failed(cx: &mut App, why: &SaveError) {
    glint_core::crash::note(format_args!("couldn't save the settings: {why}"));
    let words = match why {
        SaveError::Encode(_) => t!("Glint couldn't write them out as text."),
        SaveError::Write(_) => match i18n::os_reason(why) {
            Some(reason) => t!("Couldn't write the settings file: {reason}", reason = reason),
            None => t!("Couldn't write the settings file."),
        },
        SaveError::NoWorker(_) => {
            t!("Glint couldn't start saving them as they change. They will be saved when Glint quits.")
        }
    };
    let note = Notification::error(words).title(t!("Couldn't save your settings"));
    // A task: it may be called while the window is being updated.
    cx.spawn(async move |cx| cx.update(|cx| say(note, cx))).detach();
}

/// Says that the saved settings couldn't be read at start, if so: they were set aside, or left as they are, and then
/// this run saves nothing (`notify_corrupt_settings`).
pub(crate) fn settings_unread(cx: &mut App) {
    let title = t!("Your saved settings couldn't be read");
    if persistence::file_kept(cx) {
        let words =
            t!("Glint started with its defaults and left the file as it is. What you change now won't be saved.");
        say(Notification::warning(words).title(title.clone()), cx);
    }
    let aside = persistence::corrupt_file_set_aside(cx).map(name_of);
    if let Some(name) = aside {
        let words = t!(
            "Glint started with its defaults and kept the old file as {name}.",
            name = name
        );
        say(Notification::warning(words).title(title), cx);
    }
}

/// Says that last time's tabs were left out, after two starts with them that failed, and where they are kept.
pub(crate) fn tabs_left_out(kept: &std::path::Path, cx: &mut App) {
    let words = t!(
        "{app} closed unexpectedly twice while opening them. They are kept in {file}.",
        app = NAME,
        file = kept.display().to_string()
    );
    say(
        Notification::warning(words)
            .title(t!("Your last tabs weren't opened"))
            .autohide(false),
        cx,
    );
}

/// Says that the folder a tab was on last time is gone.
pub(crate) fn gone(folder: &Location, cx: &mut App) {
    let notice = Notice::NoLongerAvailable {
        path: folder.text().into_owned(),
    };
    if let Some(note) = notification(&notice) {
        say(note, cx);
    }
}
