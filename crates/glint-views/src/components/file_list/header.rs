//! The list's header: a button per column that sorts by it, the edges that resize the columns, and the menu on a
//! right-click.

use super::sideways::Across;
use super::{FileList, FileListEvent, Frame, Line, Resize, Source, TabView, Track, layout};
use crate::actions;
use crate::components::arrange::{Arrange, Arranged};
use crate::components::menus::{Entry, MenuViewEvent, Node, OpenMenu, Opens, Run, visible_items};
use crate::components::row_facts::column_name;
use crate::kit::prelude::*;
use crate::theme::{self, Tokens};
use crate::{i18n, state, t};
use glint_model::columns::{ColumnId, FolderKind, offered, starts_descending};
use glint_model::entries::{Sort, SortKey, Then};
use glint_model::groups::{GROUP_BYS, GroupBy};
use glint_model::habits::habits;
use glint_model::num::nearest_f32;
use glint_model::store::{Column, ColumnWidths};
use std::path::Path;
use std::time::{Duration, Instant};

/// A press on the header that closed its menu is the same press as the click that would open it again.
const SAME_PRESS: Duration = Duration::from_millis(300);

/// The room between two columns, and at both ends of a row, in spacing units.
pub(super) const ROOM: f32 = 3.;

/// What the edge at the end of the last column is called, where the list scrolls sideways.
const LAST_EDGE: &str = "end";

/// The strip along a column's start edge that takes the drag (`w-2`), and how far it sits outside the column
/// (`-start-2.5`), in spacing units.
const EDGE_WIDTH: f32 = 2.;
const EDGE_OUTSET: f32 = 2.5;

