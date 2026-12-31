//! The pages of a PDF as small pictures, to turn, move, take out and split.

use super::access::{Access, pdfs};
use super::sheet::{Click, Sheet, Split, Way};
use super::{losses, name_of, start, stem_of};
use crate::parts::group;
use fg_pdf::{Page, Source, Task, Work};
use fg_theme::{FilesPalette, palette};
use glint_kit::kit::prelude::*;
use glint_kit::kit::{Picture, release_returned};
use glint_kit::{t, theme};
use glint_model::format::plural;
use glint_model::num::saturating_u32;
use glint_views::components::preview::pdf::PdfEngine;
use glint_views::dialogs::action_run::{Choice, Choices};
use glint_views::dialogs::{self, cancel_button, last_line, main_action};
use glint_win::security::secret::Secret;
use gpui_kit::RenderImage;
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::Duration;

/// How wide the dialog is.
const WIDTH: Pixels = px(860.);
/// How tall the pictures' part of it gets.
const GRID: Pixels = px(420.);
/// What the window has beside it: the dialog's title, tools and buttons.
const REST: Pixels = px(260.);
/// What asking how to split takes.
const WAYS: Pixels = px(130.);
/// How many pages stand side by side.
const COLUMNS: usize = 6;
/// How tall a line of them is.
const LINE: Pixels = px(196.);
/// The square a page is drawn in.
const PAGE: f32 = 148.;
/// The most pictures that are kept.
const KEPT: usize = 240;

/// Pages someone sees that have no picture yet, the first most wanted.
type Wanted = Vec<Page>;

struct Pages {
    /// One.
    files: Vec<Entity<Access>>,
    /// Once it is open.
    open: Option<Opened>,
    /// How it is to be split, while that is asked.
    split: Option<Split>,
    every: Entity<InputState>,
    /// Where what is dragged would go: before the page at this place.
    gap: Option<usize>,
    grid: FocusHandle,
    scroll: UniformListScrollHandle,
    _typed: Subscription,
}

struct Opened {
    count: usize,
    sheet: Sheet,
    /// A page that couldn't be drawn has an empty one.
    pictures: HashMap<(usize, u8), Picture>,
    wants: mpsc::Sender<Wanted>,
    /// What was asked for last.
    asked: Wanted,
    _drawing: Task2,
}

/// GPUI's, beside `fg_pdf`'s.
type Task2 = gpui_kit::Task<()>;

/// Pages that are dragged to another place.
#[derive(Clone)]
struct Dragged(usize);

impl Render for Dragged {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        div()
            .px(px(8.))
            .py(px(4.))
            .rounded(px(4.))
            .border_1()
            .border_color(p.card_stroke)
            .bg(p.window)
            .text_size(theme::size::SM)
            .child(plural(self.0, "page"))
    }
}

