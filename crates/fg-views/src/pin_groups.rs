//! Groups of pinned folders: folders that stand together in the sidebar under a name. They are this app's own, one level
//! deep, and only sort what is pinned: Windows' Quick access has no groups, so File Explorer shows the same folders as a
//! plain list.

use crate::choices::{self, choices};
use crate::pins;
use fg_import::PinGroup;
use fg_theme::palette;
use glint_explorer::persistence;
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_model::location::{Location, Moves};
use glint_model::store::clean_pin_name;
use glint_views::dialogs;

/// The most groups there can be, and the most folders in one.
const MOST: usize = 200;

/// `groups` as they may be: each with a name that no other has and with folders, and each folder in one of them.
#[must_use]
pub fn tidy(groups: impl IntoIterator<Item = PinGroup>) -> Vec<PinGroup> {
    let mut tidied: Vec<PinGroup> = Vec::new();
    for group in groups {
        let name = clean_pin_name(&group.name);
        if name.is_empty() || tidied.len() == MOST && at(&tidied, &name).is_none() {
            continue;
        }
        let new: Vec<String> = group
            .folders
            .into_iter()
            .filter(|folder| of(&tidied, &Location::parse(folder)).is_none())
            .collect();
        let at = at(&tidied, &name).unwrap_or_else(|| {
            tidied.push(PinGroup {
                name,
                folders: Vec::new(),
                folded: group.folded,
            });
            tidied.len() - 1
        });
        if let Some(group) = tidied.get_mut(at) {
            for folder in new {
                let place = Location::parse(&folder);
                if group.folders.len() < MOST && !has(group, &place) {
                    group.folders.push(folder);
                }
            }
        }
    }
    tidied.retain(|group| !group.folders.is_empty());
    tidied
}

/// Where the group `name` is among `groups`, however its letters are written.
fn at(groups: &[PinGroup], name: &str) -> Option<usize> {
    let name = name.to_lowercase();
    groups.iter().position(|group| group.name.to_lowercase() == name)
}

/// Whether `group` has `place`.
#[must_use]
pub fn has(group: &PinGroup, place: &Location) -> bool {
    group.folders.iter().any(|folder| Location::parse(folder).same(place))
}

/// Whether `folder` is one of `places`.
fn is_one_of(places: &[Location], folder: &str) -> bool {
    let folder = Location::parse(folder);
    places.iter().any(|place| folder.same(place))
}

/// The group among `groups` that `place` is in.
#[must_use]
pub fn of<'a>(groups: &'a [PinGroup], place: &Location) -> Option<&'a PinGroup> {
    groups.iter().find(|group| has(group, place))
}

/// Puts `places` at the end of the group `name`, which is made if there is none. They leave the groups they were in.
pub fn put(groups: &mut Vec<PinGroup>, name: &str, places: &[Location]) {
    let folders = places.iter().map(|place| place.text().into_owned());
    let at = at(groups, name).unwrap_or_else(|| {
        groups.push(PinGroup {
            name: name.to_owned(),
            ..PinGroup::default()
        });
        groups.len() - 1
    });
    for (one, group) in groups.iter_mut().enumerate() {
        if one == at {
            // Those it has already stay where they are.
            group.folders.extend(folders.clone());
        } else {
            group.folders.retain(|folder| !is_one_of(places, folder));
        }
    }
    *groups = tidy(std::mem::take(groups));
}

/// Takes `places` out of the groups they are in. One that has no folder left goes.
pub fn take_out(groups: &mut Vec<PinGroup>, places: &[Location]) {
    for group in groups.iter_mut() {
        group.folders.retain(|folder| !is_one_of(places, folder));
    }
    groups.retain(|group| !group.folders.is_empty());
}

/// Calls the group `name` `new` from now on: whether it does, which it doesn't when another one is called so.
pub fn rename(groups: &mut [PinGroup], name: &str, new: &str) -> bool {
    let (from, new) = (at(groups, name), clean_pin_name(new));
    let free = at(groups, &new).is_none_or(|there| Some(there) == from);
    match from.and_then(|from| groups.get_mut(from)) {
        Some(group) if free && !new.is_empty() => {
            group.name = new;
            true
        }
        _ => false,
    }
}