impl FileList {
    /// The header row: the Name button, where each item is (in a list of items from many folders), and a
    /// button for each column, in the widths the rows use.
    pub(super) fn header_row(&self, frame: &Frame, view: &TabView, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let sort = (view.sort, view.then);
        let held = self.resizing.as_ref().map(|resize| resize.line);
        let mut cells: Vec<AnyElement> = Vec::new();
        // The column that ends where the next one starts, and what it is called.
        let mut before: Option<(ColumnId, SharedString)> = None;
        // The names' own edge doesn't go by with the columns.
        let mut names = None;
        for track in &frame.tracks {
            match *track {
                Track::Name => cells.push(
                    Self::sort_cell(SortKey::Name, &t!("Name"), sort, t, cx)
                        .flex_1()
                        .min_w_0()
                        .when_some(frame.across, |cell, across| across.named(cell))
                        .test_support()
                        .into_any_element(),
                ),
                Track::Where => cells.push(Self::where_head(view)),
                Track::Column { id, width } => {
                    let def = id.def();
                    // The Recycle Bin's date is when each was deleted; the Gallery's, when each was taken.
                    let label = if id == ColumnId::Modified && view.source.recycled() {
                        t!("Date deleted")
                    } else if id == ColumnId::Modified && view.source == Source::Gallery {
                        t!("Date")
                    } else {
                        column_name(id, cx)
                    };
                    let edge = if frame.across.is_some() {
                        Edge::at_the_end_of(id.as_str(), before.take())
                    } else {
                        let before = before.take().map(|(id, _)| id);
                        Edge::between(before, id, label.clone())
                    };
                    let edge = Self::column_edge(edge, held, t, cx).into_any_element();
                    let edge = match frame.across {
                        Some(across) if names.is_none() => {
                            names = Some(across.beside_the_names(edge));
                            None
                        }
                        _ => Some(edge),
                    };
                    cells.push(
                        Self::sort_cell(def.sort, &label, sort, t, cx)
                            .w(width)
                            .flex_none()
                            .when(def.end, Logical::pack_end)
                            .when(frame.habits.all_columns, |head| self.movable(head, id, cx))
                            // The press goes on to the header, whose menu it opens.
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, _: &MouseDownEvent, _, _| this.on_head = Some(id)),
                            )
                            .children(self.landing_line(frame, id, t))
                            .children(edge)
                            .test_support()
                            .into_any_element(),
                    );
                    before = Some((id, label));
                }
            }
        }
        if let Some(across) = frame.across {
            // The last column has an edge at its end too, or it could be no wider.
            let edge = Self::column_edge(Edge::at_the_end_of(LAST_EDGE, before), held, t, cx);
            cells = Self::heads_across(across, cells, edge, cx);
            cells.extend(names);
        }
        row_start()
            .id("file-list-header")
            .relative()
            .role(Role::Row)
            .aria_label(t!("Columns"))
            .aria_description(t!("Right-click for the columns to show and what to sort by"))
            .test_support()
            .h(rems(2.))
            .flex_none()
            .gap(space(ROOM))
            .px(space(ROOM))
            .border_b_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.muted_foreground)
            .children(cells)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.open_header_menu(event.position, window, cx);
                    if this.header_menu.is_some() {
                        // The list would take the keyboard from the menu, as it does on any press in it.
                        window.prevent_default();
                    }
                }),
            )
            .into_any_element()
    }

    /// The head over where each item is.
    fn where_head(view: &TabView) -> AnyElement {
        let label = if view.source.recycled() {
            t!("Deleted from")
        } else {
            t!("Folder")
        };
        let head = div()
            .id("file-list-where")
            .role(Role::ColumnHeader)
            .aria_label(label.clone());
        super::cells::where_track(head)
            .truncate()
            .child(label)
            .test_support()
            .into_any_element()
    }

    /// The heads of a list that scrolls sideways, of `cells`: the names' stays, and the others go by with their columns,
    /// `edge` after the last of them. The wheel does it over them too.
    fn heads_across(
        across: Across,
        mut cells: Vec<AnyElement>,
        edge: impl IntoElement,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let end = div().relative().flex_none().w(px(0.)).h_full().ms(-ROOM);
        cells.push(end.child(edge).into_any_element());
        let strip = across.strip("file-list-heads").children(cells.split_off(1));
        cells.push(across.window(strip).into_any_element());
        let list = cx.weak_entity();
        let wheel = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| Self::hears_sideways(list, hitbox.id, window),
        );
        cells.insert(0, wheel.absolute().size_full().into_any_element());
        cells
    }

    /// A header cell: a button that sorts by `key`, with the arrow when the list goes by it, and its place where that is by
    /// several.
    fn sort_cell(
        key: SortKey,
        label: &SharedString,
        (sort, then): (Sort, Then),
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let place = then.place_of(sort, key);
        let active = place.is_some();
        let arrow = if place.is_some_and(|(_, sort)| sort.desc) {
            IconName::ChevronDown
        } else {
            IconName::ChevronUp
        };
        let number = place.filter(|_| !then.is_empty()).map(|(at, _)| at);
        let what = t!("Sort by {name}", name = label.to_lowercase());
        let says = match number {
            Some(at) => format!("{what}, {}", t!("level {number}", number = at)).into(),
            None => what.clone(),
        };
        row_start()
            .id(SharedString::from(format!("file-list-sort-{key:?}")))
            .role(Role::Button)
            .aria_label(label.clone())
            .aria_description(says)
            .relative()
            .h_full()
            .gap(space(1.))
            .cursor_pointer()
            .hover(|style| style.text_color(t.foreground))
            .when(active, |this| this.text_color(t.foreground))
            .tooltip({
                let tip: SharedString = format!("{what}\n{}", t!("Shift+click: sort by it as well")).into();
                move |window, cx| tooltip(tip.clone(), window, cx)
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                this.sort_by(key, event.modifiers().shift, cx);
            }))
            .child(div().min_w_0().truncate().child(isolate(label.clone())))
            .when(active, |this| this.child(icon(arrow).size(rems(0.875)).flex_none()))
            .children(number.map(|at| div().flex_none().child(SharedString::from(at.to_string()))))
    }

    /// An `edge`, dragged to change the widths of the columns at its line ([`Line`]). A double-click gives them their usual
    /// widths back. It is lit under the pointer and while it is the one that is `held`, when the pointer may be elsewhere.
    fn column_edge(edge: Edge, held: Option<Line>, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let Edge {
            id,
            line,
            beside,
            label,
        } = edge;
        let held = held == Some(line);
        // The names' own goes back to what it was.
        let fits = habits().all_columns && !beside.is_empty();
        let hint = move || {
            if fits {
                t!("double-click: as wide as what is in it")
            } else {
                t!("double-click: as it was")
            }
        };
        let lit = t.primary.opacity(0.4);
        let edge = div()
            .id(SharedString::from(format!("file-list-edge-{id}")))
            .role(Role::Splitter)
            .aria_orientation(Orientation::Vertical)
            .aria_label(t!("{name} column width", name = label))
            .aria_description(hint())
            .tooltip(move |window, cx| tooltip(hint(), window, cx))
            .absolute()
            .top_0()
            .h_full()
            .w(space(EDGE_WIDTH))
            .cursor_col_resize()
            .when(held, |edge| edge.bg(lit))
            .hover(|style| style.bg(lit));
        // The last one is at the end of its column, where nothing is beside it.
        let outset = if id == LAST_EDGE { EDGE_WIDTH } else { EDGE_OUTSET };
        let edge = if i18n::is_rtl() {
            edge.right(space(-outset))
        } else {
            edge.left(space(-outset))
        };
        edge.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                // Not a click on the button it sits on: that would sort.
                cx.stop_propagation();
                if event.click_count >= 2 && fits {
                    this.fit_columns(Some(&beside), window, cx);
                    return;
                }
                if event.click_count >= 2 {
                    state::update(cx, |settings| {
                        for id in &beside {
                            settings.columns.set(id.def().width, None);
                        }
                        if line == Line::After(None) {
                            settings.columns.name = None;
                        }
                    });
                    return;
                }
                this.start_resize(line, event.position.x, window, cx);
            }),
        )
        .test_support()
    }

    /// A press on the edge `line`: the drag starts from the widths now of the columns beside it.
    fn start_resize(&mut self, line: Line, x: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        let width = |column| f32::from(self.column_width(column, window, cx));
        let (before, after) = line.columns();
        let before = if line == Line::After(None) {
            // As wide as it is: a narrow pane has less for it than it asks for.
            self.frame.across.map(|across| f32::from(across.name))
        } else {
            before.map(width)
        };
        self.resizing = Some(Resize {
            line,
            from: x,
            start: (before, after.map(width)),
            now: None,
        });
        cx.notify();
    }

    /// The least that the names' column takes where the list scrolls sideways: being dragged, else as dragged before, else
    /// the room it keeps in any list.
    pub(super) fn name_width(&self, window: &Window, cx: &App) -> Pixels {
        let dragged = self
            .resizing
            .as_ref()
            .filter(|resize| resize.line == Line::After(None))
            .and_then(|resize| resize.now?.0);
        let saved = || state::settings(cx).columns.name.map(nearest_f32);
        match dragged.or_else(saved) {
            Some(width) => px(layout::clamp_name(width)),
            None => rems(layout::NAME_ROOM).to_pixels(window.rem_size()),
        }
    }

    /// A column's width now: being dragged, else as dragged before, else the usual one.
    pub(super) fn column_width(&self, name: Column, window: &Window, cx: &App) -> Pixels {
        if let Some(resize) = &self.resizing
            && let Some((before, after)) = resize.now
        {
            let columns = resize.line.columns();
            if let Some(after) = after.filter(|_| columns.1 == Some(name)) {
                return px(after);
            }
            if let Some(before) = before.filter(|_| columns.0 == Some(name)) {
                return px(before);
            }
        }
        if let Some(width) = self.fitted.width(name) {
            return px(width);
        }
        match state::settings(cx).columns.get(name) {
            Some(width) => px(nearest_f32(width)),
            None => self.usual_width(name, window, cx),
        }
    }

    /// A column's width while nobody has dragged it.
    fn usual_width(&self, name: Column, window: &Window, cx: &App) -> Pixels {
        let facts = self.facts.read(cx);
        let known = match name {
            Column::Property(id) => facts.known(id).map(|known| known.width),
            _ => None,
        };
        // What Windows says is for a text of the usual size.
        match known {
            Some(width) => px(layout::clamp_width(width * f32::from(window.rem_size()) / 16.)),
            None => rems(layout::default_rems(name)).to_pixels(window.rem_size()),
        }
    }

    /// The pointer moved while an edge is held: the edge follows it, the columns beside it kept between the limits.
    pub(super) fn drag_resize(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let Some(resize) = self.resizing.as_mut() else { return };
        // Dragged towards the start edge (left in English) the column widens, away from it the column narrows.
        let travelled = if i18n::is_rtl() {
            x - resize.from
        } else {
            resize.from - x
        };
        let travelled = f32::from(travelled);
        resize.now = Some(match (resize.line, resize.start) {
            (Line::After(None), (Some(name), _)) => (Some(layout::clamp_name(name - travelled)), None),
            (_, (Some(before), None)) => (Some(layout::clamp_width(before - travelled)), None),
            (_, (before, Some(after))) => {
                let (before, after) = layout::drag_line(before, after, travelled);
                (before, Some(after))
            }
            (_, (None, None)) => return,
        });
        cx.notify();
    }

    /// The edge is let go: the widths are kept, with the other settings.
    pub(super) fn end_resize(&mut self, cx: &mut Context<Self>) {
        let Some(resize) = self.resizing.take() else { return };
        if let Some((before, after)) = resize.now {
            let columns = resize.line.columns();
            let dragged = [(columns.0, before), (columns.1, after)];
            let dragged = dragged.into_iter().filter_map(|(column, width)| Some((column?, width)));
            for (column, _) in dragged.clone() {
                self.fitted.dragged(column);
            }
            state::update(cx, |settings| {
                for (column, width) in dragged {
                    settings.columns.set(column, width.map(f64::from));
                }
                if resize.line == Line::After(None) {
                    settings.columns.name = before.map(f64::from);
                }
            });
        }
        cx.notify();
    }

    /// A click on a header button: the first click sorts by it (the biggest, longest or newest first where that is what
    /// is wanted), the next turns the order round. With Shift (`also`) the sorts there are stay ([`Then::pressed`]).
    pub(super) fn sort_by(&mut self, key: SortKey, also: bool, cx: &mut Context<Self>) {
        let pane = self.pane;
        let Some((current, then)) = self.explorer.read(cx).pane_tab(pane).map(|tab| (tab.sort, tab.then)) else {
            return;
        };
        let (next, then) = if also {
            then.pressed(current, key)
        } else {
            let desc = if current.key == key {
                !current.desc
            } else {
                starts_descending(key)
            };
            (Sort { key, desc }, Then::default())
        };
        self.explorer.update(cx, |explorer, cx| {
            // Sorting acts on the pane the keyboard is in: a click on this header makes it that pane.
            explorer.focus_pane(pane, cx);
            explorer.set_sorts(next, then, cx);
        });
    }

    /// What the header's menu is made of, taken now so the menu can be built later. `on` is the column whose head it is
    /// opened on.
    fn header_menu_data(&self, view: &TabView, on: Option<ColumnId>, cx: &App) -> HeaderMenu {
        // The properties shown can be taken out here. The others are for the dialog with all of them.
        let shown = self.shown_columns(view, cx).into_iter();
        let mut props: Vec<ColumnId> = shown.filter(|id| matches!(id, ColumnId::Property(_))).collect();
        // The app's own are few, and what makes this folder special.
        if habits().all_columns && view.find.is_none() {
            let own = glint_core::props::own_in(Path::new(&view.scope)).into_iter();
            let new: Vec<ColumnId> = own.map(ColumnId::Property).filter(|id| !props.contains(id)).collect();
            props.extend(new);
        }
        let offered = offered(view.source.recycled()).into_iter().chain(props);
        HeaderMenu {
            offered: offered.map(|id| (id, column_name(id, cx))).collect(),
            arranged: self
                .explorer
                .read(cx)
                .pane_tab(self.pane)
                .and_then(|tab| Arranged::of(tab, cx)),
            moves: on
                .filter(|_| habits().all_columns)
                .map(|id| (column_name(id, cx), self.moves_of(id, &view.columns))),
            columns: view.columns.clone(),
            sort: view.sort,
            group: view.group,
            // A search's or the Recycle Bin's columns are fixed; so is Group by in the grid.
            fixed: !habits().all_columns && (view.find.is_some() || view.source.recycled()),
            like_others: view.own_view.then(|| like_others(view.kind)),
        }
    }

    /// A right-click on the header: its menu opens at the pointer, taking the keyboard.
    pub(super) fn open_header_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let on = self.on_head.take();
        // The press that closed this menu is this click's own: it closes the menu, not opens it again.
        if self
            .header_dismissed
            .take()
            .is_some_and(|when| when.elapsed() < SAME_PRESS)
        {
            return;
        }
        let Some(view) = self.read_tab(cx) else { return };
        self.close_header_menu(cx);
        let data = self.header_menu_data(&view, on, cx);
        let nodes = visible_items(data.nodes());
        // The menu gives the keyboard back to what had it.
        self.focus.focus(window, cx);
        let menu = OpenMenu::open(nodes, t!("Columns"), at, Opens::Down, window, cx, Self::on_header_menu);
        self.header_menu = Some(HeaderOpen { menu, data });
        cx.notify();
    }

    /// Closes the header's menu without choosing anything.
    pub(super) fn close_header_menu(&mut self, cx: &mut Context<Self>) {
        if self.header_menu.take().is_some() {
            cx.notify();
        }
    }

    fn on_header_menu(&mut self, event: MenuViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.header_menu.take() else { return };
        cx.notify();
        match event {
            MenuViewEvent::Chose(run) => {
                if let Some(&pick) = run.picked::<HeaderPick>() {
                    self.header_pick(pick, &open.data, window, cx);
                }
            }
            MenuViewEvent::Dismissed => {
                // A press on the header closed the menu: that press's right-click is not to open it again.
                let area = self.area.get();
                let at = window.mouse_position();
                let height = rems(2.).to_pixels(window.rem_size());
                let on_header =
                    at.x >= area.left() && at.x <= area.right() && at.y < area.top() && at.y >= area.top() - height;
                if on_header {
                    self.header_dismissed = Some(Instant::now());
                }
            }
        }
    }

    /// Does what a chosen row of the header's menu says.
    fn header_pick(&mut self, pick: HeaderPick, data: &HeaderMenu, window: &mut Window, cx: &mut Context<Self>) {
        match pick {
            HeaderPick::MoreColumns => window.dispatch_action(Box::new(actions::ChooseColumns), cx),
            HeaderPick::FitColumns => self.fit_columns(None, window, cx),
            HeaderPick::UsualWidths => {
                self.fitted.forget();
                state::update(cx, |settings| settings.columns = ColumnWidths::default());
            }
            HeaderPick::Column(id) => {
                let next = if data.columns.contains(&id) {
                    data.columns.iter().copied().filter(|&c| c != id).collect()
                } else {
                    data.with_column(id)
                };
                cx.emit(FileListEvent::SetColumns { columns: next });
            }
            HeaderPick::Move { id, before } => self.put_column(id, before, cx),
            HeaderPick::LikeOthers => cx.emit(FileListEvent::ResetFolderView),
            HeaderPick::Group(by) => {
                let pane = self.pane;
                self.explorer.update(cx, |explorer, cx| {
                    // As a sort does: it acts on the pane the keyboard is in.
                    explorer.focus_pane(pane, cx);
                    explorer.set_group(by, cx);
                });
            }
            // As a click on the column does.
            HeaderPick::Arrange(Arrange::Sort(key)) => {
                let column = data.arranged.as_ref().and_then(|arranged| arranged.column_of(key));
                self.header_pick(HeaderPick::Sort { key, column }, data, window, cx);
            }
            HeaderPick::Arrange(how) => {
                let pane = self.pane;
                self.explorer.update(cx, |explorer, cx| {
                    explorer.focus_pane(pane, cx);
                    how.run(explorer, cx);
                });
            }
            HeaderPick::Sort { key, column } => {
                if data.sort.key != key {
                    self.sort_by(key, false, cx);
                }
                // Sorted by a column that isn't shown: it shows.
                if let Some(id) = column.filter(|id| !data.fixed && !data.columns.contains(id)) {
                    cx.emit(FileListEvent::SetColumns {
                        columns: data.with_column(id),
                    });
                }
            }
        }
    }

    /// The header's menu, drawn in a layer over the window at the pointer, outside the list's flow.
    pub(super) fn header_menu_layer(&self) -> Option<AnyElement> {
        let open = self.header_menu.as_ref()?;
        Some(open.menu.layer().into_any_element())
    }

    /// The header's menu, for tests.
    #[cfg(test)]
    pub(super) fn header_menu_view(&self) -> Option<&Entity<crate::components::menus::MenuView>> {
        self.header_menu.as_ref().map(|open| open.menu.view())
    }
}

