//! The page "Library" (`Views/Properties/LibraryPage.xaml`): the folders that a library shows as one, and the one that
//! gets what is saved there.

use super::parts::{self, RowKey, Rows, card};
use super::{Failure, PageView, Saved, SharedHost, reason};
use fg_properties::{Library, write_library};
use fg_theme::{FilesPalette, palette};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::paths::same_path;
use gpui_kit::component::tooltip::Tooltip;
use std::path::{Path, PathBuf};

const ROW: Pixels = px(32.);

pub(super) struct LibraryPage {
    path: PathBuf,
    /// What the library shows, and what it is to show.
    before: Library,
    after: Library,
    chosen: Option<usize>,
    /// Whether the user is picking a folder.
    picking: bool,
    scrolled: ScrollHandle,
    rows: Rows,
    host: SharedHost,
}

/// Whether `one` and `other` are the same folder by their names.
fn same(one: &Path, other: &Path) -> bool {
    match (one.to_str(), other.to_str()) {
        (Some(one), Some(other)) => same_path(one, other),
        _ => one == other,
    }
}

impl LibraryPage {
    pub(super) fn new(path: PathBuf, library: Library, host: SharedHost) -> Self {
        Self {
            path,
            after: library.clone(),
            before: library,
            chosen: None,
            picking: false,
            scrolled: ScrollHandle::new(),
            rows: Rows::default(),
            host,
        }
    }

    fn is_default(&self, folder: &Path) -> bool {
        self.after
            .default
            .as_deref()
            .is_some_and(|default| same(default, folder))
    }

    /// The chosen folder, where it isn't the default one: only that can become the default, or go.
    fn may_change(&self) -> Option<usize> {
        let at = self.chosen?;
        let folder = self.after.folders.get(at)?;
        (!self.is_default(folder)).then_some(at)
    }

    fn choose(&mut self, at: usize, cx: &mut Context<Self>) {
        if at < self.after.folders.len() {
            self.chosen = Some(at);
            self.scrolled.scroll_to_item(at);
            cx.notify();
        }
    }

