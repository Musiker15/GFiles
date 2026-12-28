//! How a list is sorted and grouped, as the rows of the menus and as the palette's commands.
//!
//! Only where an app offers every column ([`Habits::all_columns`](glint_model::habits::Habits::all_columns)): Glint's
//! menus and its palette have a few keys and groups each, and neither files first nor groups the other way round. Here
//! the button of an app's bar, the menu of the folder, the menu of the list's header and the palette offer the same.

use super::menus::{Entry, Node, Run, Task};
use super::row_facts;
use crate::explorer::{Explorer, Tab};
use crate::kit::prelude::*;
use crate::{i18n, t};
use glint_model::columns::{ColumnId, USUAL_ORDER, belongs, offered};
use glint_model::entries::{FileEntry, Folders, Sort, SortKey, cloud_state};
use glint_model::groups::{DateUnit, GroupBy, Grouping};
use glint_model::habits::habits;

/// A change to how the active tab's list is sorted or grouped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrange {
    /// Sorted by this. The direction stays.
    Sort(SortKey),
    /// Sorted down, or up.
    SortDescending(bool),
    /// Sorted the other way round.
    TurnSort,
    /// Where the folders stand among the files.
    Folders(Folders),
    /// Divided by this.
    Group(GroupBy),
    /// The groups from the last to the first, or from the first to the last.
    GroupsDescending(bool),
    /// How long a stretch of time each group by a date is.
    Unit(DateUnit),
    /// The next longest stretch, and after the shortest the longest again.
    NextUnit,
    /// One group closed, by its place among them, or open.
    CloseGroup(usize, bool),
    /// Every group closed, or open.
    CloseGroups(bool),
}

impl Arrange {
    /// Does it, in the active tab.
    pub fn run(self, e: &mut Explorer, cx: &mut Context<Explorer>) {
        let Some((sort, group)) = e.active_tab().map(|tab| (tab.sort, tab.group)) else {
            return;
        };
        match self {
            Self::Sort(key) => e.set_sort(Sort { key, ..sort }, cx),
            Self::SortDescending(desc) => e.set_sort(Sort { desc, ..sort }, cx),
            Self::TurnSort => e.set_sort(
                Sort {
                    desc: !sort.desc,
                    ..sort
                },
                cx,
            ),
            Self::Folders(folders) => e.set_folders(folders, cx),
            Self::Group(by) => e.set_group(by, cx),
            Self::GroupsDescending(desc) => e.set_group_desc(desc, cx),
            Self::Unit(unit) => e.set_group_unit(unit, cx),
            Self::NextUnit => e.set_group_unit(group.unit.next(), cx),
            Self::CloseGroup(group, close) => e.close_group(group, close, cx),
            Self::CloseGroups(close) => e.close_groups(close, cx),
        }
    }
}

/// A column to sort and group by.
#[derive(Clone, Debug, PartialEq, Eq)]
struct By {
    id: ColumnId,
    /// What Windows calls a property. The name of a column of our own is looked up when it is shown: the palette makes
    /// its list in English too.
    name: Option<SharedString>,
    /// It says a time.
    dated: bool,
}

impl By {
    fn own(id: ColumnId) -> Self {
        let dated = matches!(
            id,
            ColumnId::Modified | ColumnId::Deleted | ColumnId::Created | ColumnId::Taken
        );
        Self { id, name: None, dated }
    }

    fn label(&self) -> SharedString {
        self.name
            .clone()
            .unwrap_or_else(|| i18n::translate(self.id.def().label))
    }
}

/// How a list is sorted and grouped now, and by what else it could be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arranged {
    sort: Sort,
    folders: Folders,
    group: Grouping,
    /// The columns the list shows, in their order.
    shown: Vec<By>,
    /// The others that say something here.
    others: Vec<By>,
}

impl Arranged {
    /// How `tab` is arranged. `None` where the app doesn't offer every column.
    #[must_use]
    pub fn of(tab: &Tab, cx: &App) -> Option<Self> {
        habits().all_columns.then(|| {
            let bin = tab.is_recycle_bin();
            let mut arranged = Self::new(tab.sort, tab.folders, tab.group, &tab.columns, bin, tab.entries());
            let facts = row_facts::try_shared(cx);
            for by in arranged.shown.iter_mut().chain(&mut arranged.others) {
                if let ColumnId::Property(prop) = by.id {
                    by.name = Some(row_facts::column_name(by.id, cx));
                    let known = facts.as_ref().and_then(|facts| facts.read(cx).known(prop));
                    by.dated = known.is_some_and(|known| known.time);
                }
            }
            arranged
        })
    }

