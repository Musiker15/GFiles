//! An item's rights as they are edited, before they are saved. The page and the one below it work on the same.

use fg_properties::{Account, AccountKind, Entry, Reach, Rights, Sid, Verdict, holds, mask, press, press_single};
use std::collections::HashMap;

/// What a new entry of a folder is for: all there is in it, and the folder.
const ALL_IN_IT: Reach = Reach {
    folders: true,
    files: true,
    only_below: false,
    one_level: false,
};

/// The rights that have a box of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Basic {
    Full,
    Modify,
    ReadExecute,
    /// The same as [`ReadExecute`](Self::ReadExecute), for folders alone.
    List,
    Read,
    Write,
}

impl Basic {
    /// Those a folder has, or a file.
    pub(crate) fn of(folder: bool) -> impl Iterator<Item = Self> {
        let all = [
            Self::Full,
            Self::Modify,
            Self::ReadExecute,
            Self::List,
            Self::Read,
            Self::Write,
        ];
        all.into_iter().filter(move |basic| folder || *basic != Self::List)
    }

    pub(crate) fn mask(self) -> u32 {
        match self {
            Self::Full => mask::FULL,
            Self::Modify => mask::MODIFY,
            Self::ReadExecute | Self::List => mask::READ_EXECUTE,
            Self::Read => mask::READ,
            Self::Write => mask::WRITE,
        }
    }

    /// Its word.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Modify => "modify",
            Self::ReadExecute => "read-execute",
            Self::List => "list",
            Self::Read => "read",
            Self::Write => "write",
        }
    }

    /// Whether `entry` has it.
    pub(crate) fn is_in(self, entry: &Entry) -> bool {
        let Reach { folders, files, .. } = entry.reach;
        holds(entry.mask, self.mask())
            && match self {
                Self::ReadExecute => files || !folders,
                Self::List => folders || !files,
                _ => true,
            }
    }
}

/// The rights of an item, with what was changed.
#[derive(Clone, Debug, Default)]
pub(crate) struct Edited {
    /// As they were read.
    pub(crate) before: Rights,
    pub(crate) entries: Vec<Entry>,
    /// Whether nothing is to come from the folders above.
    pub(crate) protected: bool,
    /// Those whose name is known.
    pub(crate) accounts: HashMap<Sid, Account>,
    /// The entry whose rights are shown, by its place.
    pub(crate) chosen: Option<usize>,
}

impl Edited {
    pub(crate) fn new(before: Rights) -> Self {
        let entries = before.entries.clone().unwrap_or_default();
        Self {
            chosen: (!entries.is_empty()).then_some(0),
            protected: before.protected,
            before,
            entries,
            accounts: HashMap::new(),
        }
    }

    /// Whether there is something to save.
    pub(crate) fn is_changed(&self) -> bool {
        self.protected != self.before.protected || self.entries != self.before.entries.as_deref().unwrap_or_default()
    }

    /// Has what the folders above give come to the item, or not any more. All that came stays then, as entries of its
    /// own.
    pub(crate) fn inherit(&mut self, on: bool) {
        if !self.may_change() || on != self.protected {
            return;
        }
        self.protected = !on;
        let before = self.before.entries.as_deref().unwrap_or_default();
        let owned = || before.iter().cloned().map(Entry::into_own);
        if !on {
            self.entries = self.entries.drain(..).map(Entry::into_own).collect();
        } else if self.entries.iter().cloned().eq(owned()) {
            self.entries = before.to_vec();
        } else {
            // Those that came from above do so again, in place of what was made of them.
            for above in before.iter().filter(|entry| entry.inherited) {
                let own = above.clone().into_own();
                if let Some(at) = self.entries.iter().rposition(|entry| *entry == own) {
                    self.entries.remove(at);
                }
                self.entries.push(above.clone());
            }
            self.chosen = self
                .entries
                .len()
                .checked_sub(1)
                .map(|last| self.chosen.unwrap_or(0).min(last));
        }
    }

    /// Whether what the folders above give is to come to the item, which it didn't.
    pub(crate) fn lets_in(&self) -> bool {
        self.before.protected && !self.protected
    }

    /// Whether an entry that denies goes before one that allows now, and didn't as long as it came from above.
    pub(crate) fn hardens(&self) -> bool {
        let before = self.before.entries.as_deref().unwrap_or_default();
        let mut others = before.iter().skip_while(|entry| entry.verdict == Verdict::Deny);
        self.protected
            && !self.before.protected
            && others.any(|entry| entry.inherited && entry.verdict == Verdict::Deny)
    }

    /// Whether the entries give nobody anything here any more, and did. Where what the folders above give
    /// [comes to the item](Self::lets_in), it is all there is then.
    pub(crate) fn empties(&self) -> bool {
        let gives = |entry: &Entry| {
            entry.verdict == Verdict::Allow && !entry.reach.only_below && (entry.mask != 0 || entry.raw.is_some())
        };
        let before = self.before.entries.as_deref().unwrap_or_default();
        !self.entries.iter().any(gives) && before.iter().any(gives)
    }

    /// Whether anything may be changed. Where there is no list, everyone may do everything, and the first entry would
    /// take that from all others.
    pub(crate) fn may_change(&self) -> bool {
        self.before.may_change && self.before.entries.is_some()
    }

    /// Whether the entry at `at` may be.
    pub(crate) fn may_edit(&self, at: usize) -> bool {
        let entry = self.entries.get(at);
        self.may_change() && entry.is_some_and(|entry| !entry.inherited && entry.raw.is_none())
    }

