//! The keys, as someone changed them. Only what differs from the first ones is kept: for a command, all the keys it has
//! instead. Everything here works on the table Glint binds its keys from, so what menus and tooltips show is what works.

mod combination;
mod dialog;
#[cfg(test)]
mod tests;

use crate::choices::choices;
use crate::commands;
use glint_kit::actions::{self, Binding};
use glint_kit::kit::prelude::*;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::rc::Rc;
use std::sync::{PoisonError, RwLock};

pub use combination::{Refused, check, combination, of_event};
pub(crate) use dialog::open;

/// The keys that were chosen, by what each command is kept under. None for one that has its first ones, and an empty
/// list for one that has no key any more.
pub type Chosen = BTreeMap<String, Vec<String>>;

/// The app's own keys over Glint's, before anyone changed one.
static OWN: RwLock<&'static [Binding]> = RwLock::new(&[]);

/// These stand for more than one thing each, by what comes with them (the tab's number, the side): their keys belong
/// together, and stay.
const TOGETHER: &[&str] = &[
    "glint::GoToTab",
    "glint::GoToPane",
    "glint::MovePane",
    "glint::LabelSelection",
    "glint::ShowHistory",
];

/// Where a key can be chosen: anywhere in the window, or in the list. In a preview, a box or a dialog other keys apply.
const ANYWHERE: &str = "Workspace";
const IN_THE_LIST: &str = "FileList";

/// What a command is kept under: its code, or the name of its action where it has none.
#[must_use]
pub fn id_of(action: &dyn Action) -> &'static str {
    commands::doing(action).map_or_else(|| action.name(), |command| command.code)
}

/// The keys nobody changed: `own`, and Glint's where none of those is in its place. Before Glint binds its keys.
pub fn init(own: &'static [Binding]) {
    *OWN.write().unwrap_or_else(PoisonError::into_inner) = own;
    actions::set_app_bindings(own, &[]);
}

/// All keys as they were before anyone changed one, those of the app first.
fn first_ones() -> Vec<&'static Binding> {
    let own = *OWN.read().unwrap_or_else(PoisonError::into_inner);
    let place = |binding: &Binding| (binding.keys, binding.context);
    let taken: HashSet<_> = own.iter().map(place).collect();
    let glints = actions::BINDINGS
        .iter()
        .filter(|binding| !taken.contains(&place(binding)));
    own.iter().chain(glints).collect()
}

/// Whether its key can be changed.
fn changes(binding: &Binding) -> bool {
    let name = (binding.action)().name();
    matches!(binding.context, ANYWHERE | IN_THE_LIST) && !TOGETHER.contains(&name) && !actions::is_left_out(name)
}

/// The key as it is compared: "shift-ctrl-A" is "ctrl-shift-a".
fn same(keys: &str) -> String {
    combination(keys).unwrap_or_else(|| keys.to_owned())
}

/// The first keys of the command `id`.
#[must_use]
pub fn first_keys(id: &str) -> Vec<String> {
    let first = first_ones().into_iter().filter(|binding| changes(binding));
    first
        .filter(|binding| id_of(&*(binding.action)()) == id)
        .map(|binding| same(binding.keys))
        .collect()
}

/// Whether the command `id` can have `keys`, a combination as `combination.rs` reads them.
///
/// # Errors
///
/// Why it can't.
pub fn fits(keys: &str, id: &str) -> Result<(), Refused> {
    check(keys)?;
    if combination::is_handed_on(keys) && !first_keys(id).iter().any(|own| own == keys) {
        return Err(Refused::Types);
    }
    Ok(())
}

/// Goes by the keyboard Windows is set to, and by the next one when that changes.
pub fn follow_keyboard(cx: &mut App) {
    fn read(cx: &App) {
        let keyboard = cx.keyboard_mapper().clone();
        combination::set_keyboard(Some(Rc::new(move |stroke| keyboard.map_key_equivalent(stroke, false))));
    }
    read(cx);
    cx.on_keyboard_layout_change(|cx| {
        read(cx);
        apply(&choices(cx).keys.clone(), cx);
    })
    .detach();
}

/// One command with its keys, for the settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub id: String,
    pub what: &'static str,
    /// Its keys as GPUI writes them, the one that menus show first.
    pub keys: Vec<String>,
    /// They aren't the first ones.
    pub changed: bool,
}

/// What a key does now, and whether that can be changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holder {
    pub id: String,
    pub what: &'static str,
    pub stays: bool,
}

