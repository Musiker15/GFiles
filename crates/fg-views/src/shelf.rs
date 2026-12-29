//! Files' Shelf (`UserControls/Pane/ShelfPane.xaml`): a card at the end of the window that keeps files and folders of any
//! folder at hand. They stay where they are. What it holds is Glint's basket (`glint_explorer`'s `explorer/basket.rs`),
//! with what Glint can do with all of it at once.

use crate::drops;
use crate::sidebar::asks_for_menu;
use fg_theme::{FilesPalette, palette};
use glint_explorer::explorer::{self, ClipboardMode, Explorer};
use glint_explorer::platform::dragdrop::{self, Answer, DropPlace, Offer, Under, are_promised};
use glint_kit::art;
use glint_kit::kit::prelude::*;
use glint_kit::{i18n, t};
use glint_model::entries::{FileEntry, is_on_device};
use glint_model::file_types::kind_of;
use glint_model::format::format_count;
use glint_model::paths::{base_name, into_text, parent_path};
use glint_views::components::menus::{Entry, MenuEvent, MenuViewEvent, Node, OpenMenu, Opens};
use glint_views::components::wallpaper;
use gpui_kit::WindowControlArea;
use gpui_kit::component::tooltip::Tooltip;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// The card's width (`ShelfPane.xaml:42`).
pub const WIDTH: Pixels = px(240.);
/// A row (`ShelfPane.xaml:151`), and the air to the card's edge.
const ROW: Pixels = px(36.);
const ENDS: Pixels = px(4.);
/// A row's picture.
const SIGN: Pixels = px(16.);
const TEXT: Pixels = px(14.);
const RADIUS: Pixels = px(8.);
/// The pointer moving this far with the button down starts a drag.
const DRAG: f32 = 6.;

/// What the Shelf asks of its window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShelfEvent {
    /// A command of the menus is to be done.
    Menu(MenuEvent),
    /// These go to the Recycle Bin.
    Delete(Vec<PathBuf>),
    /// The files get the keyboard.
    ToFiles,
}

/// What a row of its menus asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Wish {
    Clipboard(ClipboardMode),
    Delete,
    /// The folder this is in is shown, with it selected.
    Show(String),
    TakeOut,
    All(MenuEvent),
}

/// Which items are selected: as in a list of files, by a press, Ctrl and Shift.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Chosen {
    paths: HashSet<String>,
    /// The item the keyboard is on, and the one Shift selects from.
    at: usize,
    from: usize,
}

impl Chosen {
    /// Item `to` of `all` was pressed, or the keyboard went there.
    fn go(&mut self, to: usize, all: &[String], modifiers: Modifiers) {
        let Some(last) = all.len().checked_sub(1) else { return };
        let to = to.min(last);
        self.at = to;
        if modifiers.shift {
            let from = self.from.min(last);
            self.paths = all[from.min(to)..=from.max(to)].iter().cloned().collect();
            return;
        }
        self.from = to;
        if !modifiers.control {
            self.paths.clear();
            self.paths.insert(all[to].clone());
        } else if !self.paths.remove(&all[to]) {
            self.paths.insert(all[to].clone());
        }
    }

    /// Lets go of what isn't there any more.
    fn keep(&mut self, all: &[String]) {
        let there: HashSet<&String> = all.iter().collect();
        self.paths.retain(|path| there.contains(path));
        let last = all.len().saturating_sub(1);
        (self.at, self.from) = (self.at.min(last), self.from.min(last));
    }
}

