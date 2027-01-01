//! What lies below the page "Security" (`Views/Properties/SecurityAdvancedPage.xaml`): the owner, and all that the
//! entries say, in a table. It works on the same entries as the page above, and they are saved with it.

use super::{Basic, Edited, SecurityPage, State, Waits, name_of, told};
use crate::check_box::check_box;
use crate::properties::parts::{self, card};
use crate::properties::reason;
use crate::sidebar::id_of;
use fg_properties::{AccountKind, Entry, Reach, Verdict, holds, mask};
use fg_theme::{FilesPalette, palette};
use glint_kit::kit::one_line;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_kit::theme::size;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::popover::Popover;
use std::io;

/// The columns that are as wide everywhere (`SecurityAdvancedViewModel.cs`).
const TYPE: Pixels = px(64.);
const INHERITED: Pixels = px(70.);
const ROW: Pixels = px(36.);
/// `ERROR_CANCELLED`: the user said no.
const DECLINED: i32 = 1223;

/// The rights that Windows tells apart: a word, the bit, and whether folders and files have them
/// (`SecurityAdvancedAccessControlItemFactory.cs`).
const SINGLE: [(&str, u32, bool, bool); 18] = [
    ("full", mask::FULL, true, true),
    ("traverse", 0x20, true, false),
    ("execute", 0x20, false, true),
    ("list", 0x1, true, false),
    ("read-data", 0x1, false, true),
    ("read-attributes", 0x80, true, true),
    ("read-extended", 0x8, true, true),
    ("create-files", 0x2, true, false),
    ("create-folders", 0x4, true, false),
    ("write-data", 0x2, false, true),
    ("append-data", 0x4, false, true),
    ("write-attributes", 0x100, true, true),
    ("write-extended", 0x10, true, true),
    ("delete-below", 0x40, true, false),
    ("delete", 0x1_0000, true, true),
    ("read-permissions", 0x2_0000, true, true),
    ("change-permissions", 0x4_0000, true, true),
    ("take-ownership", 0x8_0000, true, true),
];

/// What the single right `key` is called.
fn single_name(key: &str) -> SharedString {
    match key {
        "traverse" => t!("Traverse folder"),
        "execute" => t!("Execute files"),
        "list" => t!("List folder contents"),
        "read-data" => t!("Read data"),
        "read-attributes" => t!("Read attributes"),
        "read-extended" => t!("Read extended attributes"),
        "create-files" => t!("Create files"),
        "create-folders" => t!("Create folders"),
        "write-data" => t!("Write data"),
        "append-data" => t!("Append data"),
        "write-attributes" => t!("Write attributes"),
        "write-extended" => t!("Write extended attributes"),
        "delete-below" => t!("Delete subfolders and files"),
        "delete" => t!("Delete"),
        "read-permissions" => t!("Read permissions"),
        "change-permissions" => t!("Change permissions"),
        "take-ownership" => t!("Take ownership"),
        _ => t!("Full control"),
    }
}

/// What an entry of a folder can be for: folders in it, files in it, and only those.
const REACHES: [(bool, bool, bool); 7] = [
    (false, false, false),
    (true, true, false),
    (true, false, false),
    (false, true, false),
    (true, true, true),
    (true, false, true),
    (false, true, true),
];

/// What `reach` is called.
fn reach_name(reach: Reach) -> SharedString {
    match (reach.folders, reach.files, reach.only_below) {
        (true, true, false) => t!("This folder, subfolders and files"),
        (true, false, false) => t!("This folder and subfolders"),
        (false, true, false) => t!("This folder and files"),
        (true, true, true) => t!("Only subfolders and files"),
        (true, false, true) => t!("Only subfolders"),
        (false, true, true) => t!("Only files"),
        (false, false, _) => t!("Only this folder"),
    }
}

/// The highest right that `entry` of a folder, or of a file, has.
pub(crate) fn access_name(entry: &Entry, folder: bool) -> SharedString {
    Basic::of(folder)
        .find(|basic| basic.is_in(entry))
        .map_or_else(|| t!("Special"), name_of)
}

fn verdict_name(verdict: Verdict) -> SharedString {
    match verdict {
        Verdict::Allow => t!("Allow"),
        Verdict::Deny => t!("Deny"),
    }
}