/// The whole table with the keys that were `chosen`. What makes no sense in there, because someone wrote it into the
/// file or a newer version did, is passed over: a command nobody knows, a key that can't be one, and a key for a second
/// time.
fn table(chosen: &Chosen) -> Vec<Binding> {
    let first = first_ones();
    let mut taken: HashSet<String> = first
        .iter()
        .filter(|binding| !changes(binding) && matches!(binding.context, ANYWHERE | IN_THE_LIST))
        .map(|binding| same(binding.keys))
        .collect();
    let mut new: BTreeMap<&str, Vec<Binding>> = BTreeMap::new();
    for (id, keys) in chosen {
        let of_it = |binding: &&&Binding| changes(binding) && id_of(&*(binding.action)()) == id.as_str();
        let before: Vec<&Binding> = first.iter().filter(of_it).copied().collect();
        let Some((action, what)) = before
            .first()
            .map(|binding| (binding.action, binding.what))
            .or_else(|| commands::of(id).map(|command| (command.action, command.what)))
        else {
            continue;
        };
        let only_there = !before.is_empty() && before.iter().all(|binding| binding.context == IN_THE_LIST);
        let bound = keys.iter().filter_map(|keys| {
            let keys = combination(keys).filter(|keys| fits(keys, id).is_ok())?;
            taken.insert(keys.clone()).then(|| Binding {
                context: if only_there || combination::only_in_the_list(&keys) {
                    IN_THE_LIST
                } else {
                    ANYWHERE
                },
                // Bound for as long as the app runs, as all others are. It is a few bytes for each key someone changes.
                keys: Box::leak(keys.into_boxed_str()),
                action,
                what,
            })
        });
        let bound = bound.collect();
        new.insert(id, bound);
    }
    let mut all = Vec::with_capacity(first.len());
    for binding in first {
        if !changes(binding) {
            all.push(copy(binding));
            continue;
        }
        let id = id_of(&*(binding.action)());
        if let Some(instead) = new.get_mut(id) {
            // In the place of the first of the old ones, once.
            all.append(instead);
        } else if !chosen.contains_key(id) && !taken.contains(&same(binding.keys)) {
            all.push(copy(binding));
        }
    }
    all.extend(new.into_values().flatten());
    all
}

fn copy(binding: &Binding) -> Binding {
    Binding {
        keys: binding.keys,
        context: binding.context,
        action: binding.action,
        what: binding.what,
    }
}

/// Binds the keys that were `chosen`, at once and in every part of the window.
pub fn apply(chosen: &Chosen, cx: &mut App) {
    if chosen.is_empty() {
        actions::set_app_bindings(*OWN.read().unwrap_or_else(PoisonError::into_inner), &[]);
    } else {
        let all: &'static [Binding] = Vec::leak(table(chosen));
        let glints: Vec<_> = actions::BINDINGS.iter().map(|old| (old.keys, old.context)).collect();
        actions::set_app_bindings(all, &glints);
    }
    actions::rebind(cx);
}

/// Every command whose keys can be changed, with those it has when these are `chosen`: first those that had keys from the
/// start, as they come in the table, then the others.
#[must_use]
pub fn lines(chosen: &Chosen) -> Vec<Line> {
    let first = first_ones();
    let mut lines: Vec<Line> = Vec::new();
    let mut add = |id: &str, what: &'static str| {
        if !lines.iter().any(|line| line.id == id) {
            lines.push(Line {
                id: id.to_owned(),
                what,
                keys: Vec::new(),
                changed: chosen.contains_key(id),
            });
        }
    };
    for binding in first.iter().filter(|binding| changes(binding)) {
        add(id_of(&*(binding.action)()), binding.what);
    }
    for command in commands::all() {
        add(command.code, command.what);
    }
    for binding in table(chosen).iter().filter(|binding| changes(binding)) {
        let id = id_of(&*(binding.action)());
        if let Some(line) = lines.iter_mut().find(|line| line.id == id) {
            line.keys.push(binding.keys.to_owned());
        }
    }
    lines
}

/// What `keys` do when these are `chosen`, anywhere or in the list.
#[must_use]
pub fn holder(keys: &str, chosen: &Chosen) -> Option<Holder> {
    let keys = same(keys);
    let all = table(chosen);
    let binding = all
        .iter()
        .find(|binding| matches!(binding.context, ANYWHERE | IN_THE_LIST) && same(binding.keys) == keys)?;
    Some(Holder {
        id: id_of(&*(binding.action)()).to_owned(),
        what: binding.what,
        stays: !changes(binding),
    })
}

/// The keys `id` has when these are `chosen`.
fn keys_of(id: &str, chosen: &Chosen) -> Vec<String> {
    let line = lines(chosen).into_iter().find(|line| line.id == id);
    line.map(|line| line.keys).unwrap_or_default()
}

/// Keeps `keys` for `id`: nothing, where they are its first ones.
fn keep(id: &str, keys: Vec<String>, chosen: &mut Chosen) {
    let first: BTreeSet<String> = first_keys(id).into_iter().collect();
    if keys.iter().map(|keys| same(keys)).collect::<BTreeSet<_>>() == first {
        chosen.remove(id);
    } else {
        chosen.insert(id.to_owned(), keys);
    }
}

/// Has `keys` do the command `id` as well, and what they did before no longer.
///
/// # Errors
///
/// Why these can't be its keys, and then nothing changed.
pub fn give(keys: &str, id: &str, chosen: &mut Chosen) -> Result<(), Refused> {
    let keys = combination(keys).ok_or(Refused::NoKey)?;
    fits(&keys, id)?;
    if let Some(holder) = holder(&keys, chosen) {
        if holder.id == id {
            return Ok(());
        }
        if holder.stays {
            return Err(Refused::Stays(holder.what));
        }
        take(&keys, &holder.id, chosen);
    }
    let mut all = keys_of(id, chosen);
    all.push(keys);
    keep(id, all, chosen);
    Ok(())
}

/// Has `keys` do the command `id` no longer.
pub fn take(keys: &str, id: &str, chosen: &mut Chosen) {
    let gone = same(keys);
    let mut all = keys_of(id, chosen);
    all.retain(|keys| same(keys) != gone);
    keep(id, all, chosen);
}

/// Gives the command `id` its first keys back, but for those that were given to another one.
pub fn reset(id: &str, chosen: &mut Chosen) {
    chosen.remove(id);
}