/// What is dragged to change columns' widths.
struct Edge {
    /// What its element is called after.
    id: SharedString,
    line: Line,
    /// The columns whose widths it changes. None for the names.
    beside: Vec<ColumnId>,
    /// What the column is called that it is about.
    label: SharedString,
}

impl Edge {
    /// The one between `before`, or the names, and `after`, called `label`.
    fn between(before: Option<ColumnId>, after: ColumnId, label: SharedString) -> Self {
        Self {
            id: after.as_str().into(),
            line: Line::Between {
                before: before.map(|id| id.def().width),
                after: after.def().width,
            },
            beside: before.into_iter().chain([after]).collect(),
            label,
        }
    }

    /// The one at the end of `column` where the list scrolls sideways, or of the names.
    fn at_the_end_of(id: &'static str, column: Option<(ColumnId, SharedString)>) -> Self {
        let (column, label) = column.unzip();
        Self {
            id: id.into(),
            line: Line::After(column.map(|id| id.def().width)),
            beside: column.into_iter().collect(),
            label: label.unwrap_or_else(|| t!("Name")),
        }
    }
}

/// The header's menu on screen.
pub(super) struct HeaderOpen {
    menu: OpenMenu,
    data: HeaderMenu,
}

/// What a row of the header's menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HeaderPick {
    /// Shows or hides a column.
    Column(ColumnId),
    /// Puts a column before another one, or behind them all.
    Move {
        id: ColumnId,
        before: Option<ColumnId>,
    },
    /// The dialog with every column.
    MoreColumns,
    /// Every column as wide as what is in it.
    FitColumns,
    /// Every column as wide as it is when nobody has dragged it.
    UsualWidths,
    /// "Like other folders again".
    LikeOthers,
    Group(GroupBy),
    /// Sorts or groups the list, where an app offers every column.
    Arrange(Arrange),
    /// Sorts by `key`; `column` is the column that sort is of, shown if it wasn't.
    Sort {
        key: SortKey,
        column: Option<ColumnId>,
    },
}