pub(in super::super) fn open(files: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    let Some(name) = files.first().map(|file| name_of(file)) else {
        return;
    };
    let title = t!("Pages of “{name}”", name = name);
    let view = cx.new(|cx| {
        let every = cx.new(|cx| InputState::new(window, cx).default_value("1"));
        let typed = cx.subscribe_in(
            &every,
            window,
            |this: &mut Pages, every, event, window, cx| match event {
                InputEvent::Change => {
                    let count = every.read(cx).value().trim().parse().unwrap_or(0);
                    this.split = this.split.map(|split| match split {
                        Split::Every(_) => Split::Every(count),
                        Split::Before => split,
                    });
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.go(window, cx),
                _ => {}
            },
        );
        let grid = cx.focus_handle();
        Pages {
            files: Access::all(files, &grid, window, cx),
            open: None,
            split: None,
            every,
            gap: None,
            grid,
            scroll: UniformListScrollHandle::new(),
            _typed: typed,
        }
    });
    dialogs::show(window, cx, title, WIDTH, view);
}

/// A picture that was drawn, or none where that didn't work.
type Drawn = (Page, Option<Arc<RenderImage>>);

/// How long the file stays open after the last page was drawn: whoever scrolls asks for more, and to open it again takes
/// long on a share.
const IDLE: Duration = if cfg!(test) {
    Duration::from_millis(50)
} else {
    Duration::from_millis(500)
};

/// Draws the pages of the PDF at `path` on a thread of its own, `longest` pixels on the longer side, until nobody asks any
/// more.
fn draw(
    engine: &dyn PdfEngine,
    path: &Path,
    password: Option<Secret>,
    longest: f32,
    wants: &mpsc::Receiver<Wanted>,
    drawn: &async_channel::Sender<Drawn>,
) {
    let mut doc = engine.open(path, password).ok();
    loop {
        let mut wanted = match wants.recv_timeout(IDLE) {
            Ok(wanted) => wanted,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // Windows neither recycles nor replaces a file that is open here.
                if let Some(doc) = &mut doc {
                    doc.let_go();
                }
                let Ok(wanted) = wants.recv() else { return };
                wanted
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
        while let Some(page) = (!wanted.is_empty()).then(|| wanted.remove(0)) {
            let picture = doc.as_mut().and_then(|doc| {
                let page_size = doc.page_size(page.at)?.sane()?;
                let scale = longest / page_size.width.max(page_size.height);
                let [width, height] =
                    [page_size.width, page_size.height].map(|side| saturating_u32((side * scale).round()).max(1));
                let bitmap = doc.render(page.at, width, height).ok()?;
                picture_of(turned(&bitmap.bgra, bitmap.width, bitmap.height, page.turns))
            });
            if drawn.send_blocking((page, picture)).is_err() {
                return;
            }
            // Someone scrolled on.
            while let Ok(newer) = wants.try_recv() {
                wanted = newer;
            }
        }
    }
}

/// Dots, and how many stand side by side and over each other.
type Dots = (Vec<u8>, u32, u32);

/// A picture of four bytes to the dot, turned so many quarters to the right.
fn turned(dots: &[u8], width: u32, height: u32, turns: u8) -> Dots {
    let (w, h) = (width as usize, height as usize);
    let dot = |x: usize, y: usize| dots.get((y * w + x) * 4..(y * w + x) * 4 + 4).unwrap_or(&[0; 4]);
    let turned: Vec<u8> = match turns % 4 {
        0 => return (dots.to_vec(), width, height),
        1 => (0..w)
            .flat_map(|x| (0..h).rev().map(move |y| (x, y)))
            .flat_map(|(x, y)| dot(x, y))
            .copied()
            .collect(),
        2 => (0..w * h).rev().flat_map(|at| dot(at % w, at / w)).copied().collect(),
        _ => (0..w)
            .rev()
            .flat_map(|x| (0..h).map(move |y| (x, y)))
            .flat_map(|(x, y)| dot(x, y))
            .copied()
            .collect(),
    };
    if turns % 2 == 1 {
        (turned, height, width)
    } else {
        (turned, width, height)
    }
}

fn picture_of((dots, width, height): Dots) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(width, height, dots)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

impl Pages {
    /// Has the pages drawn, once the file can be read.
    fn begin(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(file) = self.files.first().map(|file| file.read(cx)) else {
            return;
        };
        let (Some(facts), None) = (file.facts(), &self.open) else {
            return;
        };
        let (engine, path) = (pdfs(cx).engine(), file.source().path.clone());
        // The thread runs for as long as the window is there. It has the password encrypted meanwhile.
        let password = file.source().password.as_ref().map(|password| Secret::new(password));
        let password = password.transpose().unwrap_or_else(|error| {
            // Without it no page is drawn. What is done with them works all the same.
            glint_core::crash::note(format_args!("couldn't keep a PDF's password: {error}"));
            None
        });
        let side = PAGE * window.scale_factor();
        let (wants, wanted) = mpsc::channel();
        // The thread waits for the window to take them.
        let (done, drawn) = async_channel::bounded(4);
        let started = std::thread::Builder::new()
            .name("fg-pdf-pages".into())
            .spawn(move || draw(engine.as_ref(), &path, password, side, &wanted, &done));
        if let Err(error) = started {
            glint_core::crash::note(format_args!("couldn't start the thread that draws PDF pages: {error}"));
        }
        let drawing = cx.spawn(async move |this, cx| {
            while let Ok((page, picture)) = drawn.recv().await {
                let taken = this.update(cx, |this, cx| {
                    if let Some(open) = &mut this.open {
                        let picture = picture.map(Picture::new).unwrap_or_default();
                        open.pictures.insert((page.at, page.turns), picture);
                        cx.notify();
                    }
                });
                if taken.is_err() {
                    return;
                }
            }
        });
        self.open = Some(Opened {
            count: facts.pages,
            sheet: Sheet::new(facts.pages),
            pictures: HashMap::new(),
            wants,
            asked: Vec::new(),
            _drawing: drawing,
        });
    }

    fn change(&mut self, change: impl FnOnce(&mut Sheet), cx: &mut Context<Self>) {
        if let Some(open) = &mut self.open {
            change(&mut open.sheet);
            cx.notify();
        }
    }

    /// What the main button makes: the parts while it is asked how to split, else the whole as it was arranged.
    fn made(&self) -> Option<Vec<Vec<Page>>> {
        let open = self.open.as_ref()?;
        match self.split {
            Some(Split::Every(0)) => None,
            Some(split) => open.sheet.parts(split),
            None => open
                .sheet
                .is_changed(open.count)
                .then(|| vec![open.sheet.pages().to_vec()]),
        }
    }

    fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(parts) = self.made() else { return };
        let Some(source) = self.source(cx) else { return };
        let stem = stem_of(&source.path);
        let names = if self.split.is_some() {
            // As many digits each, so that they stand in their order.
            let digits = parts.len().to_string().len();
            (1..=parts.len())
                .map(|part| format!("{stem} {part:0digits$}.pdf"))
                .collect()
        } else {
            // For translators: the name of the new PDF with the pages of the PDF {name} in another order.
            vec![format!("{}.pdf", t!("{name} (arranged)", name = stem))]
        };
        Self::make(source, parts, names, window, cx);
    }

    /// Makes a file of the chosen pages.
    fn take_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = self.open.as_ref().map(|open| open.sheet.picked()).unwrap_or_default();
        let Some(source) = self.source(cx).filter(|_| !picked.is_empty()) else {
            return;
        };
        // For translators: the name of the new PDF with some pages of the PDF {name}.
        let name = format!("{}.pdf", t!("{name} (excerpt)", name = stem_of(&source.path)));
        Self::make(source, vec![picked], vec![name], window, cx);
    }

    fn source(&self, cx: &App) -> Option<Source> {
        Some(self.files.first()?.read(cx).source().clone())
    }

    fn make(source: Source, parts: Vec<Vec<Page>>, names: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let doing = t!("Making a new PDF of “{name}”", name = name_of(&source.path));
        let task = Task {
            sources: vec![source],
            work: Work::Pages(parts),
            names,
        };
        window.close_dialog(cx);
        start(vec![task], &doing, window, cx);
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keys = event.keystroke.modifiers;
        let line = COLUMNS.cast_signed();
        // Where reading goes to the left, the next page is there.
        let next = if glint_kit::i18n::is_rtl() { -1 } else { 1 };
        let by = match event.keystroke.key.as_str() {
            "left" => -next,
            "right" => next,
            "up" => -line,
            "down" => line,
            "pageup" => -2 * line,
            "pagedown" => 2 * line,
            "home" => isize::MIN,
            "end" => isize::MAX,
            "delete" => {
                self.change(Sheet::delete, cx);
                return cx.stop_propagation();
            }
            "a" if keys.control => {
                self.change(Sheet::choose_all, cx);
                return cx.stop_propagation();
            }
            "z" if keys.control => {
                self.change(Sheet::undo, cx);
                return cx.stop_propagation();
            }
            "space" => {
                let toggles = Click {
                    toggles: true,
                    extends: false,
                };
                self.change(|sheet| sheet.click(sheet.at(), toggles), cx);
                return cx.stop_propagation();
            }
            _ => return,
        };
        cx.stop_propagation();
        if keys.alt {
            let way = if by < 0 { Way::Before } else { Way::After };
            self.change(|sheet| sheet.shift(way), cx);
        } else {
            self.change(|sheet| sheet.step(by, keys.shift), cx);
        }
        if let Some(open) = &self.open {
            self.scroll
                .scroll_to_item(open.sheet.at() / COLUMNS, ScrollStrategy::Nearest);
        }
    }

    /// The lines in `range`, and asks for the pictures that they lack.
    fn lines(&mut self, range: Range<usize>, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = palette(cx);
        let keys = self.grid.is_focused(window);
        let Some(open) = &mut self.open else {
            return Vec::new();
        };
        let seen = range.start * COLUMNS..(range.end * COLUMNS).min(open.sheet.pages().len());
        let pages: Vec<Page> = open.sheet.pages().get(seen.clone()).unwrap_or_default().to_vec();
        if open.pictures.len() > KEPT {
            open.pictures
                .retain(|&(at, turns), _| pages.contains(&Page { at, turns }));
        }
        let lacks = |page: &&Page| !open.pictures.contains_key(&(page.at, page.turns));
        let wanted: Wanted = pages.iter().filter(lacks).copied().collect();
        if wanted != open.asked {
            open.asked.clone_from(&wanted);
            open.wants.send(wanted).ok();
        }
        range
            .map(|line| {
                let first = line * COLUMNS;
                let cells = (first..first + COLUMNS).filter(|place| seen.contains(place));
                row_start()
                    .h(LINE)
                    .w_full()
                    .children(cells.map(|place| self.cell(place, keys, &p, cx)))
                    .into_any_element()
            })
            .collect()
    }

    fn cell(&self, place: usize, keys: bool, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let Some((open, page)) = self
            .open
            .as_ref()
            .and_then(|open| Some((open, *open.sheet.pages().get(place)?)))
        else {
            return div().into_any_element();
        };
        let (is_chosen, is_lit) = (open.sheet.is_chosen(place), keys && open.sheet.at() == place);
        let picture = open.pictures.get(&(page.at, page.turns));
        let inside = match picture.map(Picture::get) {
            Some(Some(picture)) => img(picture.clone())
                .object_fit(ObjectFit::Contain)
                .size_full()
                .into_any_element(),
            // A page that can't be drawn is one all the same.
            Some(None) => icon(IconName::FileText)
                .size_8()
                .text_color(p.text_tertiary)
                .into_any_element(),
            None => Spinner::new().into_any_element(),
        };
        let page_name = t!("Page {number}", number = page.at + 1);
        let says: SharedString = match page.turns {
            0 => page_name,
            turns => t!(
                "{page}, turned by {degrees}°",
                page = page_name,
                degrees = u32::from(turns) * 90
            ),
        };
        let gap = |before: bool| {
            let line = div().absolute().top_0().bottom_0().w(px(2.)).bg(p.accent);
            if before == glint_kit::i18n::is_rtl() {
                line.right_0()
            } else {
                line.left_0()
            }
        };
        let hover = p.subtle_secondary;
        let count = if is_chosen { open.sheet.chosen() } else { 1 };
        let cell = col()
            .id(("fg-pdf-page", place))
            .role(Role::ListBoxOption)
            .aria_label(says)
            .aria_selected(is_chosen)
            .relative()
            .h_full()
            .w(relative(1. / 6.))
            .flex_none()
            .items_center()
            .gap(px(4.))
            .pt(px(8.))
            .rounded(px(4.))
            .border_1()
            .border_color(if is_lit { p.accent } else { transparent_black() })
            .when(is_chosen, |cell| cell.bg(p.accent.opacity(0.18)))
            .when(!is_chosen, |cell| cell.hover(move |style| style.bg(hover)))
            .child(
                div()
                    .h(px(PAGE))
                    .w_full()
                    .px(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(inside),
            )
            .child(div().text_size(theme::size::XS).child((page.at + 1).to_string()))
            .when(self.gap == Some(place), |cell| cell.child(gap(true)))
            .when(
                self.gap == Some(place + 1)
                    && (place + 1 == open.sheet.pages().len() || (place + 1).is_multiple_of(COLUMNS)),
                |cell| cell.child(gap(false)),
            )
            .on_drag(Dragged(count), |dragged, _, _, cx| cx.new(|_| dragged.clone()));
        Self::hears(cell, place, cx).test_support().into_any_element()
    }

    /// `cell`, which takes clicks for the page at `place`, and what is dragged over it.
    fn hears(cell: Stateful<Div>, place: usize, cx: &Context<Self>) -> Stateful<Div> {
        cell.on_drag_move(cx.listener(move |this, event: &DragMoveEvent<Dragged>, _, cx| {
            let over = event.event.position;
            if event.bounds.contains(&over) {
                let first = (over.x < event.bounds.center().x) != glint_kit::i18n::is_rtl();
                let gap = Some(if first { place } else { place + 1 });
                if this.gap != gap {
                    this.gap = gap;
                    cx.notify();
                }
            }
        }))
        .on_drop(cx.listener(|this, _: &Dragged, _, cx| {
            if let Some(gap) = this.gap.take() {
                this.change(|sheet| sheet.put(gap), cx);
            }
        }))
        // Before a drag begins, so that what is dragged is chosen.
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                window.focus(&this.grid, cx);
                let click = Click {
                    toggles: event.modifiers.control,
                    extends: event.modifiers.shift,
                };
                this.change(
                    |sheet| {
                        if click != Click::default() || !sheet.is_chosen(place) {
                            sheet.click(place, click);
                        }
                    },
                    cx,
                );
            }),
        )
        .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
            if !event.modifiers().control && !event.modifiers().shift {
                this.change(|sheet| sheet.click(place, Click::default()), cx);
            }
        }))
    }

    /// What can be done with the chosen pages.
    fn tools(sheet: &Sheet, cx: &Context<Self>) -> Div {
        let tool = |id: &'static str, sign: IconName, says: SharedString, can: bool, does: fn(&mut Sheet)| {
            Button::new(id)
                .ghost()
                .icon(sign)
                .accessibility_label(says.clone())
                .tooltip(says)
                .disabled(!can)
                .on_click(cx.listener(move |this, _, _, cx| this.change(does, cx)))
        };
        let some = sheet.chosen() > 0;
        let p = palette(cx);
        let line = || div().w(px(1.)).h(px(20.)).mx(px(4.)).bg(p.divider);
        let count = plural(sheet.pages().len(), "page");
        let says: SharedString = if some {
            t!("{pages}, {count} selected", pages = count, count = sheet.chosen())
        } else {
            count.into()
        };
        row_start()
            .gap(px(2.))
            .child(tool(
                "fg-pdf-left",
                IconName::RotateCcw,
                t!("Turn left"),
                some,
                |sheet| sheet.turn(3),
            ))
            .child(tool(
                "fg-pdf-right",
                IconName::RotateCw,
                t!("Turn right"),
                some,
                |sheet| sheet.turn(1),
            ))
            .child(line())
            .child(tool(
                "fg-pdf-before",
                IconName::ArrowLeft,
                t!("Move forward in the order (Alt+Left)"),
                sheet.can_shift(Way::Before),
                |sheet| sheet.shift(Way::Before),
            ))
            .child(tool(
                "fg-pdf-after",
                IconName::ArrowRight,
                t!("Move back in the order (Alt+Right)"),
                sheet.can_shift(Way::After),
                |sheet| sheet.shift(Way::After),
            ))
            .child(line())
            .child(tool(
                "fg-pdf-delete",
                IconName::Trash,
                t!("Delete pages"),
                sheet.can_delete(),
                Sheet::delete,
            ))
            .child(tool(
                "fg-pdf-undo",
                IconName::Undo2,
                t!("Undo"),
                sheet.can_undo(),
                Sheet::undo,
            ))
            .child(
                div()
                    .id("fg-pdf-count")
                    .role(Role::Status)
                    .aria_label(says.clone())
                    .test_support()
                    .flex_1()
                    .text_end()
                    .text_size(theme::size::XS)
                    .text_color(p.text_secondary)
                    .child(says),
            )
    }

    fn grid(&self, sheet: &Sheet, tall: Pixels, p: &FilesPalette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let lines = uniform_list(
            "fg-pdf-lines",
            sheet.pages().len().div_ceil(COLUMNS),
            cx.processor(|this, range: Range<usize>, window, cx| this.lines(range, window, cx)),
        );
        div()
            .id("fg-pdf-grid")
            .role(Role::ListBox)
            .aria_label(t!("Pages"))
            .aria_description(t!("Alt with an arrow moves the selected pages, Delete takes them out"))
            .track_focus(&self.grid)
            .on_key_down(cx.listener(Self::key))
            .test_support()
            .relative()
            .h(tall)
            .rounded(px(4.))
            .border_1()
            .border_color(p.card_stroke)
            .child(lines.track_scroll(&self.scroll).size_full())
            .vertical_scrollbar(&self.scroll)
    }

    /// How to split it.
    fn ways(&self, split: Split, cx: &mut Context<Self>) -> Div {
        let count = self.every.read(cx).value().trim().parse().unwrap_or(0);
        let every = Split::Every(count);
        let label = t!("Split");
        let ways = Choices::new("fg-pdf-split", label.clone(), split)
            .options(vec![
                Choice::new(every, t!("Into parts of equal length")),
                Choice::new(Split::Before, t!("Before each selected page")),
            ])
            .on_pick(cx.listener(|this, split, _, cx| {
                this.split = Some(*split);
                cx.notify();
            }));
        let name = t!("Pages in each part");
        let number = (split == every).then(|| {
            row_start()
                .gap(px(8.))
                .child(name.clone())
                .child(div().w(px(80.)).child(Input::new(&self.every).aria_label(name)))
        });
        let says = match self.made() {
            Some(parts) => t!("It becomes {files}.", files = plural(parts.len(), "file")),
            None if split == Split::Before => t!("Select the pages that begin a new part."),
            None => t!("That would be one part."),
        };
        let number = number.map(Div::into_any_element);
        col()
            .gap(px(8.))
            .child(group(label, ways, cx))
            .children(number)
            .child(crate::parts::note(says, cx))
    }
}

