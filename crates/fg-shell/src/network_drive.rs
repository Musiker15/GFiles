//! Network drives: a dialog that gives a share a drive letter, and taking the letter off again. Where a share wants a name
//! and a password, Windows asks for them in a window of its own. They never come through GFiles.

use crate::parts::{group, note, warning_line};
use fg_views::check_box::check_box;
use fg_views::preview_window;
use glint_core::fsx::Drive;
use glint_explorer::explorer::{self, drive_name};
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_views::dialogs::{self, cancel_button, last_line, main_action};
use glint_win::network::{self, Mapping};
use gpui_kit::component::searchable_list::SearchableVec;
use std::collections::HashSet;

struct MapDrive {
    letter: Entity<SelectState<SearchableVec<SharedString>>>,
    share: Entity<InputState>,
    remembered: bool,
    other_account: bool,
    /// Windows is at it, or asks for the account.
    running: bool,
    /// Why it didn't work the last time.
    failed: Option<SharedString>,
    _typed: Subscription,
}

/// Opens the dialog.
pub(crate) fn open(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| MapDrive::new(window, cx));
    let share = view.read(cx).share.clone();
    dialogs::show(window, cx, t!("Map network drive"), px(440.), view);
    share.update(cx, |share, cx| share.focus(window, cx));
}

/// The roots of the drives whose letters are being taken off.
#[derive(Default)]
struct Leaving(HashSet<String>);

impl Global for Leaving {}

/// Takes the letter off `drive`, and says so, or why it stays.
pub(crate) fn disconnect(drive: &Drive, window: &mut Window, cx: &mut App) {
    let (root, name) = (drive.path.clone(), drive_name(drive));
    if !cx.default_global::<Leaving>().0.insert(root.clone()) {
        return;
    }
    let explorer = explorer::explorer(cx);
    window
        .spawn(cx, async move |cx| {
            // As with a drive that is ejected: what plays there would keep it.
            cx.update(|_, cx| preview_window::leave(&root, cx)).ok();
            let Ok(taking) = cx.update(|_, cx| explorer.update(cx, |e, cx| e.unmap_drive(&root, cx))) else {
                return;
            };
            let taken = taking.await;
            cx.update(|window, cx| {
                cx.default_global::<Leaving>().0.remove(&root);
                explorer.update(cx, |e, cx| e.refresh_drives(cx).detach());
                let says = match taken {
                    Ok(()) => Notification::success(t!("Disconnected {name}", name = name)),
                    Err(why) => {
                        Notification::error(why.to_string()).title(t!("Couldn't disconnect {name}", name = name))
                    }
                };
                window.push_notification(says, cx);
            })
            .ok();
        })
        .detach();
}

/// The share that `typed` names, whole: `\\server\share`, and a folder in it if one is named. None for anything else.
fn share_of(typed: &str) -> Option<String> {
    let typed = typed.trim().trim_matches('"').replace('/', "\\");
    let parts: Vec<&str> = typed.strip_prefix(r"\\")?.trim_end_matches('\\').split('\\').collect();
    let good = |part: &&str| {
        !part.trim().is_empty()
            && !matches!(*part, "." | "..")
            && !part.contains(|c: char| c.is_control() || r#"<>:"|?*"#.contains(c))
    };
    (parts.len() >= 2 && parts.iter().all(good)).then(|| format!(r"\\{}", parts.join(r"\")))
}

impl MapDrive {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let letters = network::free_letters().into_iter();
        let letters: Vec<SharedString> = letters.map(|letter| format!("{letter}:").into()).collect();
        let letter = cx.new(|cx| {
            let first = (!letters.is_empty()).then(IndexPath::default);
            SelectState::new(SearchableVec::new(letters), first, window, cx)
        });
        let share = cx.new(|cx| InputState::new(window, cx).placeholder(r"\\server\share"));
        let typed = cx.subscribe(&share, |this: &mut Self, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.failed = None;
                cx.notify();
            }
        });
        Self {
            letter,
            share,
            remembered: true,
            other_account: false,
            running: false,
            failed: None,
            _typed: typed,
        }
    }

    /// What the dialog says now, if it says enough.
    fn mapping(&self, cx: &App) -> Option<Mapping> {
        Some(Mapping {
            letter: self.letter.read(cx).selected_value()?.chars().next()?,
            share: share_of(&self.share.read(cx).value())?,
            remembered: self.remembered,
            other_account: self.other_account,
        })
    }

    fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mapping) = self.mapping(cx).filter(|_| !self.running) else {
            return;
        };
        (self.running, self.failed) = (true, None);
        cx.notify();
        let failed = t!("Couldn't connect “{name}”", name = mapping.share);
        let says = t!(
            "{share} is now drive {letter}:",
            share = mapping.share,
            letter = mapping.letter
        );
        let explorer = explorer::explorer(cx);
        let going = explorer.update(cx, |e, cx| e.map_drive(mapping, cx));
        // It goes on when the dialog is closed: Windows can't be stopped.
        cx.spawn_in(window, async move |this, cx| {
            let went = going.await;
            cx.update(|window, cx| {
                let there = this.upgrade();
                if let Some(this) = &there {
                    this.update(cx, |this, cx| {
                        this.running = false;
                        this.failed = went.as_ref().err().map(|why| why.to_string().into());
                        cx.notify();
                    });
                }
                let says = match went {
                    Ok(true) => Notification::success(says),
                    // Whoever closed Windows' question knows why nothing happened.
                    Ok(false) => return,
                    // The dialog says it.
                    Err(_) if there.is_some() => return,
                    Err(why) => Notification::error(why.to_string()).title(failed),
                };
                if there.is_some() {
                    window.close_dialog(cx);
                }
                window.push_notification(says, cx);
            })
            .ok();
        })
        .detach();
    }
}