impl SecurityPage {
    /// Has the user pick an account, which gets the item. An administrator may have to agree.
    fn change_owner(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.waits != Waits::No {
            return;
        }
        self.waits = Waits::Account;
        self.trouble = None;
        cx.notify();
        let picked = self.host.pick_account(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let picked = picked.await;
            let set = this.update_in(cx, |this, window, cx| {
                this.waits = Waits::No;
                cx.notify();
                match picked {
                    Ok(Some(owner)) => {
                        this.waits = Waits::Owner;
                        Some(this.host.set_owner(&this.item.path, &owner, window, cx))
                    }
                    Ok(None) => None,
                    Err(error) => {
                        this.trouble = Some(reason(&error));
                        None
                    }
                }
            });
            let Ok(Some(set)) = set else { return };
            let set = set.await;
            this.update(cx, |this, cx| {
                this.waits = Waits::No;
                this.owned(set, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// What comes of `set`, how giving the item to another went.
    fn owned(&mut self, set: io::Result<()>, cx: &mut Context<Self>) {
        match set {
            Ok(()) => self.read(cx),
            Err(error) if error.raw_os_error() == Some(DECLINED) => {}
            Err(error) => {
                let why = reason(&error);
                self.trouble = Some(t!("The owner couldn't be changed: {reason}", reason = why));
            }
        }
    }

    /// The card with the owner.
    fn owner(&self, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let known = self.edited().and_then(|edited| {
            let owner = edited.before.owner.as_ref()?;
            Some(edited.name_of(owner))
        });
        let (name, domain) = match known {
            _ if self.waits == Waits::Owner => (t!("Changing the owner…"), None),
            Some((name, domain, _)) => (name.into(), domain),
            None => (t!("The owner can't be shown."), None),
        };
        let said = match &domain {
            Some(domain) => format!("{name} {domain}"),
            None => name.to_string(),
        };
        let said = SharedString::from(format!("{}: {said}", t!("Owner")));
        card(p)
            .child(
                row_start()
                    .min_h(px(48.))
                    .px(px(16.))
                    .gap(px(12.))
                    .child(
                        div()
                            .flex_none()
                            .text_color(p.text_secondary)
                            .text_start()
                            .child(t!("Owner")),
                    )
                    .child(
                        row_start()
                            .id("fg-properties-owner")
                            .role(Role::Label)
                            .aria_label(said)
                            .test_support()
                            .flex_1()
                            .min_w_0()
                            .gap(px(4.))
                            .child(div().flex_none().max_w_full().truncate().child(name))
                            .children(
                                domain.map(|domain| {
                                    div().min_w_0().truncate().text_color(p.text_secondary).child(domain)
                                }),
                            ),
                    )
                    .child(
                        Button::new("fg-properties-owner-change")
                            .ghost()
                            .icon(IconName::Shield)
                            .label(t!("Change"))
                            .accessibility_label(t!("Change the owner"))
                            .disabled(self.waits != Waits::No)
                            .on_click(cx.listener(|this, _, window, cx| this.change_owner(window, cx))),
                    ),
            )
            .into_any_element()
    }

    /// Whether `entry` at `at` is for or against, which can be chosen where it is the item's own.
    fn type_cell(at: usize, entry: &Entry, may: bool, cx: &Context<Self>) -> AnyElement {
        let name = verdict_name(entry.verdict);
        if !may {
            return one_line(("fg-properties-type", at), name).into_any_element();
        }
        let (this, now) = (cx.weak_entity(), entry.verdict);
        Button::new(("fg-properties-type", at))
            .ghost()
            .xsmall()
            .label(name.clone())
            .accessibility_label(SharedString::from(format!("{}: {name}", t!("Type"))))
            .dropdown_menu(move |menu, _, _| {
                [Verdict::Allow, Verdict::Deny].into_iter().fold(menu, |menu, verdict| {
                    let this = this.clone();
                    menu.item(
                        PopupMenuItem::new(verdict_name(verdict))
                            .checked(verdict == now)
                            .on_click(move |_, _, cx| {
                                this.update(cx, |this, cx| this.edit(cx, |edited| edited.turn(at, verdict)))
                                    .ok();
                            }),
                    )
                })
            })
            .into_any_element()
    }

    /// What `entry` at `at` is for, which can be chosen where it is the item's own.
    fn reach_cell(at: usize, entry: &Entry, may: bool, cx: &Context<Self>) -> AnyElement {
        let name = reach_name(entry.reach);
        if !may {
            return one_line(("fg-properties-reach", at), name).into_any_element();
        }
        let (this, now) = (cx.weak_entity(), entry.reach);
        Button::new(("fg-properties-reach", at))
            .ghost()
            .xsmall()
            .max_w_full()
            .label(name.clone())
            .tooltip(name.clone())
            .accessibility_label(SharedString::from(format!("{}: {name}", t!("Applies to"))))
            .dropdown_menu(move |menu, _, _| {
                REACHES.into_iter().fold(menu, |menu, (folders, files, only_below)| {
                    let this = this.clone();
                    let reach = Reach {
                        folders,
                        files,
                        only_below,
                        one_level: now.one_level,
                    };
                    menu.item(
                        PopupMenuItem::new(reach_name(reach))
                            .checked(reach == now)
                            .on_click(move |_, _, cx| {
                                this.update(cx, |this, cx| this.edit(cx, |edited| edited.reach(at, reach)))
                                    .ok();
                            }),
                    )
                })
            })
            .into_any_element()
    }

    /// What `entry` at `at` gives or takes, with a box for each right.
    fn access_cell(&self, at: usize, entry: &Entry, cx: &Context<Self>) -> AnyElement {
        let name = access_name(entry, self.item.folder);
        let this = cx.entity();
        Popover::new(("fg-properties-access-boxes", at))
            .trigger(
                Button::new(("fg-properties-access", at))
                    .ghost()
                    .xsmall()
                    .max_w_full()
                    .label(name.clone())
                    .tooltip(name.clone())
                    .accessibility_label(SharedString::from(format!("{}: {name}", t!("Access")))),
            )
            .content(move |_, _, cx| Self::boxes(&this, at, cx))
            .into_any_element()
    }

    /// The boxes of the entry at `at`: the basic rights, or the single ones.
    fn boxes(this: &Entity<Self>, at: usize, cx: &App) -> AnyElement {
        let page = this.read(cx);
        let Some((edited, entry)) = page.edited().and_then(|edited| Some((edited, edited.entries.get(at)?))) else {
            return div().into_any_element();
        };
        let (may, folder) = (edited.may_edit(at), page.item.folder);
        let rights: Vec<AnyElement> = if page.single {
            SINGLE
                .into_iter()
                .filter(|(_, _, folders, files)| if folder { *folders } else { *files })
                .map(|(key, bit, ..)| {
                    let this = this.clone();
                    check_box(id_of("fg-properties-single", key))
                        .label(single_name(key))
                        .checked(holds(entry.mask, bit))
                        .disabled(!may)
                        .on_click(move |on, _, cx| {
                            this.update(cx, |this, cx| {
                                this.edit(cx, |edited| edited.press_single(at, bit, *on));
                            });
                        })
                        .into_any_element()
                })
                .collect()
        } else {
            Basic::of(folder)
                .map(|right| {
                    let this = this.clone();
                    check_box(id_of("fg-properties-basic", right.key()))
                        .label(name_of(right))
                        .checked(right.is_in(entry))
                        .disabled(!may)
                        .on_click(move |on, _, cx| {
                            this.update(cx, |this, cx| this.edit(cx, |edited| edited.press(at, right, *on)));
                        })
                        .into_any_element()
                })
                .collect()
        };
        let turned = this.clone();
        col()
            .gap(px(8.))
            .children(rights)
            .child(parts::divider(&palette(cx)))
            .child(
                Switch::new("fg-properties-single-rights")
                    .label(t!("Show advanced permissions"))
                    .checked(page.single)
                    .on_click(move |on, _, cx| {
                        turned.update(cx, |this, cx| {
                            this.single = *on;
                            cx.notify();
                        });
                    }),
            )
            .into_any_element()
    }

    /// A row of the table.
    fn table_row(&self, at: usize, entry: &Entry, edited: &Edited, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let folder = self.item.folder;
        let (chosen, may) = (edited.chosen == Some(at), edited.may_edit(at));
        let focus = self.rows.handle(at, edited.chosen);
        let (name, domain, kind) = edited.name_of(&entry.who);
        let whole = SharedString::from(match domain {
            Some(domain) => format!("{name} {domain}"),
            None => name.clone(),
        });
        let inherited = if entry.inherited { t!("Yes") } else { t!("No") };
        let mut said = vec![
            whole.clone(),
            verdict_name(entry.verdict),
            access_name(entry, folder),
            format!("{}: {inherited}", t!("Inherited")).into(),
        ];
        if folder {
            said.push(reach_name(entry.reach));
        }
        let sign = match kind {
            AccountKind::Group => IconName::Users,
            AccountKind::User | AccountKind::Unknown => IconName::User,
        };
        let (hover, ring) = (p.subtle_secondary, p.accent);
        let cell = || div().min_w_0().text_start();
        row_start()
            .id(("fg-properties-permission", at))
            .role(Role::Row)
            .aria_label(SharedString::from(said.join(", ")))
            .aria_selected(chosen)
            .on_key_down(cx.listener(move |this, event, window, cx| this.on_row_key(at, event, window, cx)))
            .test_support()
            .when_some(focus, |row, focus| row.track_focus(&focus))
            .min_h(ROW)
            .mx(px(4.))
            .px(px(8.))
            .gap(px(8.))
            .rounded(px(4.))
            .border_1()
            .border_color(transparent_black())
            .when(chosen, |row| row.bg(p.subtle_secondary))
            .hover(move |style| style.bg(hover))
            .focus_visible(move |style| style.border_color(ring))
            .child(icon(sign).size(px(16.)).flex_none())
            .child(cell().w(TYPE).flex_none().child(Self::type_cell(at, entry, may, cx)))
            .child(
                cell()
                    .id(("fg-properties-principal", at))
                    .flex_1()
                    .truncate()
                    .tooltip(move |window, cx| tooltip(whole.clone(), window, cx))
                    .child(name),
            )
            .child(cell().flex_1().child(self.access_cell(at, entry, cx)))
            .child(cell().w(INHERITED).flex_none().child(inherited))
            .when(folder, |row| {
                row.child(cell().flex_1().child(Self::reach_cell(at, entry, may, cx)))
            })
            .on_click(cx.listener(move |this, _, _, cx| this.choose(at, cx)))
            .into_any_element()
    }

    /// The card with the entries.
    fn table(&self, edited: &Edited, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let name = t!("Permissions");
        let entries = edited.entries.iter().enumerate();
        let rows: Vec<AnyElement> = entries
            .map(|(at, entry)| self.table_row(at, entry, edited, p, cx))
            .collect();
        let head = |said: SharedString| {
            div()
                .id(SharedString::from(format!("fg-properties-column-{said}")))
                .role(Role::ColumnHeader)
                .aria_label(said.clone())
                .min_w_0()
                .truncate()
                .text_start()
                .child(said)
        };
        let heads = row_start()
            .h(px(32.))
            .mx(px(5.))
            .px(px(8.))
            .gap(px(8.))
            .text_color(p.text_secondary)
            .child(div().w(px(16.)).flex_none())
            .child(head(t!("Type")).w(TYPE).flex_none())
            .child(head(t!("Principal")).flex_1())
            .child(head(t!("Access")).flex_1())
            .child(head(t!("Inherited")).w(INHERITED).flex_none())
            .when(self.item.folder, |row| row.child(head(t!("Applies to")).flex_1()));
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
            .map(|card| {
                if let Some(said) = Self::nobody(edited) {
                    return card.child(told("fg-properties-security-empty", said).p(px(16.)));
                }
                card.child(
                    col()
                        .id("fg-properties-permissions")
                        .role(Role::Table)
                        .aria_label(name)
                        .test_support()
                        .pb(px(8.))
                        .child(heads)
                        .children(rows),
                )
            })
            .into_any_element()
    }

    /// The card that says whether what the folders above give comes here, and changes it. A drive has none above.
    fn inheritance(&self, edited: &Edited, p: &FilesPalette, cx: &Context<Self>) -> Option<AnyElement> {
        if self.item.drive || self.item.path.parent().is_none() || edited.before.entries.is_none() {
            return None;
        }
        let name = t!("Inherit permissions from the folder above");
        let said = match (edited.before.protected, edited.protected) {
            (false, false) => t!("What is changed there changes here too."),
            (false, true) => {
                t!(
                    "The inherited entries become the item's own. Nobody's access to the item changes, but what is changed above doesn't come here any more."
                )
            }
            (true, true) => t!("The item has only its own entries."),
            (true, false) => t!("The entries of the folder above are added when you save. The item's own stay."),
        };
        let switch = Switch::new("fg-properties-inherit")
            .accessibility_label(name.clone())
            .checked(!edited.protected)
            .disabled(!edited.may_change())
            .on_click(cx.listener(|this, on: &bool, _, cx| {
                this.edit(cx, |edited| edited.inherit(*on));
                this.show_chosen();
            }));
        let card = card(p).child(
            row_start()
                .min_h(px(48.))
                .px(px(16.))
                .py(px(8.))
                .gap(px(12.))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(div().text_start().child(name))
                        .child(
                            told("fg-properties-inherit-note", said)
                                .text_size(size::XS)
                                .text_color(p.text_secondary),
                        ),
                )
                .child(switch),
        );
        Some(card.into_any_element())
    }

    /// The cards of this page.
    pub(super) fn advanced(&self, p: &FilesPalette, cx: &Context<Self>) -> Vec<AnyElement> {
        let mut cards: Vec<AnyElement> = self.in_trouble(p, cx).into_iter().collect();
        cards.push(self.owner(p, cx));
        match &self.state {
            State::Closed | State::Reading => {}
            State::Hidden => {
                let said = t!(
                    "You can't see the permissions of this item. If you become its owner, you can: click Change above."
                );
                cards.push(
                    card(p)
                        .p(px(16.))
                        .child(told("fg-properties-security-message", said))
                        .into_any_element(),
                );
            }
            State::Failed(why) => cards.push(
                card(p)
                    .p(px(16.))
                    .child(told("fg-properties-security-message", why.clone()))
                    .into_any_element(),
            ),
            State::Read(edited) => {
                cards.extend(Self::fixed(edited, p));
                cards.extend(self.inheritance(edited, p, cx));
                cards.push(self.table(edited, p, cx));
            }
        }
        cards
    }
}