impl Render for Pages {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        release_returned(window);
        if !cx.has_active_drag() {
            self.gap = None;
        }
        let was_open = self.open.is_some();
        self.begin(window, cx);
        if !was_open && self.open.is_some() {
            window.focus(&self.grid, cx);
        }
        let can = self.made().is_some();
        main_action(cx, can, Self::go);
        let p = palette(cx);
        let sheet = self.open.as_ref().map(|open| open.sheet.clone());
        let some = sheet.as_ref().is_some_and(|sheet| sheet.chosen() > 0);
        let asks: Vec<_> = self
            .files
            .iter()
            .filter_map(|file| Access::asks(file, false, cx))
            .collect();
        let lost = losses(&self.files, true, cx);
        let is_splitting = self.split.is_some();
        let rest = if is_splitting { REST + WAYS } else { REST };
        let tall = (window.viewport_size().height - rest).clamp(LINE, GRID);
        let tools = sheet.as_ref().map(|sheet| Self::tools(sheet, cx));
        let grid = sheet.as_ref().map(|sheet| self.grid(sheet, tall, &p, cx));
        let ways = self.split.map(|split| self.ways(split, cx));
        let mut buttons = Vec::new();
        if is_splitting {
            buttons.push(
                Button::new("fg-pdf-whole")
                    .label(t!("Back"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.split = None;
                        cx.notify();
                    })),
            );
        } else {
            let split = Button::new("fg-pdf-parts")
                .label(t!("Split…"))
                .disabled(sheet.as_ref().is_none_or(|sheet| sheet.pages().len() < 2));
            buttons.push(
                Button::new("fg-pdf-excerpt")
                    .label(t!("Save selected pages"))
                    .disabled(!some)
                    .on_click(cx.listener(|this, _, window, cx| this.take_out(window, cx))),
            );
            buttons.push(split.on_click(cx.listener(|this, _, _, cx| {
                let count = this.every.read(cx).value().trim().parse().unwrap_or(1);
                // Someone who chose several has them in mind.
                let several = this.open.as_ref().is_some_and(|open| open.sheet.chosen() > 1);
                this.split = Some(if several { Split::Before } else { Split::Every(count) });
                cx.notify();
            })));
        }
        buttons.push(cancel_button("fg-pdf-pages-cancel"));
        buttons.push(
            Button::new("fg-pdf-pages-go")
                .primary()
                .label(if is_splitting {
                    t!("Split")
                } else {
                    t!("Save as a new file")
                })
                .disabled(!can)
                .on_click(cx.listener(|this, _, window, cx| this.go(window, cx))),
        );
        col()
            .id("fg-pdf-pages")
            .role(Role::Group)
            .aria_label(t!("Pages"))
            .test_support()
            .gap(px(8.))
            .text_size(theme::size::SM)
            .text_start()
            .children(asks)
            .children(tools)
            .children(grid)
            .children(ways)
            .children(lost)
            .child(last_line(buttons))
    }
}

