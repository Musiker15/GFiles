//! The page "Security" (`Views/Properties/SecurityPage.xaml`): who may do what with an item, and how that is changed.
//!
//! Nothing is written before the window is saved, and then after all other pages: who takes the right to write from
//! themselves can't change the name any more.

mod advanced;
mod edited;

#[cfg(test)]
pub(crate) use advanced::access_name;
pub(crate) use edited::{Basic, Edited};

use super::parts::{self, RowKey, Rows, card};
use super::{Asks, Failure, PageView, Saved, SharedHost, reason};
use crate::check_box::check_box;
use crate::sidebar::id_of;
use fg_properties::{AccountKind, Entry, RightsError, Verdict, account, rights, write_rights};
use fg_theme::{FilesPalette, palette};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_kit::theme::{self, size};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// The list of accounts is no higher (`SecurityPage.xaml:153`).
const LIST: Pixels = px(160.);
const ROW: Pixels = px(32.);
/// The columns of boxes.
const COLUMN: Rems = rems(5.);

enum State {
    /// It isn't read, or has to be again.
    Closed,
    Reading,
    /// This user may not see them.
    Hidden,
    /// Why they can't be read.
    Failed(SharedString),
    Read(Edited),
}

/// Whose rights they are.
#[derive(Clone)]
pub(super) struct Item {
    pub(super) path: PathBuf,
    pub(super) folder: bool,
    /// It is a whole drive.
    pub(super) drive: bool,
}

/// What the page waits for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Waits {
    No,
    /// The user, who picks an account in Windows' window.
    Account,
    /// Windows, which gives the item to another owner.
    Owner,
}

pub(super) struct SecurityPage {
    item: Item,
    state: State,
    /// How often they were read or written: what was read before is out of date.
    reads: usize,
    waits: Waits,
    /// What went wrong last.
    trouble: Option<SharedString>,
    /// The page below is shown.
    below: bool,
    /// The boxes there are those of the single rights.
    single: bool,
    /// Nobody else had changed them when saving began: what is another now was this window's own doing.
    only_ours: bool,
    scrolled: ScrollHandle,
    rows: Rows,
    host: SharedHost,
}

impl SecurityPage {
    pub(super) fn new(item: Item, host: SharedHost) -> Self {
        Self {
            item,
            state: State::Closed,
            reads: 0,
            waits: Waits::No,
            trouble: None,
            below: false,
            single: false,
            only_ours: false,
            scrolled: ScrollHandle::new(),
            rows: Rows::default(),
            host,
        }
    }

    /// The rights, once they are read.
    pub(crate) fn edited(&self) -> Option<&Edited> {
        match &self.state {
            State::Read(edited) => Some(edited),
            _ => None,
        }
    }