/// The header's right-click menu: the columns to show, Group by, Sort by.
#[derive(Clone)]
struct HeaderMenu {
    /// What the column is called whose head the menu is opened on, and where it can go.
    moves: Option<(SharedString, Vec<Way>)>,
    /// The columns to choose from, with what they are called.
    offered: Vec<(ColumnId, SharedString)>,
    /// How the list is sorted and grouped, where the columns offered are only the usual ones of all there are.
    arranged: Option<Arranged>,
    columns: Vec<ColumnId>,
    sort: Sort,
    group: GroupBy,
    fixed: bool,
    like_others: Option<SharedString>,
}

/// Where a column goes when it is put past the next one in sight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Way {
    /// To the left, whichever way the interface reads.
    pub left: bool,
    pub id: ColumnId,
    /// The column it comes to stand before. None for behind them all.
    pub before: Option<ColumnId>,
}

impl Way {
    fn pick(self) -> HeaderPick {
        HeaderPick::Move {
            id: self.id,
            before: self.before,
        }
    }
}

impl HeaderMenu {
    /// The columns shown with `id` added: in their usual order, or where they can be put in any, at its usual place
    /// among them.
    fn with_column(&self, id: ColumnId) -> Vec<ColumnId> {
        if habits().all_columns {
            return glint_model::columns::switched(&self.columns, id, true);
        }
        let mut all: Vec<&str> = self.columns.iter().map(|c| c.as_str()).collect();
        all.push(id.as_str());
        glint_model::columns::in_order(&all)
    }

