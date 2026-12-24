//! Choosing the buttons of the toolbar (Files' `ToolbarCustomizationDialog`): all commands on one side, to look through or
//! to search, and on the other those the toolbar has on an occasion, in their order. Nothing is kept before "Save".

use super::{GROUPS, group, name_of, toolbar};
use crate::choices;
use crate::commands;
use crate::sidebar::id_of;
use fg_import::{ALWAYS, MOST, OCCASIONS, Stands, ToolItem, Toolbar, first_toolbar};
use fg_theme::{FilesPalette, palette};
use glint_kit::i18n;
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_views::dialogs::{self, cancel_button, main_action};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};

const WIDTH: Pixels = px(760.);
/// How tall its two lists are.
const LISTS: Pixels = px(400.);
/// How wide the list of what the toolbar has is.
const HAS: Pixels = px(400.);
/// How tall a line of either is.
const LINE: Pixels = px(36.);

/// The dialog.
pub(crate) struct Customize {
    toolbar: Toolbar,
    /// Whose buttons are on the right.
    occasion: &'static str,
    search: Entity<InputState>,
    all_scroll: ScrollHandle,
    has_scroll: ScrollHandle,
    _typed: Subscription,
}

/// Opens it.
pub fn open(window: &mut Window, cx: &mut App) {
    open_with(window, cx);
}

pub(crate) fn open_with(window: &mut Window, cx: &mut App) -> Entity<Customize> {
    let toolbar = toolbar(cx).clone();
    let view = cx.new(|cx| {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Find a command")));
        let typed = cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        Customize {
            toolbar,
            occasion: ALWAYS,
            search,
            all_scroll: ScrollHandle::new(),
            has_scroll: ScrollHandle::new(),
            _typed: typed,
        }
    });
    dialogs::show(window, cx, t!("Customize toolbar"), WIDTH, view.clone());
    let search = view.read(cx).search.clone();
    search.update(cx, |search, cx| search.focus(window, cx));
    view
}

/// What there is to put into it: what it stands for, its picture and its name.
type Offer = (Stands, IconName, SharedString);

fn offers() -> Vec<Offer> {
    let line = (Stands::Line, IconName::SeparatorVertical, t!("Line between buttons"));
    let groups = GROUPS.iter().map(|group| {
        let name = t!("{name} (menu)", name = i18n::translate(group.what));
        (Stands::Group(group.name.to_owned()), group.sign, name)
    });
    let commands = commands::all().iter().map(|command| {
        let name = i18n::translate(command.what);
        (Stands::Command(command.code.to_owned()), command.sign, name)
    });
    [line].into_iter().chain(groups).chain(commands).collect()
}

/// The picture and the name of what stands in the toolbar. One that this version doesn't know has its own name.
fn of(stands: &Stands) -> (IconName, SharedString) {
    let known = match stands {
        Stands::Line => Some((IconName::SeparatorVertical, t!("Line between buttons"))),
        Stands::Command(code) => commands::of(code).map(|one| (one.sign, i18n::translate(one.what))),
        Stands::Group(name) => group(name).map(|one| (one.sign, t!("{name} (menu)", name = i18n::translate(one.what)))),
    };
    let own = match stands {
        Stands::Command(name) | Stands::Group(name) => name.clone(),
        Stands::Line => String::new(),
    };
    known.unwrap_or_else(|| (IconName::CircleQuestionMark, own.into()))
}

/// Two clicks can come before what the first one did is drawn.
fn swap(items: &mut [ToolItem], one: usize, other: usize) {
    if one.max(other) < items.len() {
        items.swap(one, other);
    }
}

impl Customize {
    /// The buttons of the occasion shown.
    fn has(&self) -> &[ToolItem] {
        self.toolbar.get(self.occasion).map(Vec::as_slice).unwrap_or_default()
    }

    fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Vec<ToolItem>)) {
        change(self.toolbar.entry(self.occasion.to_owned()).or_default());
        cx.notify();
    }

    fn add(&mut self, stands: Stands, cx: &mut Context<Self>) {
        // More aren't kept.
        self.change(cx, |items| {
            if items.len() < MOST {
                items.push(ToolItem::new(stands));
            }
        });
        self.has_scroll.scroll_to_bottom();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = std::mem::take(&mut self.toolbar);
        // Files' own are kept as nothing, so that a later version can have others.
        let chosen = (chosen != first_toolbar()).then_some(chosen);
        choices::change(cx, |choices| choices.toolbar_items = chosen);
        window.close_dialog(cx);
    }

    /// The button that says whose buttons are shown, with a menu of all occasions.
    fn occasions(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let this = cx.entity();
        let now = self.occasion;
        let name = name_of(now);
        Button::new("fg-toolbar-occasion")
            .outline()
            .accessibility_label(t!("Buttons for: {name}", name = name))
            .child(
                row_start()
                    .gap(px(8.))
                    .child(t!("Buttons for: {name}", name = name))
                    .child(icon(IconName::ChevronDown).size(px(12.))),
            )
            .dropdown_menu(move |mut menu, _, _| {
                for occasion in OCCASIONS {
                    let this = this.clone();
                    menu = menu.item(PopupMenuItem::new(name_of(occasion)).checked(occasion == now).on_click(
                        move |_, _, cx| {
                            this.update(cx, |this, cx| {
                                this.occasion = occasion;
                                cx.notify();
                            });
                        },
                    ));
                }
                menu
            })
    }

    /// What each occasion is.
    fn meaning(&self) -> SharedString {
        match self.occasion {
            ALWAYS => t!("These are in the toolbar all the time."),
            "RecycleBin" => t!("These come after the others in the Recycle Bin."),
            fg_import::OTHERWISE => t!("These come after the others when nothing special is selected."),
            _ => t!("These come after the others when such files are selected."),
        }
    }

    fn offer_line((stands, sign, name): Offer, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let key = match &stands {
            Stands::Line => "Separator",
            Stands::Command(name) | Stands::Group(name) => name,
        };
        let id = id_of("fg-toolbar-add", key);
        row_start()
            .h(LINE)
            .flex_none()
            .gap(px(12.))
            .pl(px(12.))
            .pr(px(4.))
            .child(icon(sign).size(px(16.)).flex_none().text_color(p.text_secondary))
            .child(div().flex_1().min_w_0().truncate().text_start().child(name.clone()))
            .child(
                Button::new(id)
                    .ghost()
                    .small()
                    .icon(IconName::Plus)
                    .accessibility_label(t!("Add {name}", name = name))
                    .tooltip(t!("Add"))
                    .on_click(cx.listener(move |this, _, _, cx| this.add(stands.clone(), cx))),
            )
            .into_any_element()
    }

    fn all_commands(&self, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let typed = self.search.read(cx).value().to_lowercase();
        let words: Vec<&str> = typed.split_whitespace().collect();
        let mut offers = offers();
        offers.retain(|(_, _, name)| {
            let name = name.to_lowercase();
            words.iter().all(|word| name.contains(word))
        });
        let nothing = offers.is_empty().then(|| {
            let says = t!("No command has “{words}” in it", words = typed.trim());
            div()
                .id("fg-toolbar-nothing")
                .role(Role::Status)
                .aria_label(says.clone())
                .test_support()
                .p(px(12.))
                .text_color(p.text_secondary)
                .child(says)
        });
        let lines = offers.into_iter().map(|offer| Self::offer_line(offer, p, cx));
        col()
            .flex_1()
            .min_w_0()
            .h_full()
            .gap(px(8.))
            .child(
                Input::new(&self.search)
                    .cleanable(true)
                    .prefix(icon(IconName::Search).size_4())
                    .aria_label(t!("Find a command")),
            )
            .child(
                Self::frame(p)
                    .child(
                        col()
                            .id("fg-toolbar-all")
                            .role(Role::List)
                            .aria_label(t!("All commands"))
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.all_scroll)
                            .children(lines)
                            .children(nothing),
                    )
                    .vertical_scrollbar(&self.all_scroll),
            )
            .into_any_element()
    }

    fn frame(p: &FilesPalette) -> Div {
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .rounded(px(4.))
            .border_1()
            .border_color(p.card_stroke)
    }

    fn has_line(&self, at: usize, item: &ToolItem, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let (sign, name) = of(&item.stands);
        let last = at + 1 == self.has().len();
        let button = |key: &'static str, sign: IconName, says: SharedString| {
            Button::new((key, at))
                .ghost()
                .xsmall()
                .icon(sign)
                .accessibility_label(says.clone())
                .tooltip(says)
        };
        let line = item.stands == Stands::Line;
        let picture = button(
            "fg-toolbar-icon",
            IconName::Image,
            t!("Show the picture of {name}", name = name),
        )
        .toggled(item.icon)
        .selected(item.icon)
        // One of the two has to be there.
        .disabled(item.icon && !item.label)
        .on_click(cx.listener(move |this, _, _, cx| {
            this.change(cx, |items| {
                if let Some(item) = items.get_mut(at) {
                    item.icon = !item.icon || !item.label;
                }
            });
        }));
        let text = button(
            "fg-toolbar-label",
            IconName::Type,
            t!("Show the name of {name}", name = name),
        )
        .toggled(item.label)
        .selected(item.label)
        .disabled(item.label && !item.icon)
        .on_click(cx.listener(move |this, _, _, cx| {
            this.change(cx, |items| {
                if let Some(item) = items.get_mut(at) {
                    item.label = !item.label || !item.icon;
                }
            });
        }));
        row_start()
            .id(("fg-toolbar-has", at))
            .role(Role::ListItem)
            .aria_label(name.clone())
            .test_support()
            .h(LINE)
            .flex_none()
            .gap(px(4.))
            .pl(px(12.))
            .pr(px(4.))
            .child(icon(sign).size(px(16.)).flex_none().text_color(p.text_secondary))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ml(px(8.))
                    .truncate()
                    .text_start()
                    .child(name.clone()),
            )
            .when(!line, |row| row.child(picture).child(text))
            .child(
                button("fg-toolbar-up", IconName::ChevronUp, t!("Move {name} up", name = name))
                    .disabled(at == 0)
                    .on_click(cx.listener(move |this, _, _, cx| this.change(cx, |items| swap(items, at - 1, at)))),
            )
            .child(
                button(
                    "fg-toolbar-down",
                    IconName::ChevronDown,
                    t!("Move {name} down", name = name),
                )
                .disabled(last)
                .on_click(cx.listener(move |this, _, _, cx| this.change(cx, |items| swap(items, at, at + 1)))),
            )
            .child(
                button("fg-toolbar-remove", IconName::X, t!("Remove {name}", name = name)).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.change(cx, |items| {
                            if at < items.len() {
                                items.remove(at);
                            }
                        });
                    },
                )),
            )
            .into_any_element()
    }

    fn has_commands(&self, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let lines: Vec<AnyElement> = self
            .has()
            .iter()
            .enumerate()
            .map(|(at, item)| self.has_line(at, item, p, cx))
            .collect();
        let nothing = lines.is_empty().then(|| {
            div()
                .p(px(12.))
                .text_color(p.text_secondary)
                .child(t!("Nothing yet. Add something from the list beside this."))
        });
        col()
            .w(HAS)
            .flex_none()
            .h_full()
            .gap(px(8.))
            .child(row_start().h(px(32.)).flex_none().child(self.occasions(cx)))
            .child(
                Self::frame(p)
                    .child(
                        col()
                            .id("fg-toolbar-items")
                            .role(Role::List)
                            .aria_label(t!("Buttons for: {name}", name = name_of(self.occasion)))
                            .aria_description(self.meaning())
                            .test_support()
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.has_scroll)
                            .children(lines)
                            .children(nothing),
                    )
                    .vertical_scrollbar(&self.has_scroll),
            )
            .into_any_element()
    }
}

impl Render for Customize {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        main_action(cx, true, Self::save);
        let p = palette(cx);
        col()
            .id("fg-customize-toolbar")
            .role(Role::Group)
            .aria_label(t!("Customize toolbar"))
            .test_support()
            .gap(px(16.))
            .text_size(theme::size::SM)
            .text_color(p.text)
            // The dialog layer is outside the window's tree, so the start-aligned text is set here too.
            .text_start()
            .child(
                row_start()
                    .items_start()
                    .h(LISTS)
                    .gap(px(16.))
                    .child(self.all_commands(&p, cx))
                    .child(self.has_commands(&p, cx)),
            )
            .child(div().text_color(p.text_secondary).child(self.meaning()))
            .child(
                row_start()
                    .gap(px(8.))
                    .child(
                        Button::new("fg-toolbar-first")
                            .label(t!("Restore defaults"))
                            .disabled(self.toolbar == first_toolbar())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toolbar = first_toolbar();
                                cx.notify();
                            })),
                    )
                    .child(div().flex_1())
                    .child(cancel_button("fg-toolbar-cancel"))
                    .child(
                        Button::new("fg-toolbar-save")
                            .primary()
                            .label(t!("Save"))
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
    }
}
