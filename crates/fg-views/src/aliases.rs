//! Files' folder aliases (`Helpers/Navigation/FolderAliasHelpers.cs`): short names that the address takes for folders,
//! `@documents` for one. Which there are is chosen in the settings; until then the known folders have one each.

use crate::choices::{self, choices};
use crate::settings::pick_folder;
use glint_explorer::explorer::{self, KnownFolder};
use glint_kit::kit::prelude::*;
use glint_kit::{i18n, t, theme};
use glint_model::aliases::{self, Alias, can_be_called};
use glint_model::paths::{KnownId, into_text};
use glint_views::dialogs::{self, cancel_button, main_action};
use std::path::PathBuf;
use std::sync::Arc;

const WIDTH: Pixels = px(480.);

/// The known folders that have an alias of their own, as in Files (`CreateDefaultFolderAliases`).
const FIRST: [KnownId; 6] = [
    KnownId::Desktop,
    KnownId::Documents,
    KnownId::Downloads,
    KnownId::Pictures,
    KnownId::Music,
    KnownId::Videos,
];

/// The aliases there are.
#[must_use]
pub fn now(cx: &App) -> Vec<Alias> {
    if let Some(chosen) = &choices(cx).aliases {
        return chosen.clone();
    }
    let known = explorer::explorer(cx).read(cx).known_folders().clone();
    let first = known.iter().filter(|folder| FIRST.contains(&folder.id));
    let alias = |folder: &KnownFolder| Alias {
        name: i18n::translate(folder.id.name()).to_lowercase(),
        path: into_text(folder.path.clone()),
    };
    first.map(alias).collect()
}

/// The known folders that the address was told of last.
struct Told(Arc<[KnownFolder]>);

impl Global for Told {}

/// Tells the address which there are. The known folders come a moment after the start.
pub fn follow(changed: bool, cx: &mut App) {
    let known = explorer::explorer(cx).read(cx).known_folders().clone();
    let same = cx.try_global::<Told>().is_some_and(|told| Arc::ptr_eq(&told.0, &known));
    if changed || !same {
        cx.set_global(Told(known));
        aliases::set(now(cx));
    }
}

/// Changes the aliases, those of the known folders among them.
fn change(cx: &mut App, act: impl FnOnce(&mut Vec<Alias>)) {
    let mut all = now(cx);
    act(&mut all);
    choices::change(cx, |choices| choices.aliases = Some(all));
}

/// Takes alias number `at` away.
pub(crate) fn remove(at: usize, cx: &mut App) {
    change(cx, |all| {
        if at < all.len() {
            all.remove(at);
        }
    });
}

/// The known folders have theirs again, and there are no others.
pub(crate) fn restore(cx: &mut App) {
    choices::change(cx, |choices| choices.aliases = None);
}

/// The dialog that adds an alias, or changes one.
pub(crate) struct AliasDialog {
    /// The number of the one that is changed.
    at: Option<usize>,
    name: Entity<InputState>,
    path: Entity<InputState>,
    /// The folder wasn't found when it was to be saved.
    missing: bool,
    _typed: [Subscription; 2],
}

/// Opens the dialog for alias number `at`, or for a new one.
pub(crate) fn open(at: Option<usize>, window: &mut Window, cx: &mut App) -> Entity<AliasDialog> {
    let view = cx.new(|cx| AliasDialog::new(at, window, cx));
    let title = if at.is_some() {
        t!("Change alias")
    } else {
        t!("Add alias")
    };
    dialogs::show(window, cx, title, WIDTH, view.clone());
    let name = view.read(cx).name.clone();
    name.update(cx, |name, cx| name.focus(window, cx));
    view
}