    /// A list of `entries` with `columns`, in the Recycle Bin (`bin`) or outside it.
    #[must_use]
    pub fn new(
        sort: Sort,
        folders: Folders,
        group: Grouping,
        columns: &[ColumnId],
        bin: bool,
        entries: &[FileEntry],
    ) -> Self {
        let shown: Vec<By> = columns
            .iter()
            .filter(|id| belongs(**id, bin))
            .map(|id| By::own(*id))
            .collect();
        // Every item says the same of the cloud where none of them is in one.
        let says = |id: &ColumnId| *id != ColumnId::Sync || entries.iter().any(|e| cloud_state(e).is_some());
        let mut others: Vec<ColumnId> = offered(bin).into_iter().filter(says).collect();
        // What it goes by now is there to be ticked, whatever it is.
        let sorted = match sort.key {
            SortKey::Property(prop) => Some(ColumnId::Property(prop)),
            key => USUAL_ORDER
                .into_iter()
                .find(|id| belongs(*id, bin) && id.def().sort == key),
        };
        let grouped = match group.by {
            GroupBy::Column(id) => Some(id),
            _ => None,
        };
        for id in sorted.into_iter().chain(grouped) {
            if !others.contains(&id) {
                others.push(id);
            }
        }
        others.retain(|id| shown.iter().all(|by| by.id != *id));
        Self {
            sort,
            folders,
            group,
            shown,
            others: others.into_iter().map(By::own).collect(),
        }
    }

    /// The column that a sort by `key` is of.
    #[must_use]
    pub fn column_of(&self, key: SortKey) -> Option<ColumnId> {
        let all = self.shown.iter().chain(&self.others);
        all.map(|by| by.id).find(|id| id.def().sort == key)
    }

    /// Whether it is grouped by a date.
    fn dated(&self) -> bool {
        let mut all = self.shown.iter().chain(&self.others);
        self.group.by == GroupBy::Date
            || all.any(|by| by.dated && GroupBy::of(by.id).is_some_and(|group| group == self.group.by))
    }

    /// Whether the groups stand from the last to the first: dates do unless someone turned them.
    #[must_use]
    pub fn groups_descending(&self) -> bool {
        self.group.desc.unwrap_or_else(|| self.dated())
    }

    /// The rows of a menu for sorting. Choosing one runs what `run` makes of it.
    #[must_use]
    pub fn sort_rows(&self, run: fn(Arrange) -> Run) -> Vec<Node> {
        let Sort { key, desc } = self.sort;
        let sorts = |by: &By| {
            let sort = by.id.def().sort;
            Some(tick(by.label(), run(Arrange::Sort(sort)), key == sort))
        };
        let mut rows = vec![tick(
            t!("Name"),
            run(Arrange::Sort(SortKey::Name)),
            key == SortKey::Name,
        )];
        rows.extend(self.shown.iter().filter_map(sorts));
        rows.push(more(self.others.iter().map(sorts).collect()));
        rows.push(Node::Separator);
        rows.extend(directions(desc, Arrange::SortDescending, run));
        rows.push(Node::Separator);
        rows.extend(
            [
                (t!("Folders first"), Folders::First),
                (t!("Files first"), Folders::Last),
                (t!("Files and folders together"), Folders::Mixed),
            ]
            .map(|(label, folders)| tick(label, run(Arrange::Folders(folders)), self.folders == folders)),
        );
        rows
    }