/// The Shelf of a window.
pub struct Shelf {
    explorer: Entity<Explorer>,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    /// What it holds, in the order it came.
    paths: Vec<String>,
    /// What is known of each: its name and kind, for the picture.
    entries: HashMap<String, FileEntry>,
    chosen: Chosen,
    /// Where the button went down on a row: past a few pixels it is a drag.
    press: Option<Point<Pixels>>,
    /// Files are held over it that it would take.
    over: bool,
    menu: Option<OpenMenu>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<ShelfEvent> for Shelf {}

impl Focusable for Shelf {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Shelf {
    /// The Shelf of the app's explorer (`explorer::init` must have run).
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer::explorer(cx);
        let subscriptions = [
            cx.observe(&explorer, |this: &mut Self, _, cx| this.follow(cx)),
            // Another program may have taken something away.
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.prune(cx);
                }
            }),
        ];
        let mut this = Self {
            explorer,
            focus: cx.focus_handle().tab_index(0).tab_stop(true),
            scroll: UniformListScrollHandle::new(),
            paths: Vec::new(),
            entries: HashMap::new(),
            chosen: Chosen::default(),
            press: None,
            over: false,
            menu: None,
            _subscriptions: subscriptions,
        };
        this.follow(cx);
        this.prune(cx);
        this
    }

    fn prune(&self, cx: &mut Context<Self>) {
        self.explorer.update(cx, Explorer::prune_basket).detach();
    }

    /// Takes in what it holds now, and reads what is new in the background.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let now = self.explorer.read(cx).basket();
        if *now == *self.paths {
            return;
        }
        self.paths = now.to_vec();
        self.chosen.keep(&self.paths);
        let there: HashSet<&String> = self.paths.iter().collect();
        self.entries.retain(|path, _| there.contains(path));
        let new: Vec<String> = self
            .paths
            .iter()
            .filter(|path| !self.entries.contains_key(*path))
            .cloned()
            .collect();
        cx.notify();
        if new.is_empty() {
            return;
        }
        let read = self.explorer.read(cx).basket_rows(new.clone());
        cx.spawn(async move |this, cx| {
            let entries = read.await;
            this.update(cx, |this, cx| {
                this.entries.extend(new.into_iter().zip(entries));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// What is selected, in its order here.
    fn selected(&self) -> Vec<String> {
        let chosen = |path: &&String| self.chosen.paths.contains(*path);
        self.paths.iter().filter(chosen).cloned().collect()
    }

    fn take_out(&mut self, cx: &mut Context<Self>) {
        let gone = self.selected();
        let gone = gone.iter().map(String::as_str);
        self.explorer.update(cx, |e, cx| e.take_from_basket(gone, cx));
        // The next one is selected then, as in a list of files.
        self.follow(cx);
        self.chosen.go(self.chosen.at, &self.paths, Modifiers::none());
    }

    fn to_clipboard(&self, mode: ClipboardMode, cx: &mut Context<Self>) {
        let paths = self.selected().into_iter().map(PathBuf::from).collect();
        self.explorer
            .update(cx, |e, cx| e.copy_to_clipboard(paths, mode, cx))
            .detach();
    }

    /// Shows the folder that `path` is in, with it selected.
    fn show(&self, path: &str, cx: &mut Context<Self>) {
        let path = Path::new(path);
        self.explorer.update(cx, |e, cx| e.reveal_in_app(path, cx)).detach();
        cx.emit(ShelfEvent::ToFiles);
    }

    /// Drags what is selected out: into a folder shown, another program, the desktop.
    fn drag_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.press = None;
        let paths: Vec<PathBuf> = self.selected().into_iter().map(PathBuf::from).collect();
        if paths.is_empty() {
            return;
        }
        let ended = glint_views::drops::start_drag(cx, paths, Offer::Any);
        window
            .spawn(cx, async move |cx| {
                let ended = ended.await;
                cx.update(|window, cx| {
                    // What was moved is no longer where the Shelf has it.
                    dragdrop::finish_drag(ended, window, cx, |cx| {
                        explorer::explorer(cx).update(cx, Explorer::prune_basket).detach();
                    });
                })
                .ok();
            })
            .detach();
    }

    /// Whether any of the dragged `files` isn't here yet. The Shelf keeps where a file is, so it can't have one that has yet
    /// to be made, nor one of the Recycle Bin, which is there only until it is restored.
    fn takes(&self, files: &[PathBuf]) -> bool {
        if are_promised(files) || glint_views::drops::are_recycled(files) {
            return false;
        }
        // A few are looked up. With a thousand of them some will be new, and what is here already isn't added twice.
        files.len() > 100
            || files.iter().any(|file| {
                let file = into_text(file.clone());
                !self.paths.contains(&file)
            })
    }

    fn over(&mut self, event: &DragMoveEvent<ExternalPaths>, cx: &mut Context<Self>) {
        let over = event.bounds.contains(&event.event.position) && self.takes(glint_views::drops::dragged(event));
        if over {
            let words = t!("Add to the Shelf").to_string();
            glint_views::drops::answer(
                cx,
                Answer::Accept(Under {
                    name: String::new(),
                    copy: words.clone(),
                    moves: words,
                    // They stay where they are.
                    place: DropPlace::Aside,
                }),
            );
        }
        if self.over != over {
            self.over = over;
            cx.notify();
        }
    }

    fn take(&mut self, files: &ExternalPaths, cx: &mut Context<Self>) {
        self.over = false;
        let files = files.paths().iter().cloned().map(into_text).collect();
        self.explorer.update(cx, |e, cx| e.add_to_basket(files, cx));
        cx.notify();
    }

    /// What can be done with all of it.
    fn rows_for_all(&self) -> Vec<Node> {
        let row = |label, sign, event| Entry::pick(label, sign, Wish::All(event));
        let file = |path: &String| {
            self.entries
                .get(path)
                .is_some_and(|entry| !entry.dir && !is_on_device(entry))
        };
        let on_device = self.entries.values().any(is_on_device);
        let pair = match self.paths.as_slice() {
            [left, right] if file(left) && file(right) => Some((left.clone(), right.clone())),
            _ => None,
        };
        let mut rows = vec![
            row(
                t!("Copy everything here"),
                IconName::ClipboardPaste,
                MenuEvent::BasketCopy,
            )
            .node(),
            row(t!("Move everything here"), IconName::FolderInput, MenuEvent::BasketMove).node(),
        ];
        // They need a path on a disk.
        if !on_device {
            rows.extend([
                row(t!("Compress everything"), IconName::Package, MenuEvent::BasketZip).node(),
                row(
                    t!("Rename everything together…"),
                    IconName::PenLine,
                    MenuEvent::BasketRename,
                )
                .node(),
            ]);
        }
        if let Some((left, right)) = pair {
            let compare = MenuEvent::Compare { left, right };
            rows.push(row(t!("Compare the two"), IconName::GitCompare, compare).node());
        }
        rows.push(Node::Separator);
        rows.push(row(t!("Clear the Shelf"), IconName::X, MenuEvent::BasketEmpty).node());
        rows
    }

    /// What can be done with what is selected (`ShelfPane.xaml.cs`, `ShelfItemsList_RightTapped`).
    fn rows_for_selected(&self) -> Vec<Node> {
        let chosen = self.selected();
        let row = |label, sign, wish| Entry::pick(label, sign, wish).node();
        let mut rows = vec![
            row(t!("Copy"), IconName::Copy, Wish::Clipboard(ClipboardMode::Copy)),
            row(t!("Cut"), IconName::Scissors, Wish::Clipboard(ClipboardMode::Cut)),
            row(t!("Delete"), IconName::Trash, Wish::Delete),
            Node::Separator,
        ];
        if let [one] = chosen.as_slice() {
            rows.push(row(
                t!("Open parent folder"),
                IconName::FolderOpen,
                Wish::Show(one.clone()),
            ));
        }
        rows.push(row(t!("Remove from the Shelf"), IconName::Minus, Wish::TakeOut));
        rows
    }

    fn open_menu(&mut self, all: bool, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.press = None;
        let rows = if all || self.chosen.paths.is_empty() {
            self.rows_for_all()
        } else {
            self.rows_for_selected()
        };
        if self.paths.is_empty() {
            return;
        }
        let menu = OpenMenu::open(rows, t!("Shelf"), at, Opens::Down, window, cx, Self::heard);
        self.menu = Some(menu);
        cx.notify();
    }

    fn heard(&mut self, event: MenuViewEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        cx.notify();
        let MenuViewEvent::Chose(run) = event else { return };
        match run.picked::<Wish>().cloned() {
            Some(Wish::Clipboard(mode)) => self.to_clipboard(mode, cx),
            Some(Wish::Delete) => {
                let paths = self.selected().into_iter().map(PathBuf::from).collect();
                cx.emit(ShelfEvent::Delete(paths));
            }
            Some(Wish::Show(path)) => self.show(&path, cx),
            Some(Wish::TakeOut) => self.take_out(cx),
            Some(Wish::All(event)) => cx.emit(ShelfEvent::Menu(event)),
            None => {}
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (key, modifiers) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        let last = self.paths.len().saturating_sub(1);
        let only_shift = !Modifiers {
            shift: false,
            ..modifiers
        }
        .modified();
        let to = match key {
            "up" => Some(self.chosen.at.saturating_sub(1)),
            // The first press on the way down selects the first one.
            "down" if self.chosen.paths.is_empty() => Some(0),
            "down" => Some(self.chosen.at + 1),
            "home" => Some(0),
            "end" => Some(last),
            _ => None,
        };
        if asks_for_menu(event) {
            let at = self.scroll.0.borrow().base_handle.bounds().center();
            self.open_menu(false, at, window, cx);
        } else if let Some(to) = to.filter(|_| only_shift) {
            self.chosen.go(to, &self.paths, modifiers);
            self.scroll.scroll_to_item(self.chosen.at, ScrollStrategy::Nearest);
        } else if modifiers == Modifiers::control() && matches!(key, "a" | "c" | "x") {
            match key {
                "a" => self.chosen.paths = self.paths.iter().cloned().collect(),
                "c" => self.to_clipboard(ClipboardMode::Copy, cx),
                _ => self.to_clipboard(ClipboardMode::Cut, cx),
            }
        } else if modifiers.modified() {
            return;
        } else {
            match key {
                // Only from here: the file stays.
                "delete" | "backspace" => self.take_out(cx),
                "enter" => {
                    if let [one] = self.selected().as_slice() {
                        self.show(one, cx);
                    }
                }
                "escape" if self.chosen.paths.is_empty() => cx.emit(ShelfEvent::ToFiles),
                "escape" => self.chosen.paths.clear(),
                _ => return,
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn row(&self, at: usize, path: &str, focused: bool, p: &FilesPalette, cx: &mut Context<Self>) -> AnyElement {
        let entry = self.entries.get(path);
        let name = entry.map_or_else(|| base_name(path).to_string(), |entry| entry.name.clone());
        let chosen = self.chosen.paths.contains(path);
        let sign = entry.map(|entry| art::kind(kind_of(entry), SIGN, cx));
        let (hover, fill) = (p.subtle_secondary, p.control);
        let tip: SharedString = path.to_string().into();
        let place = i18n::join(&[name.clone(), parent_path(path)], i18n::Separator::Dot);
        let shown = path.to_string();
        row_start()
            .id(("fg-shelf-item", at))
            .role(Role::ListBoxOption)
            .aria_label(SharedString::from(place))
            .aria_selected(chosen)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(self.paths.len())
            .test_support()
            .h(ROW)
            .w_full()
            .px(px(12.))
            .gap(px(8.))
            .rounded(px(4.))
            .text_size(TEXT)
            .text_color(p.text)
            .hover(move |style| style.bg(hover))
            .when(chosen, |row| row.bg(fill))
            .when(focused && at == self.chosen.at, |row| {
                row.border_1().border_color(p.accent).aria_active_descendant()
            })
            .window_control_area(WindowControlArea::DragOut)
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    // The list behind it would hear the next key otherwise, and Delete deletes there.
                    window.focus(&this.focus, cx);
                    window.prevent_default();
                    this.press = Some(event.position);
                    // One that is selected stays so with the others: they may be about to be dragged.
                    let there = this.paths.get(at).is_some_and(|path| this.chosen.paths.contains(path));
                    if !there || event.modifiers.modified() {
                        this.chosen.go(at, &this.paths, event.modifiers);
                        cx.notify();
                    }
                    cx.stop_propagation();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                    let there = this.paths.get(at).is_some_and(|path| this.chosen.paths.contains(path));
                    if !there {
                        this.chosen.go(at, &this.paths, Modifiers::none());
                    }
                    this.open_menu(false, event.position, window, cx);
                }),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.click_count() == 2 {
                    this.show(&shown, cx);
                } else if !event.modifiers().modified() {
                    this.chosen.go(at, &this.paths, Modifiers::none());
                    cx.notify();
                }
            }))
            .child(div().flex_none().size(SIGN).children(sign))
            .child(div().flex_1().min_w_0().truncate().child(isolate(name)))
            .into_any_element()
    }

    /// What is there to say with nothing in it.
    fn empty(p: &FilesPalette) -> Div {
        col()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .gap(px(16.))
            .px(px(16.))
            .child(icon(IconName::Inbox).size(px(40.)).text_color(p.text_tertiary))
            .child(
                div()
                    .text_size(px(12.))
                    .text_center()
                    .text_color(p.text_tertiary)
                    .child(t!("Drag files or folders here to use them across tabs")),
            )
    }

    /// The part that has the keyboard, and hears its keys: not the buttons under it.
    fn holder(&self, name: SharedString, cx: &Context<Self>) -> Stateful<Div> {
        div()
            .id("fg-shelf-list")
            .role(Role::ListBox)
            .aria_label(name)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
    }

    /// The list, under it what can be done with all of it.
    fn list(&self, name: SharedString, focused: bool, p: &FilesPalette, cx: &mut Context<Self>) -> [AnyElement; 2] {
        let count = self.paths.len();
        let rows = uniform_list(
            "fg-shelf-rows",
            count,
            cx.processor(move |this, range: Range<usize>, _, cx| {
                let p = palette(cx);
                range
                    .filter_map(|at| this.paths.get(at).cloned().map(|path| (at, path)))
                    .map(|(at, path)| this.row(at, &path, focused, &p, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        let list = self
            .holder(name, cx)
            .relative()
            .px(ENDS)
            .pt(ENDS)
            .child(rows)
            .vertical_scrollbar(&self.scroll);
        let place: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let drawn = place.clone();
        let more = Button::new("fg-shelf-more")
            .ghost()
            .label(t!("With everything…"))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_menu(true, place.get().origin, window, cx);
            }));
        let foot = col()
            .flex_none()
            .px(px(12.))
            .pb(px(8.))
            .gap(px(4.))
            .child(div().h(px(1.)).bg(p.divider))
            .child(
                row_start()
                    .justify_center()
                    .gap(px(4.))
                    .child(
                        Button::new("fg-shelf-clear")
                            .ghost()
                            .label(t!("Clear"))
                            .accessibility_label(t!("Clear the Shelf"))
                            .tooltip(t!("Clear the Shelf: the files stay where they are"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.explorer.update(cx, Explorer::empty_basket);
                            })),
                    )
                    .child(
                        div()
                            .relative()
                            .child(
                                canvas(move |bounds, _, _| drawn.set(bounds), |_, (), _, _| {})
                                    .absolute()
                                    .size_full(),
                            )
                            .child(more),
                    ),
            );
        [list.into_any_element(), foot.into_any_element()]
    }
}

impl Render for Shelf {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !cx.has_active_drag() {
            self.over = false;
        }
        let p = palette(cx);
        let focused = self.focus.is_focused(window);
        let count = self.paths.len();
        let name = if count == 0 {
            t!("Shelf, empty")
        } else {
            t!("Shelf ({n})", n = format_count(count))
        };
        let parts: Vec<AnyElement> = if count == 0 {
            vec![self.holder(name, cx).child(Self::empty(&p)).into_any_element()]
        } else {
            self.list(name, focused, &p, cx).into()
        };
        col()
            .id("fg-shelf")
            .role(Role::Group)
            .aria_label(t!("Shelf"))
            .test_support()
            .w(WIDTH)
            .h_full()
            .flex_none()
            .rounded(RADIUS)
            .border_1()
            .border_color(p.card_stroke)
            .relative()
            .bg(p.info_pane)
            .children(wallpaper::pane(cx))
            .overflow_hidden()
            .when(focused && count == 0, |card| card.border_color(p.accent))
            .map(|card| if self.over { drops::lit(card, p.accent) } else { card })
            .on_drag_move(cx.listener(|this, event, _, cx| this.over(event, cx)))
            .on_drop(cx.listener(|this, files: &ExternalPaths, _, cx| this.take(files, cx)))
            // A press beside the rows lets go of what is selected.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.focus, cx);
                    this.chosen.paths.clear();
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                let Some(from) = this.press else { return };
                let way = event.position - from;
                if event.pressed_button != Some(MouseButton::Left) {
                    this.press = None;
                } else if f32::from(way.x).hypot(f32::from(way.y)) >= DRAG {
                    this.drag_out(window, cx);
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.press = None))
            .child(
                col()
                    .flex_none()
                    .pt(px(12.))
                    .px(px(12.))
                    .gap(px(8.))
                    .child(
                        div()
                            .text_center()
                            .text_size(TEXT)
                            .text_color(p.text_tertiary)
                            .child(t!("Shelf")),
                    )
                    .child(div().h(px(1.)).bg(p.divider)),
            )
            .children(parts)
            .children(self.menu.as_ref().map(OpenMenu::layer))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_are_selected_as_in_a_list_of_files() {
        let all: Vec<String> = ["a", "b", "c", "d"].map(String::from).into();
        let mut chosen = Chosen::default();
        let mut now = |to, modifiers| {
            chosen.go(to, &all, modifiers);
            let mut paths: Vec<String> = chosen.paths.iter().cloned().collect();
            paths.sort();
            paths.concat()
        };
        assert_eq!(now(1, Modifiers::none()), "b");
        assert_eq!(now(3, Modifiers::shift()), "bcd");
        assert_eq!(now(0, Modifiers::shift()), "ab", "from where it began");
        assert_eq!(now(3, Modifiers::control()), "abd");
        assert_eq!(now(0, Modifiers::control()), "bd");
        assert_eq!(now(9, Modifiers::none()), "d", "there is nothing after the last");
        chosen.keep(&all[..1]);
        assert_eq!((chosen.paths.len(), chosen.at), (0, 0));
        Chosen::default().go(0, &[], Modifiers::none());
    }
}
