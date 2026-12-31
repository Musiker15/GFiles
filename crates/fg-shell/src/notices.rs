//! What the explorer has to say, as notifications in the window. The words are Glint's own, from
//! `glint-ui/src/startup/toasts.rs` (`notice_for`, private there), so its translations hold.

use crate::NAME;
use crate::drives::{self, Wanted};
use fg_views::clouds::{self, Account};
use glint_explorer::explorer::{self, Notice};
use glint_explorer::persistence::{self, SaveError, Unsaved};
use glint_kit::actions;
use glint_kit::i18n::{self, Separator};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::location::Location;
use glint_model::paths::{Keeper, into_text};
use glint_views::notices::{kept_by, list_of, name_of, not_on};

/// "Windows keeps it closed": one at a time.
struct ClosedToast;
/// "It is only online": one at a time.
struct OnlineToast;
/// "It opens with 7-Zip": one at a time.
struct SevenZipToast;

/// Says `notice` in `window`: a notification, or the question for the password of an archive whose list of files is
/// encrypted, or of a drive that is locked.
pub(crate) fn show(notice: &Notice, window: &mut Window, cx: &mut App) {
    if let Notice::ArchivePassword { path, tab, select, .. } = notice {
        glint_views::dialogs::password::ask_for_notice(window, cx, path.clone(), *tab, select.clone());
    } else if let Notice::DriveLocked {
        path,
        tab,
        select,
        message,
    } = notice
    {
        let wanted = Wanted {
            place: path.clone(),
            tab: *tab,
            select: select.clone(),
            message: message.clone(),
        };
        drives::unlock(wanted, cx);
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
        Notice::ArchivePassword { .. } | Notice::DriveLocked { .. } => return None,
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
            "Restore it to the folder it was deleted from, or cut it or drag it to another folder in GFiles."
        ))
        .title(t!("In the Recycle Bin")),
        Notice::ReadOnly => Notification::info(t!(
            "Only a zip, a 7z or a tar can be changed, and none that is split or in another archive. To change something, copy it out first."
        ))
        .title(t!("This archive can't be changed")),
        Notice::NotInArchive => Notification::info(t!(
            "In an archive you can add files, make folders, delete, and rename one item at a time. For anything else, copy it out first."
        ))
        .title(t!("Not possible inside an archive")),
        Notice::SharedBy { server } => only_there(Keeper::Server(server)),
        Notice::StoragesOf { device } => only_there(Keeper::Device(device)),
        Notice::NotOnDevice { device } => {
            Notification::info(t!("Copy the items to this PC first.")).title(not_on(device))
        }
        Notice::NotHere { path } => Notification::info(t!("OneDrive isn't running, so it can't be downloaded."))
            .title(t!("“{name}” is only online", name = name_of(path)))
            .id::<OnlineToast>()
            .action(|_, _, _| {
                Button::new("fg-start-onedrive")
                    .label(t!("Start OneDrive"))
                    .on_click(|_, window, cx| {
                        window.remove_notification::<OnlineToast>(cx);
                        clouds::start(Account::SignedIn, cx);
                    })
            }),
        Notice::CouldNotOpenFile { path, message } => {
            Notification::error(message.clone()).title(t!("Couldn't open “{name}”", name = name_of(path)))
        }
        Notice::CouldNotGetAccess { path, message } => {
            Notification::error(message.clone()).title(t!("Couldn't get access to “{name}”", name = name_of(path)))
        }
        Notice::Message(text) => Notification::info(text.clone()),
    })
}

/// Who alone changes the folders of a list, a server's shares or a phone's storages.
fn only_there(keeper: Keeper<'_>) -> Notification {
    Notification::info(kept_by(keeper)).title(list_of(keeper))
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
    let note = Notification::error(save_failed_words(why)).title(t!("Couldn't save your settings"));
    // A task: it may be called while the window is being updated.
    cx.spawn(async move |cx| cx.update(|cx| say(note, cx))).detach();
}

/// Why the settings couldn't be saved.
pub(crate) fn save_failed_words(why: &SaveError) -> SharedString {
    match why {
        SaveError::Encode(_) => t!("Glint couldn't write them out as text."),
        SaveError::Write(error) => match (error.folder(), i18n::os_reason(why)) {
            (Some(folder), Some(reason)) => t!(
                "Couldn't write in {folder}: {reason}",
                folder = into_text(folder),
                reason = reason
            ),
            _ => t!("Couldn't write the settings file."),
        },
        SaveError::NoWorker(_) => {
            t!("Glint couldn't start saving them as they change. They will be saved when Glint quits.")
        }
    }
}

/// What is said when this run saves nothing: a title, and why.
pub(crate) fn unsaved_words(why: Unsaved) -> (SharedString, SharedString) {
    match why {
        Unsaved::Unreadable => (
            t!("Your saved settings couldn't be read"),
            t!("Glint started with its defaults and left the file as it is. What you change now won't be saved."),
        ),
        Unsaved::InUse => (
            t!("Changes won't be saved"),
            t!(
                "This portable Glint is also open elsewhere, on this PC or on another one, and that one does the saving. To save here, close it there and start Glint again."
            ),
        ),
        Unsaved::ReadOnly => {
            let folder = glint_core::host::PathResolver.app_data_dir().unwrap_or_default();
            (
                t!("Changes won't be saved"),
                t!("Glint can't write in {folder}.", folder = into_text(folder)),
            )
        }
    }
}

/// Says that this run saves nothing, and why, and that the saved settings couldn't be read and were set aside
/// (`notify_settings_trouble`).
pub(crate) fn settings_trouble(cx: &mut App) {
    let title = t!("Your saved settings couldn't be read");
    for why in persistence::unsaved(cx).to_vec() {
        let (title, words) = unsaved_words(why);
        // It is so until the app ends, so the notice goes when it is closed.
        say(Notification::warning(words).title(title).autohide(false), cx);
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
            .hide_after(std::time::Duration::from_secs(20)),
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