    /// The rows, each carrying what choosing it does.
    fn nodes(&self) -> Vec<Node> {
        let mut nodes = Vec::new();
        let row =
            |nodes: &mut Vec<Node>, label: SharedString, icon: IconName, check: Option<bool>, pick: HeaderPick| {
                let mut entry = Entry::pick(label, icon, pick);
                entry.check = check;
                nodes.push(Node::Item(entry));
            };
        if let Some((name, ways)) = self.moves.as_ref().filter(|(_, ways)| !ways.is_empty()) {
            nodes.push(Node::Heading(name.clone()));
            for way in ways {
                let (label, icon) = if way.left {
                    (t!("Move left"), IconName::ArrowLeft)
                } else {
                    (t!("Move right"), IconName::ArrowRight)
                };
                row(&mut nodes, label, icon, None, way.pick());
            }
            nodes.push(Node::Separator);
        }
        let shown = |id: ColumnId| self.columns.contains(&id);
        if !self.fixed {
            nodes.push(Node::Heading(t!("Columns")));
            for (id, name) in &self.offered {
                row(
                    &mut nodes,
                    name.clone(),
                    IconName::Check,
                    Some(shown(*id)),
                    HeaderPick::Column(*id),
                );
            }
        }
        if self.arranged.is_some() {
            nodes.push(Node::Separator);
            for (label, icon, pick) in [
                (t!("More columns…"), IconName::Columns2, HeaderPick::MoreColumns),
                (t!("Fit all columns"), IconName::MoveHorizontal, HeaderPick::FitColumns),
                (t!("Usual widths"), IconName::RotateCcw, HeaderPick::UsualWidths),
            ] {
                row(&mut nodes, label, icon, None, pick);
            }
        }
        if let Some(label) = &self.like_others {
            row(
                &mut nodes,
                label.clone(),
                IconName::RotateCcw,
                None,
                HeaderPick::LikeOthers,
            );
        }
        // Sort by and Group by are submenus: the columns are what a right-click on the header is for.
        let submenu = |label: SharedString, icon: IconName, items: Vec<Node>| Node::Menu {
            label,
            icon: Some(icon),
            disabled: false,
            items,
        };
        if let Some(arranged) = &self.arranged {
            let run = |how| Run::pick(HeaderPick::Arrange(how));
            nodes.push(submenu(t!("Sort by"), IconName::ArrowUpDown, arranged.sort_rows(run)));
            nodes.push(submenu(t!("Group by"), IconName::Layers, arranged.group_rows(run)));
            return nodes;
        }
        let mut grouping = Vec::new();
        for option in GROUP_BYS {
            row(
                &mut grouping,
                i18n::translate(option.label),
                IconName::Check,
                Some(self.group == option.by),
                HeaderPick::Group(option.by),
            );
        }
        let mut sorting = Vec::new();
        let mut keys: Vec<(SortKey, SharedString, Option<ColumnId>)> = vec![(SortKey::Name, t!("Name"), None)];
        keys.extend(
            self.offered
                .iter()
                .filter(|(id, _)| !self.fixed || shown(*id))
                .map(|(id, name)| (id.def().sort, name.clone(), Some(*id))),
        );
        for (key, label, column) in keys {
            row(
                &mut sorting,
                label,
                IconName::Check,
                Some(self.sort.key == key),
                HeaderPick::Sort { key, column },
            );
        }
        nodes.push(submenu(t!("Sort by"), IconName::ArrowUpDown, sorting));
        nodes.push(submenu(t!("Group by"), IconName::Layers, grouping));
        nodes
    }
}