    /// Asks for a folder, and puts it into the library.
    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.picking = true;
        cx.notify();
        let picked = self.host.pick_folder(window, cx);
        cx.spawn(async move |this, cx| {
            let picked = picked.await;
            this.update(cx, |this, cx| {
                this.picking = false;
                if let Some(folder) = picked {
                    this.add(folder, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Adds `folder`, or chooses it where it is there already. The first of all is the default.
    fn add(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let there = self.after.folders.iter().position(|one| same(one, &folder));
        let at = there.unwrap_or_else(|| {
            if self.after.folders.is_empty() {
                self.after.default = Some(folder.clone());
            }
            self.after.folders.push(folder);
            self.after.folders.len() - 1
        });
        self.choose(at, cx);
    }

    fn make_default(&mut self, cx: &mut Context<Self>) {
        if let Some(at) = self.may_change() {
            self.after.default = self.after.folders.get(at).cloned();
            cx.notify();
        }
    }

    fn remove(&mut self, cx: &mut Context<Self>) {
        if let Some(at) = self.may_change() {
            self.after.folders.remove(at);
            self.chosen = (!self.after.folders.is_empty()).then(|| at.saturating_sub(1));
            cx.notify();
        }
    }

    fn on_row_key(&mut self, at: usize, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.rows.key(at, event, window) else {
            return;
        };
        cx.stop_propagation();
        // What the key is for is the row that has the keyboard, whichever was chosen before.
        self.choose(at, cx);
        match key {
            RowKey::Choose(at) => self.choose(at, cx),
            RowKey::Remove => self.remove(cx),
        }
        self.rows.focus(self.chosen, window, cx);
    }

    /// The buttons over the list.
    fn commands(&self, cx: &Context<Self>) -> AnyElement {
        let may = self.may_change().is_some();
        row_start()
            .gap(px(4.))
            .child(
                Button::new("fg-properties-library-add")
                    .ghost()
                    .icon(IconName::Plus)
                    .label(t!("Add"))
                    .disabled(self.picking)
                    .on_click(cx.listener(|this, _, window, cx| this.pick(window, cx))),
            )
            .child(
                Button::new("fg-properties-library-default")
                    .ghost()
                    .icon(IconName::Check)
                    .label(t!("Default"))
                    .tooltip(t!("Set as default save location"))
                    .disabled(!may)
                    .on_click(cx.listener(|this, _, _, cx| this.make_default(cx))),
            )
            .child(
                Button::new("fg-properties-library-remove")
                    .ghost()
                    .icon(IconName::Trash)
                    .label(t!("Remove"))
                    .disabled(!may)
                    .on_click(cx.listener(|this, _, _, cx| this.remove(cx))),
            )
            .into_any_element()
    }

    /// The folder at `at` in the list.
    fn row(&self, at: usize, folder: &Path, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let (chosen, default) = (self.chosen == Some(at), self.is_default(folder));
        let focus = self.rows.handle(at, self.chosen);
        let place = isolate(folder.display().to_string());
        let said = if default {
            format!("{place}, {}", t!("Default")).into()
        } else {
            place.clone()
        };
        let (hover, ring) = (p.subtle_secondary, p.accent);
        row_start()
            .id(("fg-properties-library-folder", at))
            .role(Role::ListBoxOption)
            .aria_label(said)
            .aria_selected(chosen)
            .on_key_down(cx.listener(move |this, event, window, cx| this.on_row_key(at, event, window, cx)))
            .test_support()
            .when_some(focus, |row, focus| row.track_focus(&focus))
            .h(ROW)
            .flex_none()
            .mx(px(4.))
            .px(px(12.))
            .gap(px(12.))
            .rounded(px(4.))
            .border_1()
            .border_color(transparent_black())
            .when(chosen, |row| row.bg(p.subtle_secondary))
            .hover(move |style| style.bg(hover))
            .focus_visible(move |style| style.border_color(ring))
            .child(
                div()
                    .size(px(16.))
                    .flex_none()
                    .when(default, |mark| mark.child(icon(IconName::Check).size(px(16.)))),
            )
            .child(div().flex_1().min_w_0().truncate().text_start().child(place.clone()))
            .tooltip(move |window, cx| Tooltip::new(place.clone()).build(window, cx))
            .on_click(cx.listener(move |this, _, _, cx| this.choose(at, cx)))
            .into_any_element()
    }
}

impl PageView for LibraryPage {
    fn is_changed(&self, _: &App) -> bool {
        self.before != self.after
    }

    fn save(&mut self, cx: &mut Context<Self>) -> Task<Saved> {
        let (path, before, after) = (self.path.clone(), self.before.clone(), self.after.clone());
        let written = after.clone();
        let writing = cx.background_spawn(async move { write_library(&path, &before, &after) });
        cx.spawn(async move |this, cx| {
            if let Err(error) = writing.await {
                return Err(vec![Failure {
                    what: t!("Library"),
                    reason: reason(&error),
                }]);
            }
            this.update(cx, |this, cx| {
                this.before = written;
                cx.notify();
            })
            .ok();
            Ok(())
        })
    }

    fn moved(&mut self, to: &[PathBuf], _: &mut Context<Self>) {
        if let [path] = to {
            self.path.clone_from(path);
        }
    }
}

impl Render for LibraryPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.rows.fit(self.after.folders.len(), cx);
        let p = palette(cx);
        let name = t!("Locations");
        let folders = self.after.folders.iter().enumerate();
        let rows: Vec<AnyElement> = folders.map(|(at, folder)| self.row(at, folder, &p, cx)).collect();
        let list = card(&p)
            .child(
                row_start()
                    .min_h(px(48.))
                    .px(px(16.))
                    .py(px(4.))
                    .gap(px(8.))
                    .flex_wrap()
                    .child(div().flex_1().min_w_0().text_start().child(name.clone()))
                    .child(self.commands(cx)),
            )
            .child(parts::divider(&p))
            .map(|card| {
                if rows.is_empty() {
                    let said = t!("No locations");
                    return card.child(
                        div()
                            .id("fg-properties-library-empty")
                            .role(Role::Note)
                            .aria_label(said.clone())
                            .test_support()
                            .p(px(16.))
                            .text_start()
                            .child(said),
                    );
                }
                card.child(
                    col()
                        .id("fg-properties-library-folders")
                        .role(Role::ListBox)
                        .aria_label(name)
                        .test_support()
                        .py(px(4.))
                        .track_scroll(&self.scrolled)
                        .children(rows),
                )
            })
            .into_any_element();
        parts::page("fg-properties-library", t!("Library"), [list])
    }
}