    /// Whether the entry at `at` can go. One that isn't understood here can.
    pub(crate) fn may_remove(&self, at: usize) -> bool {
        self.may_change() && self.entries.get(at).is_some_and(|entry| !entry.inherited)
    }

    pub(crate) fn chosen(&self) -> Option<(usize, &Entry)> {
        let at = self.chosen?;
        Some((at, self.entries.get(at)?))
    }

    /// Turns the box of `right` of the entry at `at` `on` or off.
    pub(crate) fn press(&mut self, at: usize, right: Basic, on: bool) {
        if !self.may_edit(at) {
            return;
        }
        let Some(entry) = self.entries.get_mut(at) else { return };
        let nothing = entry.mask == 0;
        entry.mask = press(entry.mask, right.mask(), on);
        if !on {
            return;
        }
        let Reach { folders, files, .. } = &mut entry.reach;
        match right {
            // An entry has one reach, so files get what they have already, and this too.
            Basic::List if nothing => (*folders, *files) = (true, false),
            Basic::List if *files => *folders = true,
            // One for this folder alone stays that.
            Basic::ReadExecute if *folders => *files = true,
            _ => {}
        }
    }

    /// Has the entry at `at` give or take.
    pub(crate) fn turn(&mut self, at: usize, verdict: Verdict) {
        self.change(at, |entry| entry.verdict = verdict);
    }

    /// Has the entry at `at` be for `reach`. Whether it ends at what is right in the folder stays.
    pub(crate) fn reach(&mut self, at: usize, reach: Reach) {
        self.change(at, |entry| {
            entry.reach = Reach {
                one_level: entry.reach.one_level,
                ..reach
            };
        });
    }

    /// Turns the box of the single `right` of the entry at `at` `on` or off.
    pub(crate) fn press_single(&mut self, at: usize, right: u32, on: bool) {
        self.change(at, |entry| entry.mask = press_single(entry.mask, right, on));
    }

    fn change(&mut self, at: usize, change: impl FnOnce(&mut Entry)) {
        if self.may_edit(at)
            && let Some(entry) = self.entries.get_mut(at)
        {
            change(entry);
        }
    }

    /// Gives `who` the rights to read and run, or chooses the entry that gives them something already.
    pub(crate) fn add(&mut self, who: Sid, folder: bool) {
        if !self.may_change() {
            return;
        }
        let own = self.entries.iter().position(|entry| {
            entry.who == who && entry.verdict == Verdict::Allow && !entry.inherited && entry.raw.is_none()
        });
        self.chosen = Some(own.unwrap_or_else(|| {
            let entry = Entry {
                who,
                verdict: Verdict::Allow,
                mask: mask::READ_EXECUTE,
                reach: if folder { ALL_IN_IT } else { Reach::default() },
                inherited: false,
                raw: None,
            };
            self.entries.insert(0, entry);
            0
        }));
    }

    /// Takes the chosen entry away. The one in its place is chosen then.
    pub(crate) fn remove(&mut self) {
        let Some(at) = self.chosen.filter(|at| self.may_remove(*at)) else {
            return;
        };
        self.entries.remove(at);
        self.chosen = self.entries.len().checked_sub(1).map(|last| at.min(last));
    }

    /// Whether something is denied that wasn't.
    pub(crate) fn denies_more(&self) -> bool {
        let before = self.before.entries.as_deref().unwrap_or_default();
        let denied = |entry: &&Entry| entry.verdict == Verdict::Deny && entry.mask != 0;
        self.entries.iter().filter(denied).any(|entry| {
            let covers = |old: &Entry| {
                let (Reach { folders, files, .. }, had) = (entry.reach, old.reach);
                old.who == entry.who
                    && holds(old.mask, entry.mask)
                    && (had.folders || !folders)
                    && (had.files || !files)
                    && (!had.only_below || entry.reach.only_below)
                    && (!had.one_level || entry.reach.one_level)
            };
            !before.iter().filter(denied).any(covers)
        })
    }

    /// Whether saving sorts the entries there were, which may change who gets what: Windows goes by the first that says
    /// something, and own ones that deny come first, then those that allow, then what came from above.
    pub(crate) fn sorts(&self) -> bool {
        let before = self.before.entries.as_deref().unwrap_or_default();
        !before.is_sorted_by_key(|entry| match (entry.inherited, entry.verdict) {
            (false, Verdict::Deny) => 0,
            (false, Verdict::Allow) => 1,
            (true, _) => 2,
        })
    }

    /// The accounts the entries are for and the owner, each once, whose names aren't known yet.
    pub(crate) fn unnamed(&self) -> Vec<Sid> {
        let mut found: Vec<Sid> = Vec::new();
        for who in self.entries.iter().map(|entry| &entry.who).chain(&self.before.owner) {
            if !self.accounts.contains_key(who) && !found.contains(who) {
                found.push(who.clone());
            }
        }
        found
    }

    /// What `who` is called, with the domain in brackets, and what it is. Its number, until its name is known.
    pub(crate) fn name_of(&self, who: &Sid) -> (String, Option<String>, AccountKind) {
        match self.accounts.get(who) {
            Some(account) => {
                let domain = (!account.domain.is_empty()).then(|| format!("({}\\{})", account.domain, account.name));
                (account.name.clone(), domain, account.kind)
            }
            None => (who.to_string(), None, AccountKind::Unknown),
        }
    }
}