    /// The rows of a menu for grouping, as [`sort_rows`](Self::sort_rows).
    #[must_use]
    pub fn group_rows(&self, run: fn(Arrange) -> Run) -> Vec<Node> {
        let row = |label: SharedString, by: GroupBy| tick(label, run(Arrange::Group(by)), self.group.by == by);
        let groups = |by: &By| GroupBy::of(by.id).map(|group| row(by.label(), group));
        let mut rows = vec![
            row(t!("Nothing"), GroupBy::None),
            row(t!("Name"), GroupBy::Name),
            row(t!("Kind"), GroupBy::Kind),
        ];
        rows.extend(self.shown.iter().filter_map(groups));
        rows.push(more(self.others.iter().map(groups).collect()));
        if self.dated() {
            rows.push(Node::Separator);
            rows.extend(
                [
                    (t!("Year"), DateUnit::Year),
                    (t!("Month"), DateUnit::Month),
                    (t!("Day"), DateUnit::Day),
                ]
                .map(|(label, unit)| tick(label, run(Arrange::Unit(unit)), self.group.unit == unit)),
            );
        }
        rows.push(Node::Separator);
        let off = self.group.by == GroupBy::None;
        rows.extend(
            directions(self.groups_descending(), Arrange::GroupsDescending, run).map(|row| match row {
                Node::Item(entry) => entry.disabled(off).node(),
                other => other,
            }),
        );
        rows
    }

    /// The palette's commands: the id, the words, the icon, and what each does. The last says that it is one of many
    /// and listed only once something is typed.
    #[must_use]
    pub fn commands(&self) -> Vec<(String, SharedString, IconName, Arrange, bool)> {
        use IconName as I;
        let by = self.shown.iter().map(|by| (by, false));
        let by: Vec<(&By, bool)> = by.chain(self.others.iter().map(|by| (by, true))).collect();
        let sort_by = |name: SharedString| t!("Sort by {name}", name = name);
        let group_by = |name: SharedString| t!("Group by {name}", name = name);
        let mut commands = vec![(
            "sort-name".to_string(),
            sort_by(t!("Name")),
            I::ArrowUpDown,
            Arrange::Sort(SortKey::Name),
            false,
        )];
        for (by, more) in &by {
            let run = Arrange::Sort(by.id.def().sort);
            commands.push((
                format!("sort-{}", by.id.as_str()),
                sort_by(by.label()),
                I::ArrowUpDown,
                run,
                *more,
            ));
        }
        for (id, label, icon, run) in [
            (
                "sort-ascending",
                t!("Sort ascending"),
                I::ArrowUp,
                Arrange::SortDescending(false),
            ),
            (
                "sort-descending",
                t!("Sort descending"),
                I::ArrowDown,
                Arrange::SortDescending(true),
            ),
            (
                "sort-turn",
                t!("Sort the other way round"),
                I::ArrowUpDown,
                Arrange::TurnSort,
            ),
            (
                "place-folders",
                t!("Sort folders first"),
                I::Folder,
                Arrange::Folders(Folders::First),
            ),
            (
                "place-files",
                t!("Sort files first"),
                I::File,
                Arrange::Folders(Folders::Last),
            ),
            (
                "place-mixed",
                t!("Sort files and folders together"),
                I::Files,
                Arrange::Folders(Folders::Mixed),
            ),
            (
                "group-none",
                t!("Group by: nothing (no headers in the list)"),
                I::ListTree,
                Arrange::Group(GroupBy::None),
            ),
            (
                "group-name",
                group_by(t!("Name")),
                I::ListTree,
                Arrange::Group(GroupBy::Name),
            ),
            (
                "group-kind",
                group_by(t!("Kind")),
                I::ListTree,
                Arrange::Group(GroupBy::Kind),
            ),
        ] {
            commands.push((id.to_string(), label, icon, run, false));
        }
        for (by, more) in &by {
            if let Some(group) = GroupBy::of(by.id) {
                commands.push((
                    format!("group-{}", by.id.as_str()),
                    group_by(by.label()),
                    I::ListTree,
                    Arrange::Group(group),
                    *more,
                ));
            }
        }
        commands.extend(self.group_commands());
        commands
    }

