//! Files' command bar: the card over the page with what can be done to the folder and to what is selected in it. Which
//! buttons it has is up to the person ([`crate::toolbar`]). A button sends its command's action to what has the keyboard,
//! as its key would, and is greyed out while that can do nothing.
//! Measures are Files v4.4's (`UserControls/Toolbar.xaml:57-91`) and `WinUI`'s command bar.

use crate::commands::{self, Command};
use crate::hop;
use crate::layout_menu::{LayoutChoice, LayoutMenu};
use crate::sort_menu::{self, Pick};
use crate::toolbar::{self, Group, NEW, Place};
use fg_import::Stands;
use fg_theme::palette;
use glint_explorer::explorer;
use glint_kit::kit::prelude::*;
use glint_kit::{actions, i18n, t};
use glint_views::components::arrange::Arranged;
use glint_views::components::command_bar::{Facts, keyed, keys_of};
use glint_views::components::disk_usage;
use glint_views::components::menus::{self, Entry, MenuEvent, MenuViewEvent, Node, OpenMenu, Opens, Run};
use glint_views::components::wallpaper;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// `AppBarThemeCompactHeight` (`CommandBar_themeresources.xaml:72`).
const HEIGHT: Pixels = px(48.);
/// A button in it: that height less `AppBarButtonInnerBorderMargin` (6 px above and below, 2 px beside).
const BUTTON: Pixels = px(36.);
const BUTTON_GAP: Pixels = px(4.);
const SIGN: Pixels = px(16.);
/// A button with only a picture, and one that opens a menu (`MinWidth`, `Toolbar.xaml:113`).
const NARROW: Pixels = px(40.);
const WIDE: Pixels = px(46.);
/// The card's own padding, on each side.
const PAD: Pixels = px(6.);
/// A line between two buttons, with the room beside it.
const LINE: Pixels = px(1.);
const LINE_ROOM: Pixels = px(4.);
/// The card's corners (`Toolbar.xaml:57-63`).
const RADIUS: Pixels = px(8.);
/// Between a button and what opens under it.
const FLYOUT_GAP: Pixels = px(4.);
/// A click that comes this soon after the press that closed its button's menu is that press.
const SAME_PRESS: Duration = Duration::from_millis(300);

/// The command bar of a window.
pub struct FilesCommandBar {
    open: Option<Flyout>,
    /// Where the buttons that open something were drawn.
    anchors: Rc<RefCell<HashMap<SharedString, Bounds<Pixels>>>>,
    /// The button whose menu a press outside it closed, and when.
    dismissed: Option<(SharedString, Instant)>,
    /// The first of the pieces that had no room when last drawn, by its place among them.
    folded: Rc<Cell<usize>>,
    /// The window has room for the info pane.
    info_fits: bool,
    /// What the bar has, until something changes: finding it out looks at all that is selected, and the window is drawn
    /// again whenever the pointer moves over a row.
    known: Option<(Facts, Rc<[Piece]>)>,
    _subscriptions: Vec<Subscription>,
}

/// What a button of the bar has open under it.
enum Flyout {
    Menu(SharedString, OpenMenu),
    Layout {
        menu: Entity<LayoutMenu>,
        at: Point<Pixels>,
        /// What had the keyboard before it.
        back: Option<FocusHandle>,
        _done: Subscription,
    },
}

/// A command chosen from a menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Chosen(&'static str);

/// Something in the bar's first part.
enum Piece {
    Line,
    Tool(Tool),
}