/// "Like other folders again", with the kind of folder the others are.
fn like_others(kind: FolderKind) -> SharedString {
    if kind == FolderKind::General {
        t!("Like other folders again")
    } else {
        t!(
            "Like other {kind} folders again",
            kind = i18n::translate(kind.def().label)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::columns::COLUMN_ORDER;

    #[test]
    fn the_kind_of_the_other_folders_is_said_in_the_language_of_the_rest() {
        let said = glint_model::i18n::speaking(glint_model::i18n::Language::De, || like_others(FolderKind::Pictures));
        assert_eq!(said, "Wieder wie andere Ordner vom Typ „Bilder“");
    }

    #[test]
    fn the_columns_menu_lists_label_tags_and_comment_and_group_by_lists_label() {
        let menu = HeaderMenu {
            moves: None,
            offered: COLUMN_ORDER
                .iter()
                .map(|id| (*id, SharedString::from(id.def().label)))
                .collect(),
            arranged: None,
            columns: vec![ColumnId::Modified],
            sort: Sort {
                key: SortKey::Name,
                desc: false,
            },
            group: GroupBy::None,
            fixed: false,
            like_others: None,
        };
        let nodes = menu.nodes();
        let top: Vec<String> = nodes
            .iter()
            .filter_map(|node| match node {
                Node::Item(entry) => Some(entry.label.to_string()),
                _ => None,
            })
            .collect();
        for column in ["Label", "Tags", "Comment"] {
            assert!(top.iter().any(|label| label == column), "{column} in {top:?}");
        }
        let group_by: Vec<String> = nodes
            .iter()
            .find_map(|node| match node {
                Node::Menu { label, items, .. } if label.as_ref() == "Group by" => Some(items),
                _ => None,
            })
            .map(|items| {
                items
                    .iter()
                    .filter_map(|node| match node {
                        Node::Item(entry) => Some(entry.label.to_string()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        assert!(group_by.iter().any(|label| label == "Label"), "{group_by:?}");
    }
}