#[cfg(test)]
mod tests {
    use super::{draw, turned};
    use fg_pdf::Page;
    use glint_views::components::preview::pdf::WindowsPdf;
    use glint_win::security::secret::Secret;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    /// A PDF of one empty page. Locked, it opens with "secret" (40-bit RC4, revision 2, as in the preview's tests).
    fn empty_page(is_locked: bool) -> String {
        let lock = "4 0 obj << /Filter /Standard /V 1 /R 2 \
            /O <92fe0f4454ad4c9644693f33c07cb54f587dce1e2682fe9ecea6107a1ef630dd> \
            /U <49ecc2152a5aa9a4640923d0daf38ac2ceab69380b5caf562e5b9c72ee266a25> /P -4 >> endobj\n";
        let id = "0123456789abcdef0123456789abcdef";
        let mut pdf = String::from("%PDF-1.4\n");
        let mut places = Vec::new();
        for object in [
            "1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n",
            "2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n",
            "3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] >> endobj\n",
            lock,
        ] {
            places.push(format!("{:010} 00000 n \n", pdf.len()));
            pdf.push_str(object);
        }
        let (table, places) = (pdf.len(), places.concat());
        let encrypt = if is_locked {
            format!("/Encrypt 4 0 R /ID [<{id}><{id}>]")
        } else {
            String::new()
        };
        format!(
            "{pdf}xref\n0 5\n0000000000 65535 f \n{places}trailer << /Size 5 /Root 1 0 R {encrypt} >>\nstartxref\n{table}\n%%EOF"
        )
    }