/// What a button of it does.
#[derive(Clone, Copy)]
enum Does {
    Command(&'static Command),
    /// Opens a menu with these.
    Group(&'static Group),
}

/// One button: its sign, its name, and whether it can be used now.
struct Tool {
    id: SharedString,
    sign: IconName,
    label: SharedString,
    does: Does,
    /// Of a group, for each of its commands.
    can: Vec<bool>,
    /// Whether its picture is there, and its name.
    icon: bool,
    text: bool,
}

impl Tool {
    fn enabled(&self) -> bool {
        self.can.contains(&true)
    }

    /// The name with the key in it.
    fn tip(&self) -> SharedString {
        let keys = match self.does {
            Does::Command(command) => keys_of(&*(command.action)()),
            Does::Group(_) => None,
        };
        keys.map_or_else(
            || self.label.clone(),
            |keys| t!("{name} ({keys})", name = self.label, keys = keys),
        )
    }

    /// As a row of a menu: itself, or the menu it opens.
    fn row(self, cx: &mut App) -> Node {
        match self.does {
            Does::Command(command) => {
                let mut row = Entry::pick(self.label.clone(), self.sign, Chosen(command.code));
                row.hint = keys_of(&*(command.action)()).map(SharedString::from);
                row.disabled(!self.enabled()).node()
            }
            Does::Group(group) => {
                let rows = group_rows(group, &self.can, cx).into_iter().map(Some).collect();
                Node::menu(self.label, self.sign, rows)
            }
        }
    }
}

/// The rows of the menu of `group`, with the kinds of files Windows can make after the new things.
fn group_rows(group: &Group, can: &[bool], cx: &mut App) -> Vec<Node> {
    // A phone takes a new folder, but no program leaves a new file there.
    let makes_files = group.name == NEW
        && group
            .commands()
            .zip(can)
            .any(|(new, can)| new.code == "CreateFile" && *can);
    let commands = group.commands();
    let mut rows: Vec<Node> = commands
        .zip(can)
        .map(|(command, can)| {
            let mut row = Entry::pick(i18n::translate(command.what), command.sign, Chosen(command.code));
            row.hint = keys_of(&*(command.action)()).map(SharedString::from);
            row.disabled(!can).node()
        })
        .collect();
    if makes_files {
        let kinds = explorer::explorer(cx).update(cx, explorer::Explorer::new_kinds);
        // A text file is among the commands already.
        let mut kinds = kinds
            .iter()
            .filter(|kind| !kind.ext.eq_ignore_ascii_case(".txt"))
            .peekable();
        if kinds.peek().is_some() {
            rows.push(Node::Separator);
        }
        rows.extend(kinds.map(|kind| {
            let ext = kind.ext.clone();
            Entry::ask(
                kind.name.clone().into(),
                IconName::FilePlus,
                MenuEvent::NewOfKind { ext },
            )
            .node()
        }));
    }
    rows
}

/// What the bar has now, in order: what is always there, and what suits the selection. No line is at an end or beside
/// another one. A command that this version doesn't know is passed over.
fn pieces(cx: &App) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut ids: HashMap<&str, usize> = HashMap::new();
    for Place { item, commands, can } in toolbar::shown(cx) {
        let (does, name, sign, what) = match (&item.stands, commands.as_slice()) {
            (Stands::Line, _) => {
                pieces.push(Piece::Line);
                continue;
            }
            (Stands::Command(_), &[command]) => (Does::Command(command), command.code, command.sign, command.what),
            (Stands::Group(name), [_, ..]) => match toolbar::group(name) {
                Some(group) => (Does::Group(group), group.name, group.sign, group.what),
                None => continue,
            },
            _ => continue,
        };
        // The same one can be there twice.
        let before = ids.entry(name).or_default();
        let id = if *before == 0 {
            format!("fg-tool-{name}")
        } else {
            format!("fg-tool-{name}-{before}")
        };
        *before += 1;
        pieces.push(Piece::Tool(Tool {
            id: id.into(),
            sign,
            label: i18n::translate(what),
            does,
            can,
            icon: item.icon,
            text: item.label,
        }));
    }
    let mut line_before = true;
    pieces.retain(|piece| {
        let line = matches!(piece, Piece::Line);
        let stays = !(line && line_before);
        line_before = line;
        stays
    });
    if matches!(pieces.last(), Some(Piece::Line)) {
        pieces.pop();
    }
    pieces
}

impl FilesCommandBar {
    /// The bar for the tab shown (`explorer::init` must have run).
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (explorer, usage) = (explorer::explorer(cx), disk_usage::shared(cx));
        Self {
            open: None,
            anchors: Rc::default(),
            dismissed: None,
            folded: Rc::default(),
            info_fits: true,
            known: None,
            _subscriptions: vec![
                cx.observe(&explorer, |this, _, cx| this.look_again(cx)),
                cx.observe(&usage, |this, _, cx| this.look_again(cx)),
                cx.observe_global::<glint_explorer::state::UiState>(Self::look_again),
                cx.observe_global::<crate::choices::Chosen>(Self::look_again),
            ],
        }
    }