/// Moves the group `name` one place up, or down.
pub fn step(groups: &mut [PinGroup], name: &str, up: bool) {
    let Some(from) = at(groups, name) else { return };
    let to = if up { from.checked_sub(1) } else { Some(from + 1) };
    if let Some(to) = to.filter(|to| *to < groups.len()) {
        groups.swap(from, to);
    }
}

/// Changes the groups.
pub(crate) fn change(cx: &mut App, change: impl FnOnce(&mut Vec<PinGroup>)) {
    choices::change(cx, |choices| change(&mut choices.pin_groups));
}

/// Takes the group `name` away. Its folders stay pinned.
pub(crate) fn dissolve(cx: &mut App, name: &str) {
    change(cx, |groups| groups.retain(|group| group.name != name));
}

/// Takes `place` out of its group. It stays pinned.
pub fn leave(place: &Location, cx: &mut App) {
    change(cx, |groups| take_out(groups, std::slice::from_ref(place)));
}

/// The folders of the group `name` that are pinned, in their order.
#[must_use]
pub fn places(name: &str, cx: &App) -> Vec<Location> {
    let pinned = persistence::app(cx)
        .map(|app| app.pinned.as_slice())
        .unwrap_or_default();
    let group = choices(cx).pin_groups.iter().find(|group| group.name == name);
    let folders = group.into_iter().flat_map(|group| &group.folders);
    folders
        .map(|folder| Location::parse(folder))
        .filter(|place| pinned.iter().any(|pin| pin.same(place)))
        .collect()
}

/// Puts `places` in the group `name`, and pins those that aren't yet.
pub fn add(name: &str, places: Vec<Location>, window: &mut Window, cx: &mut App) {
    change(cx, |groups| put(groups, name, &places));
    let pinned = persistence::app(cx).map(|app| app.pinned.clone()).unwrap_or_default();
    let new: Vec<Location> = places
        .into_iter()
        .filter(|place| !pinned.iter().any(|pin| pin.same(place)))
        .collect();
    if !new.is_empty() {
        pins::set(new, true, window, cx);
    }
}

/// Folders were moved or renamed here: the groups take them along, as the pins do.
pub(crate) fn follow(moves: &Moves, cx: &mut App) {
    let mut groups = choices(cx).pin_groups.clone();
    for folder in groups.iter_mut().flat_map(|group| &mut group.folders) {
        if let Some(there) = moves.text(folder) {
            *folder = there;
        }
    }
    if groups != choices(cx).pin_groups {
        change(cx, |now| *now = tidy(groups));
    }
}

/// What a name is asked for.
#[derive(Clone)]
enum Names {
    /// A new group with these folders.
    New(Vec<Location>),
    /// The group that is called so.
    Old(String),
}

/// The box that asks for the name of a group.
pub(crate) struct GroupName {
    what: Names,
    input: Entity<InputState>,
    taken: bool,
    _typed: Subscription,
}

/// Asks what a new group with `places` is to be called.
pub fn ask_new(places: Vec<Location>, window: &mut Window, cx: &mut App) {
    ask(Names::New(places), window, cx);
}

/// Asks what the group `name` is to be called.
pub(crate) fn ask_other(name: &str, window: &mut Window, cx: &mut App) {
    ask(Names::Old(name.to_owned()), window, cx);
}

fn ask(what: Names, window: &mut Window, cx: &mut App) {
    let (title, shown) = match &what {
        Names::New(_) => (t!("New group"), String::new()),
        Names::Old(name) => (t!("Rename group"), name.clone()),
    };
    let view = cx.new(|cx| {
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(t!("Name of the group"));
            state.set_value(shown, window, cx);
            state.select_all(window, cx);
            state
        });
        let typed = cx.subscribe_in(
            &input,
            window,
            |this: &mut GroupName, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.accept(window, cx),
                InputEvent::Change => {
                    this.taken = false;
                    cx.notify();
                }
                _ => {}
            },
        );
        GroupName {
            what,
            input,
            taken: false,
            _typed: typed,
        }
    });
    let input = view.read(cx).input.clone();
    dialogs::show(window, cx, title, px(420.), view);
    window.focus(&input.focus_handle(cx), cx);
}