    /// The commands for the groups there are: their direction, and how long a stretch of time each is.
    fn group_commands(&self) -> Vec<(String, SharedString, IconName, Arrange, bool)> {
        use IconName as I;
        let grouped = self.group.by != GroupBy::None;
        let dated = self.dated();
        let all = [
            (
                grouped,
                "group-ascending",
                t!("Groups in ascending order"),
                I::ArrowUp,
                Arrange::GroupsDescending(false),
            ),
            (
                grouped,
                "group-descending",
                t!("Groups in descending order"),
                I::ArrowDown,
                Arrange::GroupsDescending(true),
            ),
            (
                grouped,
                "group-close-all",
                t!("Collapse all groups"),
                I::ChevronsDownUp,
                Arrange::CloseGroups(true),
            ),
            (
                grouped,
                "group-open-all",
                t!("Expand all groups"),
                I::ChevronsUpDown,
                Arrange::CloseGroups(false),
            ),
            (
                grouped,
                "group-turn",
                t!("Groups the other way round"),
                I::ArrowUpDown,
                Arrange::GroupsDescending(!self.groups_descending()),
            ),
            (
                dated,
                "group-unit-year",
                t!("Group dates by year"),
                I::Calendar,
                Arrange::Unit(DateUnit::Year),
            ),
            (
                dated,
                "group-unit-month",
                t!("Group dates by month"),
                I::Calendar,
                Arrange::Unit(DateUnit::Month),
            ),
            (
                dated,
                "group-unit-day",
                t!("Group dates by day"),
                I::Calendar,
                Arrange::Unit(DateUnit::Day),
            ),
            (
                dated,
                "group-unit-next",
                t!("Switch between groups by year, month and day"),
                I::Calendar,
                Arrange::NextUnit,
            ),
        ];
        all.into_iter()
            .filter(|(there, ..)| *there)
            .map(|(_, id, label, icon, run)| (id.to_string(), label, icon, run, false))
            .collect()
    }
}

/// The menu of the head of group `group`, which is `closed` or open.
#[must_use]
pub fn head_rows(group: usize, closed: bool) -> Vec<Node> {
    use IconName as I;
    let row = |label, icon, how| Entry::task(label, icon, Task::Arrange(how)).node();
    vec![
        if closed {
            row(t!("Expand group"), I::ChevronDown, Arrange::CloseGroup(group, false))
        } else {
            row(t!("Collapse group"), I::ChevronRight, Arrange::CloseGroup(group, true))
        },
        Node::Separator,
        row(t!("Collapse all groups"), I::ChevronsDownUp, Arrange::CloseGroups(true)),
        row(t!("Expand all groups"), I::ChevronsUpDown, Arrange::CloseGroups(false)),
    ]
}

/// A row that is ticked when `on`.
fn tick(label: SharedString, run: Run, on: bool) -> Node {
    let mut entry = Entry::new(label, IconName::Check, run).checked(on);
    entry.icon = None;
    entry.node()
}

/// The rows that would make the menu long, in one of their own.
fn more(rows: Vec<Option<Node>>) -> Node {
    Node::menu(t!("More"), IconName::Ellipsis, rows)
}