impl Render for MapDrive {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let can = !self.running && self.mapping(cx).is_some();
        main_action(cx, can, Self::go);
        let go = if self.running {
            t!("Connecting…")
        } else {
            t!("Connect")
        };
        let letter = Select::new(&self.letter).accessibility_label(t!("Drive letter"));
        let none_free = self.letter.read(cx).selected_value().is_none();
        col()
            .id("fg-map-drive")
            .role(Role::Group)
            .aria_label(t!("Map network drive"))
            .test_support()
            .gap(px(12.))
            .text_size(theme::size::SM)
            .text_start()
            .child(group(t!("Drive letter"), letter, cx))
            .when(none_free, |view| {
                view.child(warning_line(t!("Every drive letter is in use."), cx))
            })
            .child(group(
                t!("Folder on the network"),
                Input::new(&self.share).aria_label(t!("Folder on the network")),
                cx,
            ))
            .child(
                check_box("fg-map-remembered")
                    .label(t!("Connect again when I sign in"))
                    .checked(self.remembered)
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        this.remembered = *on;
                        cx.notify();
                    })),
            )
            .child(
                check_box("fg-map-other")
                    .label(t!("Use another account"))
                    .checked(self.other_account)
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        this.other_account = *on;
                        cx.notify();
                    })),
            )
            .child(note(
                t!("Windows asks for the name and the password itself. GFiles doesn't see them."),
                cx,
            ))
            .children(self.failed.clone().map(|why| {
                div()
                    .id("fg-map-failed")
                    .role(Role::Alert)
                    .aria_label(why.clone())
                    .test_support()
                    .child(warning_line(why, cx))
            }))
            .child(last_line([
                cancel_button("fg-map-cancel"),
                Button::new("fg-map-go")
                    .primary()
                    .label(go)
                    .disabled(!can)
                    .on_click(cx.listener(|this, _, window, cx| this.go(window, cx))),
            ]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_is_named_with_its_server() {
        let share = |typed: &str| share_of(typed).unwrap_or_default();
        assert_eq!(share(r"\\nas\files"), r"\\nas\files");
        assert_eq!(share(r#"  "\\nas\files\" "#), r"\\nas\files");
        assert_eq!(share("//nas/files/2026"), r"\\nas\files\2026");
        for wrong in [
            "",
            "nas",
            r"\\nas",
            r"\\nas\",
            r"\nas\files",
            r"C:\files",
            r"\\nas\\files",
        ] {
            assert_eq!(share_of(wrong), None, "{wrong}");
        }
        // These name devices of this PC, or no name at all.
        for wrong in [r"\\.\C:", r"\\.\pipe", r"\\?\C:\x", r"\\nas\..", r"\\nas\a:b"] {
            assert_eq!(share_of(wrong), None, "{wrong}");
        }
    }
}