    /// The window stays open for long, and what it makes may take the place of the file.
    #[test]
    fn the_file_is_free_once_its_pages_are_drawn() {
        for is_locked in [false, true] {
            let name = format!("gfiles-pdf-pages-{is_locked}-{}.pdf", std::process::id());
            let path = std::env::temp_dir().join(name);
            let pdf = empty_page(is_locked);
            std::fs::write(&path, &pdf).expect("a temporary file");
            let password = is_locked.then(|| Secret::new("secret").expect("Windows encrypts it"));
            let (wants, wanted) = mpsc::channel();
            let (done, drawn) = async_channel::unbounded();
            let file = path.clone();
            let drawing = std::thread::spawn(move || draw(&WindowsPdf, &file, password, 100., &wanted, &done));
            for _ in 0..2 {
                wants.send(vec![Page { at: 0, turns: 0 }]).expect("it waits");
                let (_, picture) = drawn.recv_blocking().expect("it goes on");
                assert!(picture.is_some(), "the page is drawn, again too: {is_locked}");
                let since = Instant::now();
                while std::fs::write(&path, &pdf).is_err() {
                    assert!(since.elapsed() < Duration::from_secs(20), "the file is still open");
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
            // On a share that is away for a moment.
            let away = path.with_extension("away");
            for (from, to, is_there) in [(&path, &away, false), (&away, &path, true)] {
                std::fs::rename(from, to).expect("nothing holds it");
                wants.send(vec![Page { at: 0, turns: 0 }]).expect("it waits");
                let (_, picture) = drawn.recv_blocking().expect("it goes on");
                assert_eq!(picture.is_some(), is_there, "{is_locked}");
            }
            drop(wants);
            drawing.join().expect("no panic");
            std::fs::remove_file(&path).expect("nothing holds it");
        }
    }

    #[test]
    fn a_picture_turns_to_the_right() {
        // A line of two dots over another.
        let dots: Vec<u8> = [1, 2, 3, 4, 5, 6].iter().flat_map(|&dot| [dot; 4]).collect();
        let seen = |turns| {
            let (dots, width, height) = turned(&dots, 3, 2, turns);
            (dots.chunks(4).map(|dot| dot[0]).collect::<Vec<_>>(), width, height)
        };
        assert_eq!(seen(0), (vec![1, 2, 3, 4, 5, 6], 3, 2));
        assert_eq!(seen(1), (vec![4, 1, 5, 2, 6, 3], 2, 3));
        assert_eq!(seen(2), (vec![6, 5, 4, 3, 2, 1], 3, 2));
        assert_eq!(seen(3), (vec![3, 6, 2, 5, 1, 4], 2, 3));
    }
}