    pub(super) fn edit(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Edited)) {
        if let State::Read(edited) = &mut self.state {
            change(edited);
            self.trouble = None;
            cx.notify();
        }
    }

    /// Reads the rights. Where they were already, those stay until then, and what was changed stays too if nobody else
    /// has changed the list.
    fn read(&mut self, cx: &mut Context<Self>) {
        self.reads += 1;
        if !matches!(self.state, State::Read(_)) {
            self.state = State::Reading;
        }
        let (path, reads) = (self.item.path.clone(), self.reads);
        let read = cx.background_spawn(async move { rights(&path) });
        cx.spawn(async move |this, cx| {
            let read = read.await;
            this.update(cx, |this, cx| {
                if this.reads != reads {
                    return;
                }
                let changed = this.edited().is_some_and(Edited::is_changed);
                let mut kept = false;
                this.state = match read {
                    Ok(rights) => match std::mem::replace(&mut this.state, State::Reading) {
                        State::Read(mut edited) if changed && rights.has_the_list_of(&edited.before) => {
                            kept = true;
                            edited.before = rights;
                            State::Read(edited)
                        }
                        _ => State::Read(Edited::new(rights)),
                    },
                    Err(error) if error.kind() == ErrorKind::PermissionDenied => State::Hidden,
                    Err(error) => State::Failed(reason(&error)),
                };
                if changed && !kept {
                    this.trouble = Some(t!(
                        "The permissions have changed in the meantime, so what you had changed here is gone."
                    ));
                }
                this.name_accounts(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Finds out what the accounts are called, one after the other: another computer may be asked.
    fn name_accounts(&self, cx: &Context<Self>) {
        let unnamed = self.edited().map(Edited::unnamed).unwrap_or_default();
        let reads = self.reads;
        cx.spawn(async move |this, cx| {
            for who in unnamed {
                let found = cx.background_spawn(async move { account(&who) }).await;
                let wanted = this.update(cx, |this, cx| {
                    let State::Read(edited) = &mut this.state else {
                        return false;
                    };
                    if this.reads != reads {
                        return false;
                    }
                    edited.accounts.insert(found.sid.clone(), found);
                    cx.notify();
                    true
                });
                if !wanted.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    /// Has the user pick an account, which gets an entry.
    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.waits != Waits::No {
            return;
        }
        self.waits = Waits::Account;
        self.trouble = None;
        cx.notify();
        let picked = self.host.pick_account(window, cx);
        let folder = self.item.folder;
        cx.spawn(async move |this, cx| {
            let picked = picked.await;
            this.update(cx, |this, cx| {
                this.waits = Waits::No;
                match picked {
                    Ok(Some(who)) => {
                        this.edit(cx, |edited| edited.add(who, folder));
                        this.show_chosen();
                        this.name_accounts(cx);
                    }
                    Ok(None) => {}
                    Err(error) => this.trouble = Some(reason(&error)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn choose(&mut self, at: usize, cx: &mut Context<Self>) {
        self.edit(cx, |edited| {
            if at < edited.entries.len() {
                edited.chosen = Some(at);
            }
        });
        self.show_chosen();
    }

    /// Scrolls the list to the chosen entry.
    fn show_chosen(&self) {
        if let Some(at) = self.edited().and_then(|edited| edited.chosen) {
            self.scrolled.scroll_to_item(at);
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
            RowKey::Remove => self.edit(cx, Edited::remove),
        }
        self.rows
            .focus(self.edited().and_then(|edited| edited.chosen), window, cx);
    }

    /// Plus and minus over the list.
    fn add_and_remove(&self, edited: &Edited, cx: &Context<Self>) -> AnyElement {
        let may_remove = edited.chosen.is_some_and(|at| edited.may_remove(at));
        row_start()
            .gap(px(8.))
            .child(
                Button::new("fg-properties-security-add")
                    .ghost()
                    .icon(IconName::Plus)
                    .accessibility_label(t!("Add"))
                    .tooltip(t!("Add"))
                    .disabled(self.waits != Waits::No || !edited.may_change())
                    .on_click(cx.listener(|this, _, window, cx| this.pick(window, cx))),
            )
            .child(
                Button::new("fg-properties-security-remove")
                    .ghost()
                    .icon(IconName::Minus)
                    .accessibility_label(t!("Remove"))
                    .tooltip(t!("Remove"))
                    .disabled(!may_remove)
                    .on_click(cx.listener(|this, _, _, cx| this.edit(cx, Edited::remove))),
            )
            .into_any_element()
    }

    /// The entry at `at` in the list.
    fn row(&self, at: usize, entry: &Entry, edited: &Edited, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let (chosen, focus) = (edited.chosen == Some(at), self.rows.handle(at, edited.chosen));
        let (name, domain, kind) = edited.name_of(&entry.who);
        let mut marks = Vec::new();
        if entry.verdict == Verdict::Deny {
            marks.push(t!("Deny"));
        }
        if entry.inherited {
            marks.push(t!("Inherited"));
        }
        let mark = marks.join(", ");
        let said: Vec<String> = [Some(name.clone()), domain.clone(), Some(mark.clone())]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect();
        let sign = match kind {
            AccountKind::Group => IconName::Users,
            AccountKind::User | AccountKind::Unknown => IconName::User,
        };
        let (hover, ring) = (p.subtle_secondary, p.accent);
        row_start()
            .id(("fg-properties-security-entry", at))
            .role(Role::ListBoxOption)
            .aria_label(SharedString::from(said.join(", ")))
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
            .child(icon(sign).size(px(16.)).flex_none())
            .child(
                row_start()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.))
                    .child(div().flex_none().max_w_full().truncate().child(name))
                    .children(
                        domain.map(|domain| div().min_w_0().truncate().text_color(p.text_secondary).child(domain)),
                    ),
            )
            .child(div().flex_none().text_color(p.text_secondary).child(mark))
            .on_click(cx.listener(move |this, _, _, cx| this.choose(at, cx)))
            .into_any_element()
    }

    /// Whether it says that something went wrong.
    pub(super) fn has_trouble(&self) -> bool {
        self.trouble.is_some()
    }

    /// The card with the accounts.
    fn accounts(&self, edited: &Edited, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let name = t!("Group or user names");
        let rows = edited.entries.iter().enumerate();
        let rows: Vec<AnyElement> = rows.map(|(at, entry)| self.row(at, entry, edited, p, cx)).collect();
        card(p)
            .child(
                row_start()
                    .min_h(px(48.))
                    .px(px(16.))
                    .gap(px(8.))
                    .child(div().flex_1().min_w_0().text_start().child(name.clone()))
                    .child(self.add_and_remove(edited, cx)),
            )
            .child(parts::divider(p))
            .map(|card| match Self::nobody(edited) {
                Some(said) => card.child(told("fg-properties-security-empty", said).p(px(16.))),
                None => card.child(
                    col()
                        .id("fg-properties-security-entries")
                        .role(Role::ListBox)
                        .aria_label(name)
                        .test_support()
                        .max_h(LIST)
                        .py(px(4.))
                        .overflow_y_scroll()
                        .track_scroll(&self.scrolled)
                        .children(rows),
                ),
            })
            .into_any_element()
    }

    /// What there is to say where there are no entries.
    fn nobody(edited: &Edited) -> Option<SharedString> {
        edited.entries.is_empty().then(|| {
            if edited.before.entries.is_some() {
                t!(
                    "No groups or users have permission to access this item. However, the owner of this item can assign permissions."
                )
            } else {
                t!("There is no list of permissions, so everyone has full control.")
            }
        })
    }

    /// The box of `right` in the column of `verdict`.
    fn check(at: usize, entry: &Entry, right: Basic, verdict: Verdict, may: bool, cx: &Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        let (column, key) = match verdict {
            Verdict::Allow => (t!("Allow"), "allow"),
            Verdict::Deny => (t!("Deny"), "deny"),
        };
        let ours = entry.verdict == verdict;
        row()
            .w(COLUMN)
            .flex_none()
            .justify_center()
            .child(
                check_box(id_of("fg-properties-right", &format!("{}-{key}", right.key())))
                    .accessibility_label(SharedString::from(format!("{}, {column}", name_of(right))))
                    .checked(ours && right.is_in(entry))
                    .disabled(!ours || !may)
                    .on_click(move |on, _, cx| {
                        this.update(cx, |this, cx| this.edit(cx, |edited| edited.press(at, right, *on)))
                            .ok();
                    }),
            )
            .into_any_element()
    }

    /// The card with the rights of the chosen entry.
    fn rights(&self, edited: &Edited, p: &FilesPalette, cx: &Context<Self>) -> Option<AnyElement> {
        let (at, entry) = edited.chosen()?;
        let may = edited.may_edit(at);
        let title = t!("Permissions for {name}", name = edited.name_of(&entry.who).0);
        let head = |said: SharedString| div().w(COLUMN).flex_none().text_center().child(said);
        let lines = Basic::of(self.item.folder).map(|right| {
            row_start()
                .min_h(px(28.))
                .child(div().flex_1().min_w_0().text_start().child(name_of(right)))
                .child(Self::check(at, entry, right, Verdict::Allow, may, cx))
                .child(Self::check(at, entry, right, Verdict::Deny, may, cx))
        });
        let special = (entry.raw.is_some() || fg_properties::is_special(entry.mask)).then(|| {
            told(
                "fg-properties-security-special",
                t!("There are also special permissions that aren't shown here."),
            )
            .pt(px(8.))
            .text_size(size::XS)
            .text_color(p.text_secondary)
        });
        let card = card(p)
            .child(
                row_start().min_h(px(48.)).px(px(16.)).child(
                    div()
                        .id("fg-properties-security-title")
                        .role(Role::Heading)
                        .aria_label(title.clone())
                        .test_support()
                        .flex_1()
                        .min_w_0()
                        .text_start()
                        .truncate()
                        .child(title),
                ),
            )
            .child(parts::divider(p))
            .child(
                col()
                    .px(px(20.))
                    .py(px(12.))
                    .child(
                        row_start()
                            .min_h(px(28.))
                            .child(div().flex_1())
                            .child(head(t!("Allow")))
                            .child(head(t!("Deny"))),
                    )
                    .children(lines)
                    .children(special),
            );
        Some(card.into_any_element())
    }

    /// Why nothing can be changed.
    fn fixed(edited: &Edited, p: &FilesPalette) -> Option<AnyElement> {
        (!edited.before.may_change).then(|| {
            let said = t!(
                "You must be the owner of this item, or have permission to change permissions, to edit these entries."
            );
            card(p)
                .p(px(12.))
                .child(told("fg-properties-security-fixed", said))
                .into_any_element()
        })
    }

    /// What went wrong.
    fn in_trouble(&self, p: &FilesPalette, cx: &App) -> Option<AnyElement> {
        self.trouble.clone().map(|why| {
            card(p)
                .p(px(12.))
                .text_color(theme::tokens(cx).destructive)
                .child(told("fg-properties-security-trouble", why).role(Role::Alert))
                .into_any_element()
        })
    }

    /// The card that leads to the page below.
    fn way_down(p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let (hover, ring) = (p.control_secondary, p.accent);
        let sign = if glint_kit::i18n::is_rtl() {
            IconName::ChevronLeft
        } else {
            IconName::ChevronRight
        };
        card(p)
            .child(
                row_start()
                    .id("fg-properties-advanced")
                    .role(Role::Button)
                    .aria_label(t!("Advanced permissions"))
                    .tab_index(0)
                    .test_support()
                    .min_h(px(48.))
                    .px(px(16.))
                    .gap(px(8.))
                    .rounded(parts::RADIUS)
                    .border_1()
                    .border_color(transparent_black())
                    .hover(move |style| style.bg(hover))
                    .focus_visible(move |style| style.border_color(ring))
                    .child(div().flex_1().min_w_0().text_start().child(t!("Advanced permissions")))
                    .child(icon(sign).size(px(16.)).flex_none())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.below = true;
                        cx.notify();
                    })),
            )
            .into_any_element()
    }
}

/// `said` as text of its own.
fn told(
    id: &'static str,
    said: SharedString,
) -> impl IntoElement + ParentElement + Styled + StatefulInteractiveElement {
    div()
        .id(id)
        .role(Role::Label)
        .aria_label(said.clone())
        .test_support()
        .text_start()
        .child(said)
}

/// What `right` is called.
fn name_of(right: Basic) -> SharedString {
    match right {
        Basic::Full => t!("Full control"),
        Basic::Modify => t!("Modify"),
        Basic::ReadExecute => t!("Read and execute"),
        Basic::List => t!("List folder contents"),
        Basic::Read => t!("Read"),
        Basic::Write => t!("Write"),
    }
}

/// Whether `path` is `folder` or in it, as Windows compares names.
pub(super) fn is_in(path: &Path, folder: &Path) -> bool {
    let mut path = path.components();
    folder.components().all(|part| {
        path.next()
            .is_some_and(|of| of.as_os_str().eq_ignore_ascii_case(part.as_os_str()))
    })
}

/// What saving rights may come to that whoever changed them should know before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "each is a reason of its own to ask")]
pub(crate) struct Doubts {
    /// Something more is denied.
    pub(crate) denied: bool,
    /// Nobody is given anything any more.
    pub(crate) emptied: bool,
    /// The item's own entries give nobody anything any more, and the folders above may.
    pub(crate) relies: bool,
    /// What the folders above give comes to the item.
    pub(crate) let_in: bool,
    /// What denies and came from above goes before what the item itself allows.
    pub(crate) hardened: bool,
    /// They are those of a whole drive.
    pub(crate) drive: bool,
    /// They are those of something Windows needs.
    pub(crate) windows: bool,
    /// They were in an order that saving changes.
    pub(crate) sorted: bool,
}

/// What is asked before rights are saved, for the reasons there are. None where there is none.
pub(crate) fn doubts(doubts: Doubts) -> Option<SharedString> {
    let Doubts {
        denied,
        emptied,
        relies,
        let_in,
        hardened,
        drive,
        windows,
        sorted,
    } = doubts;
    let reasons = [
        (
            denied,
            t!("You deny something. That goes before everything that is allowed, also for the members of a group."),
        ),
        (
            emptied,
            t!("Nobody has any permission then. Only the owner can give some again."),
        ),
        (
            relies,
            t!("No entry of its own allows anything. Who has access then depends on the folder above alone."),
        ),
        (
            let_in,
            t!("The permissions of the folder above are added to the item's own. More people may get access."),
        ),
        (
            hardened,
            t!(
                "Something was denied in a folder above. As the item's own entry, that goes before everything that is allowed here."
            ),
        ),
        (
            drive,
            t!("The permissions apply to the whole drive and to what inherits them there."),
        ),
        (
            windows,
            t!("The item belongs to Windows, which may stop working with other permissions."),
        ),
        (
            sorted,
            t!(
                "The entries are in an unusual order. Saving puts them into the usual one, which may change who has access."
            ),
        ),
    ];
    let reasons: Vec<SharedString> = reasons
        .into_iter()
        .filter_map(|(is, said)| is.then_some(said))
        .collect();
    (!reasons.is_empty()).then(|| {
        let ask = t!("Do you want to save them?");
        format!("{}\n\n{ask}", reasons.join("\n\n")).into()
    })
}

impl PageView for SecurityPage {
    fn is_changed(&self, _: &App) -> bool {
        self.edited().is_some_and(Edited::is_changed)
    }

    /// Nothing yet: see [`protect`](Self::protect).
    fn save(&mut self, _: &mut Context<Self>) -> Task<Saved> {
        Task::ready(Ok(()))
    }

    fn before_saving(&mut self, cx: &mut Context<Self>) -> Task<()> {
        self.only_ours = false;
        let Some(edited) = self.edited().filter(|edited| edited.is_changed()) else {
            return Task::ready(());
        };
        let (path, before) = (self.item.path.clone(), edited.before.clone());
        let same = cx.background_spawn(async move { rights(&path).is_ok_and(|now| now.has_the_list_of(&before)) });
        cx.spawn(async move |this, cx| {
            let same = same.await;
            this.update(cx, |this, _| this.only_ours = same).ok();
        })
    }

    fn protect(&mut self, cx: &mut Context<Self>) -> Task<Saved> {
        let Some(edited) = self.edited().filter(|edited| edited.is_changed()) else {
            return Task::ready(Ok(()));
        };
        let (path, before, entries) = (self.item.path.clone(), edited.before.clone(), edited.entries.clone());
        let protected = edited.protected;
        let only_ours = std::mem::take(&mut self.only_ours);
        let written = cx.background_spawn(async move {
            // Windows may have written the list anew while the other pages were saved. What another program changed
            // meanwhile is told all the same.
            let now = rights(&path)?;
            let before = if only_ours && now.say_the_same_as(&before) {
                now
            } else {
                before
            };
            write_rights(&path, &before, &entries, protected)
        });
        cx.spawn(async move |this, cx| {
            let written = written.await;
            if !matches!(written, Err(RightsError::Windows(_))) {
                // Either way they are others now than those that were read.
                this.update(cx, |this, cx| {
                    this.reads += 1;
                    this.state = State::Closed;
                    cx.notify();
                })
                .ok();
            }
            let why = match written {
                Ok(()) => return Ok(()),
                Err(RightsError::Changed) => {
                    t!("The permissions have changed in the meantime. Check them and change them again.")
                }
                Err(RightsError::Ignored) => {
                    t!("Nothing has changed. This drive doesn't keep any permissions of its own.")
                }
                Err(RightsError::Windows(error)) => reason(&error),
            };
            Err(vec![Failure {
                what: t!("Permissions"),
                reason: why,
            }])
        })
    }

    fn question(&self, _: &App) -> Option<Asks> {
        let edited = self.edited().filter(|edited| edited.is_changed())?;
        let windows = std::env::var_os("SystemRoot").is_some_and(|root| is_in(&self.item.path, Path::new(&root)));
        let says = doubts(Doubts {
            denied: edited.denies_more(),
            emptied: edited.empties() && !edited.lets_in(),
            relies: edited.empties() && edited.lets_in(),
            let_in: edited.lets_in(),
            hardened: edited.hardens(),
            drive: self.item.drive,
            windows,
            sorted: edited.sorts(),
        })?;
        Some(Asks {
            about: t!("Security"),
            says,
        })
    }

    fn is_writing(&self) -> bool {
        self.waits == Waits::Owner
    }

    fn is_below(&self) -> bool {
        self.below
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        self.below = false;
        cx.notify();
    }

    fn written(&mut self, cx: &mut Context<Self>) {
        // What wasn't saved stays to be saved.
        if !self.is_changed(cx) && !matches!(self.state, State::Closed) {
            self.reads += 1;
            self.state = State::Closed;
            cx.notify();
        }
    }

    fn moved(&mut self, to: &[PathBuf], _: &mut Context<Self>) {
        if let [path] = to {
            self.item.path.clone_from(path);
        }
    }
}

impl Render for SecurityPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The page is only drawn while it is open.
        if matches!(self.state, State::Closed) {
            self.read(cx);
        }
        let count = self.edited().map_or(0, |edited| edited.entries.len());
        self.rows.fit(count, cx);
        let p = palette(cx);
        if self.below {
            let cards = self.advanced(&p, cx);
            return parts::page("fg-properties-advanced-page", t!("Advanced permissions"), cards);
        }
        let alone = |said: SharedString| {
            vec![
                card(&p)
                    .p(px(16.))
                    .child(told("fg-properties-security-message", said))
                    .into_any_element(),
            ]
        };
        let mut cards: Vec<AnyElement> = self.in_trouble(&p, cx).into_iter().collect();
        cards.extend(match &self.state {
            State::Closed | State::Reading => Vec::new(),
            State::Hidden => alone(t!(
                "You must have Read permissions to view the properties of this item."
            )),
            State::Failed(why) => alone(why.clone()),
            State::Read(edited) => {
                let mut cards: Vec<AnyElement> = Self::fixed(edited, &p).into_iter().collect();
                cards.push(self.accounts(edited, &p, cx));
                cards.extend(self.rights(edited, &p, cx));
                cards
            }
        });
        // Who may not see the rights may still become the owner there.
        if !matches!(self.state, State::Closed | State::Reading) {
            cards.push(Self::way_down(&p, cx));
        }
        parts::page("fg-properties-security", t!("Security"), cards)
    }
}
