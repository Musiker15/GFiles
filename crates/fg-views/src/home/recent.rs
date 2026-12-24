//! The part of the home page for the files used lately, and the lines and the menu of a file, which the tags share.

use super::menu::{Wish, file_rows};
use super::{GAP, HomeEvent, HomePage, LINE, RADIUS, SIGN, SMALL, TEXT};
use crate::hop;
use crate::sidebar::asks_for_menu;
use crate::sources::can_open;
use fg_theme::FilesPalette;
use glint_explorer::explorer;
use glint_kit::kit::prelude::*;
use glint_kit::{art, t};
use glint_model::entries::FileEntry;
use glint_model::file_types::kind_of;
use glint_model::habits::habits;
use glint_model::location::Location;
use glint_model::paths::shown_name;
use glint_views::dialogs;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

impl HomePage {
    pub(super) fn recent(&self, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let lines = self.recent.iter().enumerate().filter(|(_, entry)| can_open(entry, cx));
        let lines = lines.map(|(at, entry)| {
            let folder: SharedString = entry
                .path
                .parent()
                .map(|folder| Location::from_path(folder).text().into_owned())
                .unwrap_or_default()
                .into();
            Self::line(("fg-home-recent", at), entry, true, p, cx)
                .aria_description(folder.clone())
                .test_support()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(SMALL)
                        .text_color(p.text_secondary)
                        .truncate()
                        .child(folder),
                )
        });
        col().children(lines).into_any_element()
    }

    /// The line of a file: a press opens it, the right button and the menu key open its menu, with what the list of
    /// recent files adds to it where it is `recent`.
    pub(super) fn line(
        id: impl Into<ElementId>,
        entry: &FileEntry,
        recent: bool,
        p: &FilesPalette,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let (hover, held) = (p.subtle_secondary, p.subtle_tertiary);
        let (opened, pointed, chosen) = (entry.clone(), entry.clone(), entry.clone());
        // Where the line was drawn, for the menu that the keyboard opens.
        let place = Rc::new(Cell::new(Bounds::default()));
        let drawn = place.clone();
        let whole = SharedString::from(&entry.name);
        let shown = SharedString::from(shown_name(&entry.name, entry.dir, habits().extensions).to_string());
        let cut = shown != whole;
        let letters = shown.clone();
        let line = row_start()
            .id(id)
            .when(cut, |line| {
                line.tooltip(move |window, cx| tooltip(whole.clone(), window, cx))
            })
            .role(Role::Button)
            .aria_label(entry.name.clone())
            .tab_index(0)
            .relative()
            .h(LINE)
            .px(GAP)
            .gap(px(14.))
            .rounded(RADIUS)
            .text_color(p.text)
            .hover(move |style| style.bg(hover))
            .active(move |style| style.bg(held))
            .focus_visible(move |style| style.bg(hover))
            .child(
                canvas(move |bounds, _, _| drawn.set(bounds), |_, (), _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(div().flex_none().child(art::kind(kind_of(entry), SIGN, cx)))
            .child(
                div()
                    .flex_initial()
                    .min_w_0()
                    .text_size(TEXT)
                    .truncate()
                    .child(shown.clone()),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_file_menu(&pointed, recent, event.position, window, cx);
                }),
            )
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if asks_for_menu(event) {
                    cx.stop_propagation();
                    this.open_file_menu(&chosen, recent, place.get().center(), window, cx);
                }
            }));
        hop::pressed(line, letters, move |_, _, cx| {
            explorer::explorer(cx).update(cx, |e, cx| e.open_entry(&opened, cx).detach());
        })
    }

    /// The menu of a file, or of a folder that has a tag: that one is a place's.
    fn open_file_menu(
        &mut self,
        entry: &FileEntry,
        recent: bool,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if entry.dir {
            cx.emit(HomeEvent::ContextMenu(Location::from_path(&entry.path), at));
        } else {
            self.show_menu(file_rows(&entry.path, recent), t!("File menu"), at, window, cx);
        }
    }

    /// Takes `path` out of the list and reads the list again.
    pub(super) fn forget(path: PathBuf, cx: &mut Context<Self>) {
        // Recent's items are named by their text.
        let paths = vec![glint_model::paths::into_text(path)];
        let forgetting = explorer::explorer(cx).update(cx, |e, cx| e.forget_recent(paths, cx));
        cx.spawn(async move |this, cx| {
            forgetting.await;
            this.update(cx, |this, cx| this.read_recent(cx)).ok();
        })
        .detach();
    }

    /// Asks before the whole list is emptied: it is Windows' own, for every app.
    pub(super) fn ask_to_clear(window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.weak_entity();
        dialogs::confirm(
            window,
            cx,
            t!("Clear recent files"),
            t!(
                "Windows' list of the files and folders used lately is emptied, for File Explorer too. The files themselves stay where they are."
            ),
            t!("Clear"),
            dialogs::Question::Danger,
            move |window, cx| {
                page.update(cx, |page, cx| page.clear(window, cx)).ok();
            },
        );
    }

    fn clear(&self, window: &mut Window, cx: &mut Context<Self>) {
        let clearing = self.sources.clear_recent();
        cx.spawn_in(window, async move |this, cx| {
            let cleared = clearing.await;
            this.update_in(cx, |this, window, cx| {
                if let Err(reason) = cleared {
                    let title = t!("Couldn't clear the recent files");
                    window.push_notification(Notification::error(reason).title(title), cx);
                }
                this.read_recent(cx);
            })
            .ok();
        })
        .detach();
    }
}

impl Wish {
    /// The two that the list of recent files adds to a file's menu.
    pub(super) fn of_recent(path: &std::path::Path) -> [Self; 2] {
        [Self::Forget(path.to_path_buf()), Self::Clear]
    }
}
