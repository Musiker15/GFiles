//! The commands that keys and the buttons of the toolbar can stand for. The app says once which there are and when each
//! can be used; what they do is up to it, as actions that its window answers.

use glint_kit::kit::prelude::*;
use std::sync::{PoisonError, RwLock};

/// A command.
#[derive(Clone, Copy)]
pub struct Command {
    /// What it is kept under: Files' name for it (`CommandCodes`), where Files has it.
    pub code: &'static str,
    /// What it is called, in English.
    pub what: &'static str,
    pub sign: IconName,
    /// Has what holds the keyboard do it.
    pub action: fn() -> Box<dyn Action>,
}

static ALL: RwLock<&'static [Command]> = RwLock::new(&[]);

/// Says which commands there are, for the whole process.
pub fn offer(commands: &'static [Command]) {
    *ALL.write().unwrap_or_else(PoisonError::into_inner) = commands;
}

/// All of them.
#[must_use]
pub fn all() -> &'static [Command] {
    *ALL.read().unwrap_or_else(PoisonError::into_inner)
}

/// The one kept under `code`.
#[must_use]
pub fn of(code: &str) -> Option<&'static Command> {
    all().iter().find(|command| command.code == code)
}

/// The one that does `action`.
#[must_use]
pub fn doing(action: &dyn Action) -> Option<&'static Command> {
    all().iter().find(|command| (command.action)().partial_eq(action))
}

/// Says of each of these commands whether it can do something now.
type Rule = fn(&[&Command], &App) -> Vec<bool>;

struct Rules(Rule);

impl Global for Rules {}

/// Has the buttons ask `can` which of their commands can do something. Without it all can. It is asked for all of them at
/// once, so that it has to look at what is selected only once.
pub fn set_rule(cx: &mut App, can: Rule) {
    cx.set_global(Rules(can));
}

/// Which of `commands` can do something now, in their order.
#[must_use]
pub fn can(commands: &[&Command], cx: &App) -> Vec<bool> {
    match cx.try_global::<Rules>() {
        Some(Rules(can)) => can(commands, cx),
        None => vec![true; commands.len()],
    }
}