impl AliasDialog {
    fn new(at: Option<usize>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let was = at.and_then(|at| now(cx).get(at).cloned()).unwrap_or_default();
        let name = cx.new(|cx| InputState::new(window, cx).default_value(was.name));
        let path = cx.new(|cx| InputState::new(window, cx).default_value(was.path));
        let typed = [&name, &path].map(|input| {
            cx.subscribe_in(input, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    this.missing = false;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.save(window, cx),
                _ => {}
            })
        });
        Self {
            at,
            name,
            path,
            missing: false,
            _typed: typed,
        }
    }

    /// Types both, as a person would.
    #[cfg(test)]
    pub(crate) fn type_in(&mut self, name: String, path: String, window: &mut Window, cx: &mut Context<Self>) {
        self.name.update(cx, |input, cx| input.set_value(name, window, cx));
        self.path.update(cx, |input, cx| input.set_value(path, window, cx));
        self.missing = false;
        cx.notify();
    }

    fn typed(&self, cx: &App) -> Alias {
        let path = self.path.read(cx).value();
        Alias {
            name: aliases::bare(&self.name.read(cx).value()).to_string(),
            path: path.trim().trim_matches('"').to_string(),
        }
    }

    /// What is wrong with the name.
    fn wrong(&self, cx: &App) -> Option<SharedString> {
        let name = self.typed(cx).name;
        let taken =
            |(at, alias): (usize, &Alias)| Some(at) != self.at && alias.name.to_lowercase() == name.to_lowercase();
        if name.is_empty() {
            None
        } else if !can_be_called(&name) {
            Some(t!("A name can't contain \\ or /"))
        } else if now(cx).iter().enumerate().any(taken) {
            Some(t!("There is an alias with this name already"))
        } else {
            None
        }
    }

    fn can_save(&self, cx: &App) -> bool {
        let typed = self.typed(cx);
        !typed.name.is_empty() && !typed.path.is_empty() && self.wrong(cx).is_none()
    }

    /// Looks for the folder first: an alias for one that isn't there is most likely a slip.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_save(cx) {
            return;
        }
        let alias = self.typed(cx);
        let folder = PathBuf::from(&alias.path);
        // On a drive that is asleep this takes a while.
        let looking = cx.background_spawn(async move { folder.is_absolute() && folder.is_dir() });
        cx.spawn_in(window, async move |this, cx| {
            let there = looking.await;
            this.update_in(cx, |this, window, cx| {
                // Something else was typed meanwhile.
                if this.typed(cx) != alias {
                    return;
                }
                if !there {
                    this.missing = true;
                    cx.notify();
                    return;
                }
                let at = this.at;
                change(cx, |all| match at.and_then(|at| all.get_mut(at)) {
                    Some(was) => *was = alias,
                    None => all.push(alias),
                });
                window.close_dialog(cx);
            })
            .ok();
        })
        .detach();
    }

    fn browse(window: &mut Window, cx: &mut Context<Self>) {
        let picked = pick_folder(t!("Folder for the alias"), window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(folder): Option<PathBuf> = picked.await else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                let folder = into_text(folder);
                this.path.update(cx, |path, cx| path.set_value(folder, window, cx));
                this.missing = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn field(label: SharedString, field: impl IntoElement, wrong: Option<SharedString>, cx: &App) -> Div {
        let tokens = theme::tokens(cx);
        col()
            .gap(px(6.))
            .child(div().text_size(theme::size::SM).child(label))
            .child(field)
            .children(wrong.map(|wrong| {
                div()
                    .text_size(theme::size::XS)
                    .text_color(tokens.destructive)
                    .child(wrong)
            }))
    }
}

impl Render for AliasDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let can = self.can_save(cx);
        main_action(cx, can, Self::save);
        let missing = self.missing.then(|| t!("This folder doesn't exist"));
        let name = Input::new(&self.name).aria_label(t!("Name"));
        let path = row_start()
            .gap(px(8.))
            .child(div().flex_1().child(Input::new(&self.path).aria_label(t!("Folder"))))
            .child(
                Button::new("fg-alias-browse")
                    .label(t!("Browse…"))
                    .on_click(cx.listener(|_, _, window, cx| Self::browse(window, cx))),
            );
        col()
            .id("fg-alias")
            .role(Role::Group)
            .aria_label(t!("Folder alias"))
            .test_support()
            .gap(px(16.))
            .child(Self::field(t!("Name"), name, self.wrong(cx), cx))
            .child(Self::field(t!("Folder"), path, missing, cx))
            .child(dialogs::last_line([
                cancel_button("fg-alias-cancel"),
                Button::new("fg-alias-save")
                    .primary()
                    .label(t!("Save"))
                    .disabled(!can)
                    .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
            ]))
    }
}