    /// Says whether the window has room for the info pane; without it there is no button for it
    /// (`UserControls/Toolbar.xaml`, `ShowPreviewPaneButton`).
    pub fn set_info_fits(&mut self, fits: bool, cx: &mut Context<Self>) {
        if self.info_fits != fits {
            self.info_fits = fits;
            cx.notify();
        }
    }

    /// Something changed that says what a command can do: the bar finds it out again. The app calls it for what only it
    /// knows of.
    pub fn look_again(&mut self, cx: &mut Context<Self>) {
        self.known = None;
        cx.notify();
    }

    /// What is shown, and what the bar has for it.
    fn known(&mut self, cx: &App) -> (Facts, Rc<[Piece]>) {
        self.known
            .get_or_insert_with(|| (Self::facts(cx), pieces(cx).into()))
            .clone()
    }

    fn facts(cx: &App) -> Facts {
        let mapped = LayoutChoice::of(cx) == LayoutChoice::DiskMap;
        let settings = glint_explorer::state::settings(cx);
        Facts::read(explorer::explorer(cx).read(cx), mapped, settings)
    }
}

/// The buttons at the end.
impl FilesCommandBar {
    /// Shows `rows` under the button `by`, or nothing when the press closed that button's menu.
    fn show_menu(
        &mut self,
        by: impl Into<SharedString>,
        rows: Vec<Node>,
        name: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let by = by.into();
        let Some(at) = self.anchor(&by, cx) else { return };
        let menu = OpenMenu::open(rows, name, at, Opens::Down, window, cx, Self::heard);
        self.open = Some(Flyout::Menu(by, menu));
        cx.notify();
    }