impl GroupName {
    fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = clean_pin_name(&self.input.read(cx).value());
        if name.is_empty() {
            return;
        }
        match self.what.clone() {
            Names::New(places) => {
                window.close_dialog(cx);
                add(&name, places, window, cx);
            }
            Names::Old(old) => {
                let mut done = false;
                change(cx, |groups| done = rename(groups, &old, &name));
                if done {
                    window.close_dialog(cx);
                } else {
                    self.taken = true;
                    cx.notify();
                }
            }
        }
    }
}

impl Render for GroupName {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let ok = match self.what {
            Names::New(_) => t!("Create"),
            Names::Old(_) => t!("Rename"),
        };
        let taken = self.taken.then(|| {
            let why = t!("Another group has this name.");
            div()
                .id("fg-group-taken")
                .role(Role::Alert)
                .aria_label(why.clone())
                .test_support()
                .text_color(theme::tokens(cx).destructive)
                .child(why)
        });
        col()
            .id("fg-group-name")
            .role(Role::Group)
            .aria_label(t!("Name of the group"))
            .test_support()
            .gap(px(12.))
            .text_size(theme::size::SM)
            .text_color(p.text)
            .text_start()
            .child(Input::new(&self.input).aria_label(t!("Name of the group")))
            .children(taken)
            .child(div().text_size(theme::size::XS).text_color(p.text_secondary).child(t!(
                "Groups are only here. File Explorer shows the same folders as a plain list."
            )))
            .child(dialogs::last_line([
                Button::new("fg-group-cancel")
                    .label(t!("Cancel"))
                    .on_click(|_, window, cx| window.close_dialog(cx)),
                Button::new("fg-group-ok")
                    .primary()
                    .label(ok)
                    .on_click(cx.listener(|this, _, window, cx| this.accept(window, cx))),
            ]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(name: &str, folders: &[&str]) -> PinGroup {
        PinGroup {
            name: name.into(),
            folders: folders.iter().map(ToString::to_string).collect(),
            folded: false,
        }
    }

    fn place(path: &str) -> Location {
        Location::parse(path)
    }

    #[test]
    fn a_folder_is_in_one_group_and_a_name_is_there_once() {
        let kept = tidy([
            group("Work", &["C:\\a", "c:\\A", "C:\\b"]),
            group("  ", &["C:\\c"]),
            group("Home", &["C:\\b"]),
            group("work", &["C:\\d"]),
        ]);
        assert_eq!(kept, [group("Work", &["C:\\a", "C:\\b", "C:\\d"])]);
    }

    #[test]
    fn a_folder_leaves_its_group_for_another_and_an_empty_group_goes() {
        let mut groups = vec![group("Work", &["C:\\a"]), group("Home", &["C:\\b"])];
        put(&mut groups, "HOME", &[place("c:\\a")]);
        assert_eq!(groups, [group("Home", &["C:\\b", "c:\\a"])]);
        put(&mut groups, "Home", &[place("C:\\b")]);
        assert_eq!(groups, [group("Home", &["C:\\b", "c:\\a"])], "it is there already");
        put(&mut groups, "New", &[place("C:\\b")]);
        assert_eq!(groups, [group("Home", &["c:\\a"]), group("New", &["C:\\b"])]);
        take_out(&mut groups, &[place("C:\\a")]);
        assert_eq!(groups, [group("New", &["C:\\b"])]);
    }

    #[test]
    fn no_two_groups_get_the_same_name() {
        let mut groups = vec![group("Work", &["C:\\a"]), group("Home", &["C:\\b"])];
        assert!(!rename(&mut groups, "Work", " home "));
        assert!(!rename(&mut groups, "Work", " "));
        assert!(rename(&mut groups, "Work", "work"), "its own name in other letters");
        assert!(rename(&mut groups, "work", "Office"));
        step(&mut groups, "Office", false);
        step(&mut groups, "Office", false);
        assert_eq!(groups, [group("Home", &["C:\\b"]), group("Office", &["C:\\a"])]);
        step(&mut groups, "Office", true);
        step(&mut groups, "Office", true);
        assert_eq!(groups[0].name, "Office");
    }
}