fn directions(desc: bool, make: fn(bool) -> Arrange, run: fn(Arrange) -> Run) -> [Node; 2] {
    [(t!("Ascending"), false), (t!("Descending"), true)].map(|(label, down)| tick(label, run(make(down)), desc == down))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::fake::file;
    use glint_model::habits::{Habits, set_habits};

    const UP: Sort = Sort {
        key: SortKey::Name,
        desc: false,
    };

    /// The labels of the rows and submenus, a submenu's rows behind its own, and "*" before what is ticked.
    fn read(nodes: &[Node]) -> Vec<String> {
        let mut all = Vec::new();
        for node in nodes {
            match node {
                Node::Item(entry) if entry.check == Some(true) => all.push(format!("*{}", entry.label)),
                Node::Item(entry) => all.push(entry.label.to_string()),
                Node::Menu { label, items, .. } => {
                    all.push(format!("{label}>"));
                    all.extend(read(items));
                }
                _ => {}
            }
        }
        all
    }

    fn of(sort: Sort, group: Grouping, columns: &[ColumnId], bin: bool, entries: &[FileEntry]) -> Arranged {
        Arranged::new(sort, Folders::First, group, columns, bin, entries)
    }

    fn ids(arranged: &Arranged) -> Vec<String> {
        arranged.commands().into_iter().map(|command| command.0).collect()
    }

    /// Runs `check` where an app offers every column.
    fn with_every_column(check: impl FnOnce()) {
        let _guard = crate::testing::lock();
        let before = habits();
        set_habits(Habits {
            all_columns: true,
            ..before
        });
        check();
        set_habits(before);
    }

    #[test]
    fn the_menus_have_the_columns_shown_first_and_tick_what_is_on() {
        with_every_column(|| {
            let sort = Sort {
                key: SortKey::Created,
                desc: true,
            };
            let group = Grouping {
                by: GroupBy::Date,
                unit: DateUnit::Month,
                desc: Some(false),
            };
            let arranged = of(sort, group, &[ColumnId::Size, ColumnId::Modified], false, &[]);
            let rows = read(&arranged.sort_rows(Run::pick));
            assert_eq!(rows[..5], ["Name", "Size", "Date modified", "More>", "*Date created"]);
            let ticked: Vec<&String> = rows.iter().filter(|row| row.starts_with('*')).collect();
            assert_eq!(ticked, ["*Date created", "*Descending", "*Folders first"]);
            let rows = read(&arranged.group_rows(Run::pick));
            assert_eq!(rows[..5], ["Nothing", "Name", "Kind", "Size", "*Date modified"]);
            let ticked: Vec<&String> = rows.iter().filter(|row| row.starts_with('*')).collect();
            assert_eq!(ticked, ["*Date modified", "*Month", "*Ascending"]);
            assert!(
                !rows.iter().any(|row| row == "Comment"),
                "nearly every item has one of its own"
            );
        });
    }

    #[test]
    fn the_date_units_are_for_groups_by_a_date() {
        with_every_column(|| {
            for (by, dated) in [
                (GroupBy::Date, true),
                (GroupBy::Column(ColumnId::Created), true),
                (GroupBy::Column(ColumnId::Taken), true),
                (GroupBy::Type, false),
                (GroupBy::None, false),
            ] {
                let arranged = of(UP, by.into(), &[ColumnId::Size], false, &[]);
                let menu = read(&arranged.group_rows(Run::pick)).contains(&"Month".to_string());
                let command = ids(&arranged).contains(&"group-unit-month".to_string());
                assert_eq!((menu, command), (dated, dated), "{by:?}");
                let ticked = read(&arranged.group_rows(Run::pick)).contains(&"*Descending".to_string());
                assert_eq!(ticked, dated, "the newest dates come first: {by:?}");
                let turns = ids(&arranged).contains(&"group-turn".to_string());
                assert_eq!(turns, by != GroupBy::None, "{by:?}");
            }
        });
    }

    #[test]
    fn the_bins_commands_show_in_the_bin_only() {
        with_every_column(|| {
            let has = |bin: bool| ids(&of(UP, GroupBy::None.into(), &[ColumnId::Size], bin, &[]));
            for id in ["sort-origin", "sort-deleted", "group-origin", "group-deleted"] {
                assert!(has(true).iter().any(|one| one == id), "{id} in the bin");
                assert!(!has(false).iter().any(|one| one == id), "{id} outside it");
            }
            assert!(has(false).iter().any(|one| one == "sort-modified"));
            assert!(!has(true).iter().any(|one| one == "sort-modified"));
        });
    }

    #[test]
    fn the_cloud_is_offered_where_it_says_something_or_is_shown() {
        with_every_column(|| {
            let plain = file("C:\\x", "a.txt", 1, 0);
            let mut synced = plain.clone();
            synced.attrs |= glint_model::entries::attr::CLOUD;
            let has = |columns: &[ColumnId], entry: &FileEntry| {
                let entries = std::slice::from_ref(entry);
                let ids = ids(&of(UP, GroupBy::None.into(), columns, false, entries));
                ["sort-sync", "group-sync"].map(|id| ids.iter().any(|one| one == id))
            };
            assert_eq!(has(&[], &plain), [false; 2]);
            assert_eq!(has(&[], &synced), [true; 2]);
            assert_eq!(has(&[ColumnId::Sync], &plain), [true; 2]);
        });
    }

    #[test]
    fn no_two_commands_have_one_id() {
        with_every_column(|| {
            for bin in [false, true] {
                let mut ids = ids(&of(UP, GroupBy::Date.into(), &offered(bin), bin, &[]));
                let count = ids.len();
                ids.sort();
                ids.dedup();
                assert_eq!(ids.len(), count);
            }
        });
    }
}