    fn show_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.anchor("fg-layout", cx) else { return };
        let back = window.focused(cx);
        let menu = cx.new(LayoutMenu::new);
        window.focus(&menu.focus_handle(cx), cx);
        let done = cx.subscribe_in(&menu, window, |this, _, _: &DismissEvent, window, cx| {
            this.close("fg-layout", window, cx);
        });
        self.open = Some(Flyout::Layout {
            menu,
            at,
            back,
            _done: done,
        });
        cx.notify();
    }

    /// Under the button `by`, at its start. None when the press that is this click closed what was open there.
    fn anchor(&mut self, by: &str, cx: &App) -> Option<Point<Pixels>> {
        let now = cx.background_executor().now();
        if self
            .dismissed
            .take()
            .is_some_and(|(button, at)| button == by && now.saturating_duration_since(at) < SAME_PRESS)
        {
            return None;
        }
        let button = self.anchors.borrow().get(by).copied()?;
        let start = if i18n::is_rtl() { button.right() } else { button.left() };
        Some(point(start, button.bottom() + FLYOUT_GAP))
    }

    /// Takes away what the button `by` opened. A press on that button is the one that closed it.
    fn close(&mut self, by: &str, window: &mut Window, cx: &mut Context<Self>) {
        let under = self.anchors.borrow().get(by).copied();
        let pressed =
            !window.last_input_was_keyboard() && under.is_some_and(|button| button.contains(&window.mouse_position()));
        self.dismissed = pressed.then(|| (by.to_owned().into(), cx.background_executor().now()));
        if let Some(Flyout::Layout { menu, back, .. }) = self.open.take()
            && menu.focus_handle(cx).contains_focused(window, cx)
            && let Some(back) = back
        {
            window.focus(&back, cx);
        }
        cx.notify();
    }

    fn heard(&mut self, event: MenuViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Flyout::Menu(by, _)) = &self.open else { return };
        let by = by.clone();
        let MenuViewEvent::Chose(run) = event else {
            return self.close(&by, window, cx);
        };
        self.open = None;
        cx.notify();
        if let Some(pick) = run.picked::<Pick>() {
            pick.run(cx);
        } else if let Some(command) = run.picked::<Chosen>().and_then(|chosen| commands::of(chosen.0)) {
            window.dispatch_action((command.action)(), cx);
        } else if let Run::Ask(event) = run {
            menus::run(event, cx);
        }
    }

    fn show_folded(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let folded = pieces(cx)
            .into_iter()
            .skip(self.folded.get())
            .skip_while(|piece| matches!(piece, Piece::Line));
        let rows = folded.map(|piece| match piece {
            Piece::Line => Node::Separator,
            Piece::Tool(tool) => tool.row(cx),
        });
        let rows = rows.collect();
        self.show_menu("fg-more", rows, t!("More"), window, cx);
    }

    /// Tells where the button `id` is drawn.
    fn probe(&self, id: SharedString) -> impl IntoElement + use<> {
        let anchors = self.anchors.clone();
        canvas(
            move |bounds, _, _| {
                anchors.borrow_mut().insert(id, bounds);
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0()
    }

    /// The button of `tool`, with its name beside the picture if there is room for names.
    fn tool(&self, tool: &Tool, names: bool, cx: &mut Context<Self>) -> AnyElement {
        let text = tool.text && (names || !tool.icon);
        let opens = matches!(tool.does, Does::Group(_));
        let button = Button::new(tool.id.clone())
            .ghost()
            .h(BUTTON)
            .accessibility_label(tool.label.clone())
            .tooltip(tool.tip())
            .when(!text, |button| button.w(if opens { WIDE } else { NARROW }))
            .child(
                row_start()
                    .items_center()
                    .gap(px(6.))
                    .children(tool.icon.then(|| icon(tool.sign).size(SIGN)))
                    .children(text.then(|| div().flex_none().child(tool.label.clone())))
                    .children(opens.then(|| icon(IconName::ChevronDown).size(px(10.)).opacity(0.6))),
            );
        let id = tool.id.clone();
        match tool.does {
            Does::Command(command) => hop::button(button, tool.label.clone(), tool.enabled(), move |_, window, cx| {
                window.dispatch_action((command.action)(), cx);
            })
            .into_any_element(),
            Does::Group(group) => {
                let probe = self.probe(id.clone());
                let show = cx.listener(move |this, _, window, cx| {
                    let commands: Vec<_> = group.commands().collect();
                    let can = commands::can(&commands, cx);
                    let rows = group_rows(group, &can, cx);
                    this.show_menu(id.clone(), rows, i18n::translate(group.what), window, cx);
                });
                hop::button(button, tool.label.clone(), tool.enabled(), show)
                    .child(probe)
                    .into_any_element()
            }
        }
    }

    /// A button that opens something, and tells where it is.
    fn opener(&self, id: &'static str, sign: IconName, name: SharedString) -> (Button, impl IntoElement + use<>) {
        let probe = self.probe(id.into());
        let button = Button::new(id)
            .ghost()
            .h(BUTTON)
            .w(WIDE)
            .accessibility_label(name.clone())
            .tooltip(name)
            .child(
                row_start()
                    .items_center()
                    .gap(px(2.))
                    .child(icon(sign).size(SIGN))
                    .child(icon(IconName::ChevronDown).size(px(10.)).opacity(0.6)),
            );
        (button, probe)
    }

    /// Selection, sorting and grouping, layout, info pane (`Toolbar.xaml:109-790`).
    fn end_buttons(&self, facts: &Facts, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = facts.can_view();
        let (name, sorts) = (t!("Selection options"), t!("Sort and group"));
        let (selection, at) = self.opener("fg-selection", IconName::SquareDashedMousePointer, name.clone());
        let show = cx.listener(|this, _, window, cx| {
            let rows = sort_menu::selection_rows(Self::facts(cx).selected > 0);
            this.show_menu("fg-selection", rows, t!("Selection options"), window, cx);
        });
        let selection = hop::button(selection, name, view, show).child(at);
        let (sort, at) = self.opener("fg-sort", IconName::ArrowUpDown, sorts.clone());
        let show = cx.listener(|this, _, window, cx| {
            let shown = explorer::explorer(cx)
                .read(cx)
                .active_tab()
                .and_then(|tab| Arranged::of(tab, cx));
            if let Some(arranged) = shown {
                let rows = sort_menu::sort_rows(&arranged);
                this.show_menu("fg-sort", rows, t!("Sort and group"), window, cx);
            }
        });
        let sort = hop::button(sort, sorts, view, show).child(at);
        let now = LayoutChoice::of(cx);
        let name = t!("Layout: {name}", name = now.name());
        let (layout, at) = self.opener("fg-layout", now.sign(), name.clone());
        let show = cx.listener(|this, _, window, cx| this.show_layout(window, cx));
        let layout = hop::button(layout, name, view, show).child(at);
        let info = Button::new("fg-info-pane")
            .ghost()
            .h(BUTTON)
            .w(NARROW)
            .icon(icon(IconName::PanelRight).size(SIGN))
            .toggled(facts.show_preview)
            .selected(facts.show_preview)
            .accessibility_label(t!("Info pane"))
            .tooltip(keyed("Info pane ({0})", &[&actions::TogglePreview]));
        let info = hop::button(info, t!("Info pane"), true, |_, window, cx| {
            window.dispatch_action(Box::new(actions::TogglePreview), cx);
        });
        row_start()
            .flex_none()
            .gap(BUTTON_GAP)
            .children([selection, sort, layout])
            .when(self.info_fits, |row| row.child(info))
    }

    /// The bar's contents in `room`: the buttons at the end always, and of the others as many as there is room for, the
    /// rest in a menu, as `WinUI`'s command bar does it. The names go before a button does.
    fn contents(&mut self, room: Pixels, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (facts, pieces) = self.known(cx);
        let ends = WIDE * 3. + NARROW + BUTTON_GAP * 3.;
        let room = room - PAD * 2. - ends - BUTTON_GAP;
        let any = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
        let mut widths = |names: bool, cx: &mut Context<Self>| -> Vec<Pixels> {
            let width = |piece: &Piece| match piece {
                Piece::Line => LINE + LINE_ROOM * 2. + BUTTON_GAP,
                Piece::Tool(tool) if tool.text && (names || !tool.icon) => {
                    self.tool(tool, names, cx).layout_as_root(any, window, cx).width + BUTTON_GAP
                }
                Piece::Tool(Tool { does, .. }) => {
                    BUTTON_GAP + if matches!(does, Does::Group(_)) { WIDE } else { NARROW }
                }
            };
            pieces.iter().map(width).collect()
        };
        let sum = |widths: &[Pixels]| widths.iter().fold(px(0.), |sum, width| sum + *width);
        let names = sum(&widths(true, cx)) <= room;
        let mut shown = pieces.len();
        if !names {
            let widths = widths(false, cx);
            if sum(&widths) > room {
                let room = room - NARROW - BUTTON_GAP;
                shown = (0..shown).rev().find(|&n| sum(&widths[..n]) <= room).unwrap_or(0);
            }
        }
        self.folded.set(shown);
        let p = palette(cx);
        let mut start: Vec<AnyElement> = Vec::new();
        for piece in &pieces[..shown] {
            start.push(match piece {
                Piece::Line => div()
                    .flex_none()
                    .w(LINE)
                    .h(px(20.))
                    .mx(LINE_ROOM)
                    .bg(p.divider)
                    .into_any_element(),
                Piece::Tool(tool) => self.tool(tool, names, cx),
            });
        }
        let more = (shown < pieces.len()).then(|| {
            let (button, at) = self.opener("fg-more", IconName::Ellipsis, t!("More"));
            let show = cx.listener(|this, _, window, cx| this.show_folded(window, cx));
            hop::button(button.w(NARROW), t!("More"), true, show).child(at)
        });
        row_start()
            .size_full()
            .items_center()
            .px(PAD)
            .gap(BUTTON_GAP)
            .children(start)
            .children(more)
            .child(div().flex_1())
            .child(self.end_buttons(&facts, cx))
            .into_any_element()
    }

    fn flyout(&self) -> Option<AnyElement> {
        match self.open.as_ref()? {
            Flyout::Menu(_, menu) => Some(menu.layer().into_any_element()),
            Flyout::Layout { menu, at, .. } => {
                let corner = if i18n::is_rtl() {
                    Anchor::TopRight
                } else {
                    Anchor::TopLeft
                };
                let layer = anchored()
                    .position(*at)
                    .anchor(corner)
                    .snap_to_window_with_margin(px(4.))
                    .child(menu.clone());
                Some(deferred(layer).with_priority(base::POPUP_PRIORITY).into_any_element())
            }
        }
    }
}

impl Render for FilesCommandBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let this = cx.entity();
        row_start()
            .id("fg-command-bar")
            .role(Role::Toolbar)
            .aria_label(t!("Commands"))
            .test_support()
            .flex_none()
            .w_full()
            .h(HEIGHT)
            .rounded(RADIUS)
            .relative()
            .bg(p.toolbar)
            .children(wallpaper::pane(cx))
            .border_1()
            .border_color(p.card_stroke)
            // Built once the bar has its width, so that a narrower window folds in the same frame.
            .child(
                fitted(move |bounds, window, cx| {
                    this.update(cx, |bar, cx| bar.contents(bounds.size.width, window, cx))
                })
                .size_full(),
            )
            .children(self.flyout())
    }
}
