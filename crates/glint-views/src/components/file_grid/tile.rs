//! One tile and one row of tiles: what the grid draws for the rows on screen. Everything a tile needs for a frame is
//! gathered once in a [`Frame`] when the grid renders, so the list callback that draws the visible rows only reads it.

mod photo;

use super::covers::{FolderCovers, PrintSize};
use super::thumbnail::{Corners, FOLDER_FILLS, Look, PAGE_FILLS, Thumbnails, Want, corners, lowered, thumbnail_square};
use super::view::HAIR;
use crate::art::Print;
use crate::components::check_box::check_box;
use crate::components::file_list::diff;
use crate::components::file_list::gone::Painted;
use crate::components::file_list::name_click::NameClick;
use crate::components::file_list::{HeadPart, group_header};
use crate::components::held_files::spring_bar;
use crate::components::menus::tooltip_under;
use crate::components::row_facts::{Media, RowFacts, Want as FactsWant};
use crate::dialogs::tags::{tag_color, tag_dots};
use crate::explorer::Comparison;
use crate::kit::prelude::*;
use crate::{i18n, t, theme};
use glint_model::entries::{CloudState, DiffStatus, FileEntry, cloud_state, is_hidden, is_locked, is_recycled};
use glint_model::file_types::{folder_icons, has_own_icon, kind_of, type_label};
use glint_model::format::{format_full_date, format_size};
use glint_model::grid::{GridRoom, GridTile};
use glint_model::habits::Habits;
use glint_model::marks::{Shown, shown};
use glint_model::num::nearest_f32;
use glint_model::paths::{RelativeTo, into_text, shown_name};
use glint_model::store::ViewMode;
use glint_model::tiles::{Plan, Slot};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

/// How dim an item is that is the same in both panes.
pub(super) const SAME_OPACITY: f32 = diff::SAME_OPACITY;

/// A listener made by the grid for its tiles' elements: they get the tile's index with the event.
pub(super) type Handler<E> = Rc<dyn Fn(&E, &mut Window, &mut App)>;

/// The shapes that photos are laid out by.
pub(super) struct Shapes {
    /// The items whose shapes are to be known.
    pub near: Range<usize>,
    /// They are being read, and nothing is shown for that moment.
    pub are_read: bool,
}

/// Everything the visible tiles need, gathered when the grid renders.
pub(super) struct Frame {
    pub rows: crate::explorer::Rows,
    /// How the grid behaves.
    pub habits: Habits,
    pub selection: crate::explorer::Selection,
    /// The item the keyboard is on.
    pub focus: Option<PathBuf>,
    /// In the pane the keyboard isn't acting on: the selection shows muted, as in an unfocused window.
    pub inactive: bool,
    /// Tiles selected just now, whose fill eases in, and the turn that animation belongs to.
    pub fresh: Arc<HashSet<PathBuf>>,
    pub fresh_turn: usize,
    pub flashed: Arc<HashSet<PathBuf>>,
    /// Cut to the clipboard: dim until pasted.
    pub cut: Arc<HashSet<PathBuf>>,
    /// Being dragged out of the window: dim until the drag is over.
    pub dragging: Option<Arc<HashSet<PathBuf>>>,
    /// The folder tile that files dragged over the grid would be dropped into.
    pub drop_tile: Option<PathBuf>,
    /// The folder they wait for to open: a bar fills along its foot.
    pub opening: Option<PathBuf>,
    /// Active File Lego recipe badge `(target_path, summary)` shown over `drop_tile`.
    pub drop_pill: Option<(PathBuf, String)>,
    /// A File Lego recipe that is arming on this tile's target `(target_path, turn)`: the ring filling around the
    /// badge.
    pub lego_arming: Option<(PathBuf, u64)>,
    /// What the tiles are: pictures over names, names in columns or cards.
    pub layout: ViewMode,
    pub tile: GridTile,
    /// The room there is for them, and the space around a tile in its cell.
    pub room: GridRoom,
    pub inset: f32,
    /// The square their thumbnails are asked for at: the tiles' own, but while the pane is being resized.
    pub square: f32,
    /// A name under every picture. Without, a name lies over the foot of its tile, and over a picture only while the
    /// tile is pointed at.
    pub names: bool,
    /// Where each tile lies.
    pub plan: Rc<Plan>,
    /// Which shapes are to be known, where the tiles are photos.
    pub shapes: Option<Shapes>,
    /// How far from the left edge the tiles begin in a mirrored window.
    pub edge: f32,
    /// Lines asked for before and after the visible ones, so that their thumbnails are in before they scroll in. None
    /// while the tiles' size is a guess, when nothing is asked for.
    pub beyond: Option<usize>,
    /// Where the folder is: items from many folders (search results, the Recycle Bin's) say where each is, under
    /// its name, and the Gallery's tiles are its photos alone.
    pub place: super::SortScope,
    /// The open folder's subfolders measured by "Folder sizes", by name (none for search results).
    pub sizes: Option<Arc<HashMap<String, u64>>>,
    /// The sizes are being measured now: a folder with none yet says "…".
    pub measuring: bool,
    /// How the items differ from the other pane's (compare panes): a pill on the thumbnail, the same ones faded.
    pub diffs: Option<Arc<Comparison>>,
    /// The folder that was searched: a result says where it is below it.
    pub scope: RelativeTo,
    pub lane: String,
    pub scale: f32,
    pub tokens: theme::Tokens,
    pub thumbs: Entity<Thumbnails>,
    /// What is in the folders, for their pictures; none while Settings has folders plain.
    pub covers: Option<Entity<FolderCovers>>,
    /// The tiles' tags, and what they are kept under (the tab's folder or search).
    pub facts: Entity<RowFacts>,
    pub facts_key: String,
    /// The tiles the tags were last asked for.
    pub asked: Rc<RefCell<Option<Asked>>>,
    pub viewer: EntityId,
    /// A fingerprint of the thumbnails last asked for, so the service is told only when the set changes.
    pub shown: Rc<Cell<u64>>,
    /// A tile drawn this frame has a picture still fading in: the grid draws again next frame.
    pub arriving: Cell<bool>,
    /// The scrub overlay of the video tile the pointer is on, and that tile's path.
    pub scrub: Option<(PathBuf, Entity<crate::components::preview::player::Scrub>)>,
    pub on_down: Handler<(usize, MouseDownEvent)>,
    /// The button went down on a tile's check box.
    /// A second click on a name, which renames the item.
    pub name_click: Entity<NameClick>,
    pub on_box: Handler<usize>,
    pub on_right_up: Handler<(usize, MouseUpEvent)>,
    pub on_hover: Handler<(usize, bool)>,
    /// A button went down on a group's head.
    pub on_head: Handler<(usize, HeadPart, MouseDownEvent)>,
    /// The rename box, drawn in place of the name of the item it is for.
    pub rename: Option<super::rename::RenameView>,
    /// What the folders read ahead hold (the one under the pointer, the one the keyboard is on): their tiles say it.
    pub peeks: Rc<Vec<crate::components::file_list::Peek>>,
    /// The window's rem, pixels.
    pub rem: f32,
    /// The list has just given way to the grid: each tile is on its way from its row, this far along.
    pub morph: Option<(crate::stage::Morph, f32)>,
    /// A few items came or went: the tiles are on their way to their places, this far along.
    pub settle: Option<(Rc<super::settle::Settle>, f32)>,
    /// What each tile painted last, for one that goes to be painted on its way out.
    pub painted: Painted,
}

/// What was last asked of the facts, so a frame that draws the same tiles asks nothing again.
pub(super) struct Asked {
    key: String,
    from: usize,
    to: usize,
    rows: usize,
    media: Media,
}

/// The name tiles are a hover group under: what shows only while the pointer is on a tile asks it.
const TILE_GROUP: &str = "file-tile";

/// Where an item is, in a list of items from many folders: a search result's folder (below `scope`), or the folder
/// a recycled one was deleted from.
pub(super) fn where_of(relative: &RelativeTo, entry: &FileEntry) -> String {
    // Shown as text.
    if is_recycled(entry) {
        entry.origin.as_deref().map(into_text).unwrap_or_default()
    } else {
        relative.of(&into_text(entry.path.as_path()))
    }
}

/// The size line under a tile: a file's size, a folder's where the listing has it (search results, the Recycle Bin) or
/// "Folder sizes" measured it, and "…" for a folder still being measured.
fn size_text(entry: &FileEntry, located: bool, sizes: Option<&HashMap<String, u64>>, measuring: bool) -> String {
    if entry.dir {
        let size = if located {
            (entry.size > 0).then_some(entry.size)
        } else {
            sizes.and_then(|sizes| sizes.get(&entry.name).copied())
        };
        return match size {
            Some(size) => format_size(size),
            None if measuring => "…".to_string(),
            None => String::new(),
        };
    }
    format_size(entry.size)
}

/// A file's kind and size on one line of its tooltip, set apart by the language's separator: "Text document · 2.0 KB".
fn kind_and_size(entry: &FileEntry) -> String {
    i18n::join(&[type_label(entry), format_size(entry.size)], i18n::Separator::Dot)
}

/// The text of a tile's tooltip, built when it is asked for.
fn tooltip_text(frame: &Frame, entry: &FileEntry) -> SharedString {
    let mut lines = vec![entry.name.clone()];
    if frame.place.located() && !frame.place.gallery() {
        let place = where_of(&frame.scope, entry);
        if !place.is_empty() {
            lines.push(if frame.place.recycled() {
                t!("deleted from {place}", place = place).to_string()
            } else {
                t!("in {place}", place = place).to_string()
            });
        }
    }
    if !entry.dir {
        lines.push(kind_and_size(entry));
    }
    let date = format_full_date(entry.modified);
    lines.push(if frame.place.recycled() {
        t!("Deleted {date}", date = date).to_string()
    } else {
        date
    });
    lines.join("\n").into()
}

/// The tiles that are seen from one distance along the way they scroll to another, each at its place in a content that
/// is `wide`. Also tells the thumbnail service what is on screen, and frees what it let go of from the GPU's atlas.
pub(super) fn drawn(
    frame: &Rc<Frame>,
    (from, to): (f32, f32),
    wide: f32,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let plan = &frame.plan;
    // A line that begins where the view ends is not in it.
    let to = to - HAIR;
    if let Some(beyond) = frame.beyond {
        let more = nearest_f32(beyond) * plan.line_size();
        let items = plan.seen(from - more, to + more);
        show_thumbnails(frame, items.clone(), cx);
        ask_tags(frame, items, cx);
    }
    release_images(window, frame.thumbs.update(cx, |thumbs, _| thumbs.take_evicted()));
    if frame.shapes.as_ref().is_some_and(|shapes| shapes.are_read) {
        return Vec::new();
    }
    let (rtl, flow) = (i18n::is_rtl(), plan.flow());
    let place = |slot: Slot| {
        let left = if rtl { wide - slot.x - slot.width } else { slot.x };
        Bounds::new(point(px(left), px(slot.y)), size(px(slot.width), px(slot.height)))
    };
    let mut tiles: Vec<AnyElement> = plan
        .heads_seen(from, to)
        .filter_map(|group| {
            let at = place(plan.head_from(group, from));
            Some(placed(head(frame, group)?, at).into_any_element())
        })
        .collect();
    for i in plan.seen(from, to) {
        let Some(entry) = frame.rows.get(i) else { break };
        let slot = plan.slot(i);
        let at = place(slot);
        let drawn = match frame.layout {
            ViewMode::Names => super::names::line(frame, i, entry, cx),
            ViewMode::Cards => super::cards::card(frame, i, entry, cx),
            ViewMode::Photos if photo::is_photo(frame, i, entry, cx) => photo::photo(frame, i, entry, cx),
            _ => tile(frame, i, entry, cx),
        };
        let cell = frame.painted.noted(i, drawn);
        let way = frame.settle.as_ref().and_then(|(settle, along)| settle.way(i, *along));
        tiles.push(match way {
            Some(way) => {
                let cell = cell.size_full().into_any_element();
                let size = size(slot.width, slot.height);
                placed(super::settle::drawn(cell, way, size, flow, rtl), at).into_any_element()
            }
            None => placed(cell, at).into_any_element(),
        });
    }
    // Pictures that have just come in are fading in over their icons: keep drawing until they are in.
    if frame.arriving.take() {
        window.request_animation_frame();
    }
    tiles
}

/// The head over the tiles of a group, as the list has it.
fn head(frame: &Frame, group: usize) -> Option<Div> {
    let header = super::pane::heads(&frame.rows)?.headers.get(group)?;
    let on_head = frame.on_head.clone();
    let closed = Some(frame.rows.is_closed(group));
    let line = group_header(header, group, closed, &frame.tokens, move |part, event, window, cx| {
        on_head(&(group, part, event.clone()), window, cx);
    });
    Some(div().overflow_hidden().child(line))
}

/// `drawn` at its place in the content.
fn placed<E: Styled>(drawn: E, at: Bounds<Pixels>) -> E {
    drawn
        .absolute()
        .left(at.origin.x)
        .top(at.origin.y)
        .w(at.size.width)
        .h(at.size.height)
}

/// Asks for the tags of the tiles in `items`, and for what a card says of a file (the ones on screen and those just
/// beyond), unless that is what was asked for last: reading them costs lookups, so a frame that draws the same tiles
/// asks nothing.
fn ask_tags(frame: &Frame, items: Range<usize>, cx: &mut App) {
    if items.is_empty() {
        return;
    }
    let (items, media) = match (frame.layout, frame.shapes.as_ref().map(|shapes| &shapes.near)) {
        (ViewMode::Cards, _) => (items, super::cards::media()),
        // Which shape they have, before they are in view.
        (_, Some(near)) => (items.start.min(near.start)..items.end.max(near.end), Media::All),
        _ => (items, Media::None),
    };
    let same = frame.asked.borrow().as_ref().is_some_and(|asked| {
        asked.key == frame.facts_key
            && asked.media == media
            && (asked.from, asked.to, asked.rows) == (items.start, items.end, frame.rows.len())
    });
    if same {
        return;
    }
    *frame.asked.borrow_mut() = Some(Asked {
        key: frame.facts_key.clone(),
        from: items.start,
        to: items.end,
        rows: frame.rows.len(),
        media,
    });
    let want = FactsWant {
        tags: true,
        media,
        ..FactsWant::default()
    };
    frame.facts.update(cx, |facts, cx| {
        facts.ask(&frame.facts_key, items.filter_map(|i| frame.rows.get(i)), &want, cx);
    });
}

impl Frame {
    /// The items among the rows `items`.
    fn items(&self, items: Range<usize>) -> impl Iterator<Item = &FileEntry> {
        items.filter_map(|i| self.rows.get(i))
    }

    /// Whether the picture of `entry` is asked for: its content where the tiles show it, else an icon of its own.
    pub(super) fn wants_picture(&self, entry: &FileEntry) -> bool {
        super::pane::pictured(self.layout, self.tile.thumb, self.rem) || has_own_icon(entry)
    }

    /// Whether a frame of the video `entry` is shown over its tile.
    fn scrubs(&self, entry: &FileEntry, cx: &App) -> bool {
        let over = self.scrub.as_ref().filter(|(path, _)| *path == entry.path);
        over.is_some_and(|(_, scrub)| scrub.read(cx).showing())
    }

    /// The square that the picture of `entry` is asked for at, which is item `i`.
    pub(super) fn square_of(&self, i: usize, entry: &FileEntry) -> f32 {
        super::photos::square_of(&self.plan, &self.room, i, entry).unwrap_or(self.square)
    }

    /// The size of the tile of item `i`. Among photos, a folder's is as high as their row.
    fn tile_of(&self, i: usize) -> GridTile {
        if !self.plan.has_photos() {
            return self.tile;
        }
        let slot = self.plan.slot(i);
        GridTile {
            // Its pixels are whole ones, so some are a pixel wider than others: their pictures are not.
            width: slot.width,
            ..self.room.tile_in(slot.width.min(slot.height), slot.height)
        }
    }

    /// The size its tiles' pictures are asked for at.
    fn print_size(&self) -> PrintSize {
        PrintSize {
            square: self.square,
            scale: self.scale,
        }
    }

    /// The files whose pictures stand in the folders among the rows `items`, as far as they are known.
    fn files_in_folders<'a>(&'a self, items: Range<usize>, cx: &'a App) -> impl Iterator<Item = &'a FileEntry> {
        let thumbs = self.thumbs.read(cx);
        let covers = self.covers.as_ref().map(|covers| covers.read(cx));
        self.items(items)
            .filter(|entry| entry.dir)
            .filter_map(move |folder| Some(covers?.files(folder, thumbs, self.print_size())))
            .flatten()
    }
}

/// Tells the thumbnail service which thumbnails the rows in `items` need, if that changed since the last frame: the
/// tiles' own, then those of the pictures that stand in the folders.
fn show_thumbnails(frame: &Frame, items: Range<usize>, cx: &mut App) {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    frame.lane.hash(&mut hasher);
    frame.square.to_bits().hash(&mut hasher);
    frame.scale.to_bits().hash(&mut hasher);
    for i in items.clone() {
        let Some(entry) = frame.rows.get(i) else { break };
        (&entry.path, entry.modified, entry.size).hash(&mut hasher);
        frame.square_of(i, entry).to_bits().hash(&mut hasher);
    }
    if let Some(covers) = &frame.covers {
        let folders = frame.items(items.clone()).filter(|entry| entry.dir);
        covers.update(cx, |covers, cx| covers.show(hasher.finish(), folders, cx));
    }
    for file in frame.files_in_folders(items.clone(), cx) {
        (&file.path, file.modified, file.size).hash(&mut hasher);
    }
    folder_icons().hash(&mut hasher);
    let fingerprint = hasher.finish();
    if frame.shown.get() == fingerprint {
        return;
    }
    frame.shown.set(fingerprint);
    let own = items
        .clone()
        .filter_map(|i| frame.rows.get(i).map(|entry| (entry, frame.square_of(i, entry))));
    let in_folders = frame.files_in_folders(items, cx).map(|entry| (entry, frame.square));
    let wants: Vec<Want> = own
        .chain(in_folders)
        .filter(|(entry, _)| frame.wants_picture(entry))
        .filter_map(|(entry, square)| Want::for_entry(entry, square, frame.scale))
        .collect();
    let (viewer, lane) = (frame.viewer, frame.lane.clone());
    frame
        .thumbs
        .update(cx, |thumbs, cx| thumbs.show(viewer, &lane, wants, cx));
}

/// How a tile is painted: the fills and the outline its state calls for.
pub(super) struct Paint {
    pub selected: bool,
    shown_focus: bool,
    fill: Fill,
    background: Hsla,
    border: Hsla,
    over: Hsla,
}

/// What fills a tile when it is neither plain nor just selected.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fill {
    Plain,
    /// The folder the files being dragged would go into.
    Dropping,
    /// Selected just now: the fill fades in.
    Easing,
}

impl Paint {
    /// Whether the files being dragged would go into the item.
    pub(super) fn dropping(&self) -> bool {
        self.fill == Fill::Dropping
    }

    pub(super) fn of(frame: &Frame, entry: &FileEntry) -> Paint {
        let t = &frame.tokens;
        let selected = frame.selection.contains(&entry.path);
        let focused = frame.focus.as_deref() == Some(entry.path.as_path());
        let shown_focus = focused && !frame.inactive;

        let dropping = frame.drop_tile.as_deref() == Some(entry.path.as_path());
        // Selected just now: the fill fades in (drawn first, under the tile's contents) instead of switching on.
        let easing =
            !frame.fresh.is_empty() && selected && !dropping && !frame.inactive && frame.fresh.contains(&entry.path);
        let fill = if dropping {
            Fill::Dropping
        } else if easing {
            Fill::Easing
        } else {
            Fill::Plain
        };
        let background = if easing {
            hsla(0., 0., 0., 0.)
        } else if dropping {
            // The folder the files would go into.
            t.primary.opacity(0.20)
        } else if selected {
            // Tinted with the accent; a quiet gray in the pane the keyboard isn't in.
            if frame.inactive {
                t.selected_inactive
            } else {
                t.selected
            }
        } else if frame.flashed.contains(&entry.path) {
            // Just arrived (created, pasted, dropped, renamed).
            t.primary.opacity(0.25)
        } else {
            hsla(0., 0., 0., 0.)
        };
        // The outline: strong on the folder files would go into and where the keyboard is when the selection doesn't
        // say (an item that isn't selected, or one of several); soft round everything selected.
        let border = if dropping || (shown_focus && (!selected || frame.selection.len() > 1)) {
            t.primary.opacity(0.85)
        } else if selected && !frame.inactive {
            t.primary.opacity(0.38)
        } else {
            hsla(0., 0., 0., 0.)
        };
        // What the pointer adds: a step up from wherever the tile is.
        let over = if selected && !frame.inactive {
            t.selected_hover
        } else {
            t.accent
        };
        Paint {
            selected,
            shown_focus,
            fill,
            background,
            border,
            over,
        }
    }
}

/// One tile.
fn tile(frame: &Rc<Frame>, i: usize, entry: &FileEntry, cx: &App) -> AnyElement {
    let t = &frame.tokens;
    let paint = Paint::of(frame, entry);
    let (selected, shown_focus) = (paint.selected, paint.shown_focus);
    let own = frame.tile_of(i);
    let thumb = own.thumb;

    let renaming = frame.rename.as_ref().filter(|rename| rename.path == entry.path);
    let plate = Plate::of(frame, i, entry, shown_focus || renaming.is_some(), cx);
    let (square, status, corners) = picture_square(frame, i, entry, thumb, plate, cx);
    let (square, seen, comment) = marks_corner(frame, i, entry, square, (plate, corners), cx);
    let square = scrub_and_lego(frame, i, entry, square, cx);

    let line = under_name(frame, entry);
    // A folder read ahead says what it holds on the line where a file says its size: while the pointer is on its
    // tile, and on the tile the keyboard is on. One whose size was measured keeps saying that.
    let peek = (entry.dir && line.is_empty())
        .then(|| frame.peeks.iter().find(|peek| peek.is_for(&entry.path)))
        .flatten()
        .map(|peek| peek.words.clone());

    let faded = faded(entry, &frame.cut, frame.dragging.as_deref());
    // The same in both panes: dimmer (`opacity-60`, which wins over the other dimming), unless selected.
    let faded = if !selected && status == Some(DiffStatus::Same) {
        Some(SAME_OPACITY)
    } else {
        faded
    };
    let name = entry.name.clone();
    let aria = marked_name(&name, seen.as_ref(), comment);
    let wash = seen.as_ref().and_then(|seen| pill_wash(seen, cx));
    let shown = shown_name(&name, entry.dir, frame.habits.extensions);
    let label = match plate {
        Plate::None => name_label(i, shown, renaming, wash, clicks_on(frame, &paint, entry), t),
        Plate::Shown | Plate::Pointed => {
            name_plate(i, shown, renaming, wash, (plate, clicks_on(frame, &paint, entry)), t)
        }
    };
    let renaming = renaming.is_some();

    let cell = div()
        // A cell of the row's grid; the tile inside is inset by 2 px (`m-0.5`).
        .w(px(own.width))
        .h_full()
        .flex_none()
        .p(space(0.5))
        .child(
            pointer_handlers(tile_box(frame, i, &paint, faded, aria, &line), frame, i, renaming)
                .flex()
                .flex_col()
                .items_center()
                .px(space(1.5))
                .pt(space(2.))
                .text_center()
                // The picture comes toward the eye under the pointer, and gives under a press (not with Windows'
                // animation effects off: it would jump).
                .child(
                    square
                        .id(("file-grid-picture", i))
                        .test_support()
                        .when(!cx.reduce_motion(), |picture| {
                            picture
                                .group_hover(TILE_GROUP, |style| style.paint_scale(theme::motion::LIFT))
                                .group_active(TILE_GROUP, |style| style.paint_scale(theme::motion::PRESS))
                        }),
                )
                .child(label)
                .when(frame.habits.check_boxes && !renaming, |tile| {
                    tile.child(corner_box(frame, i, entry, selected))
                })
                .when(frame.names, |tile| tile.child(peek_line(i, shown_focus, peek, line, t))),
        );
    let cell = hop_target(cell, frame, i, entry);
    // The list has just given way to the grid: the tile is on its way from its row, its picture out of the
    // row's.
    let flying = frame
        .morph
        .as_ref()
        .and_then(|(morph, along)| Some((morph.from(&entry.path, cx)?, *along)));
    match flying {
        Some((from, along)) => {
            let picture = (px(picture_top(frame.rem)), px(thumb));
            crate::stage::flown(cell, from, Some(picture), along).into_any_element()
        }
        None => cell.into_any_element(),
    }
}

/// The line under a tile's name: where the item is among items from many folders, else its size.
pub(super) fn under_name(frame: &Frame, entry: &FileEntry) -> String {
    let location = if frame.place.located() && !frame.place.gallery() {
        where_of(&frame.scope, entry)
    } else {
        String::new()
    };
    if location.is_empty() {
        size_text(entry, frame.place.located(), frame.sizes.as_deref(), frame.measuring)
    } else {
        location
    }
}

/// Hop mode (Alt+J): the tile in `cell` is a target, and a hint on it acts as a click on it.
pub(super) fn hop_target(cell: Div, frame: &Frame, i: usize, entry: &FileEntry) -> Div {
    crate::components::hop::mark(cell, || {
        let (on_down, path) = (frame.on_down.clone(), entry.path.clone());
        crate::components::hop::Mark::new(
            crate::components::hop::Kind::Tile,
            frame.viewer.as_u64(),
            entry.name.clone(),
            move |window, cx| {
                on_down(&(i, crate::components::hop::click(Point::default())), window, cx);
                // The pane is the keyboard's now; the item is the selection even if it was one of several.
                crate::explorer::explorer(cx).update(cx, |e, cx| e.select_only(Some(&path), cx));
            },
        )
    })
}

/// The check box at the tile's top corner, at the reading direction's start: on a selected tile, and on the one the
/// pointer is on.
pub(super) fn corner_box(frame: &Frame, i: usize, entry: &FileEntry, selected: bool) -> impl IntoElement + use<> {
    let on_box = frame.on_box.clone();
    let name = SharedString::from(entry.name.clone());
    let square = check_box(
        ("file-grid-check", i),
        name,
        selected,
        &frame.tokens,
        move |window, cx| {
            on_box(&i, window, cx);
        },
    )
    .absolute()
    .top(space(0.5))
    .size(rems(1.5));
    let square = if i18n::is_rtl() {
        square.right(space(0.5))
    } else {
        square.left(space(0.5))
    };
    square.when(!selected, |square| {
        square.opacity(0.).group_hover(TILE_GROUP, |square| square.opacity(1.))
    })
}

/// The pictures that stand in the folder `entry` now, the one in front first.
fn prints_in(frame: &Frame, entry: &FileEntry, cx: &App) -> Vec<Print> {
    let Some(covers) = frame.covers.as_ref().filter(|_| entry.dir) else {
        return Vec::new();
    };
    let thumbs = frame.thumbs.read(cx);
    let prints = covers
        .read(cx)
        .prints(entry, thumbs, frame.print_size(), cx.reduce_motion());
    if prints.iter().any(|print| print.out < 1.) {
        frame.arriving.set(true);
    }
    prints
}

/// The picture of a tile: Glint's own for a known folder or the thumbnail, with the badges that say how it differs, and
/// its cloud and lock marks. Also says how the item differs from the other pane's, and where the picture's corners are.
fn picture_square(
    frame: &Frame,
    i: usize,
    entry: &FileEntry,
    thumb: f32,
    plate: Plate,
    cx: &App,
) -> (Div, Option<DiffStatus>, Corners) {
    let look = frame.thumbs.read(cx).look_arriving(entry, thumb, frame.scale);
    if look.arriving() {
        frame.arriving.set(true);
    }
    let kind = kind_of(entry);
    let icon_px = (thumb * if entry.dir { FOLDER_FILLS } else { PAGE_FILLS }).round();
    let corners = corners(&look, entry.dir, thumb, icon_px, cx);
    let known = entry
        .dir
        .then(|| crate::explorer::explorer(cx).read(cx).known_id_of(&entry.path))
        .flatten();
    let framed = |picture: Div| {
        div()
            .relative()
            .flex_none()
            .size(px(thumb))
            .flex()
            .items_center()
            .justify_center()
            .child(picture.relative().top(lowered(true, thumb, icon_px, cx)))
    };
    let square = match (known, prints_in(frame, entry, cx).as_slice()) {
        // Documents, Pictures…: the folder in the place's own color, its sign on it.
        (Some(known), _) => framed(crate::art::known_folder(known, px(icon_px), cx)),
        // A folder with pictures in it: the first of them stand in its pocket, unless it has an icon of its own.
        (None, [front, behind @ ..]) if matches!(look, Look::Icon) => {
            let color = theme::kind_tone(kind, cx).color;
            let open = crate::art::folder_holding(px(icon_px), color, front, behind.first(), cx);
            framed(open).child(div().id(("file-grid-prints", i)).test_support().absolute().inset_0())
        }
        // A frame of the video stands in the picture's place while the pointer is on it: one of the two, never both.
        (None, []) if frame.scrubs(entry, cx) => framed(div()),
        (None, _) => thumbnail_square(&look, kind, thumb, icon_px, true, cx),
    };
    let (square, status) = badges(frame, i, entry, square, (plate, corners), cx);
    (square, status, corners)
}

/// How the item differs from the other pane's, over its picture, and its cloud and lock marks. Also says how it differs.
fn badges(
    frame: &Frame,
    i: usize,
    entry: &FileEntry,
    mut square: Div,
    (plate, corners): (Plate, Corners),
    cx: &App,
) -> (Div, Option<DiffStatus>) {
    let t = &frame.tokens;
    let status = frame.diffs.as_ref().and_then(|diffs| diffs.status(entry));
    if let Some(badge) = status.and_then(diff::diff_badge) {
        let pill = diff::badge_element(("file-grid-diff", i), &entry.name, &badge, cx);
        square = square.child(top_badge(pill, t));
    }
    if let Some(state) = cloud_state(entry) {
        square = square.child(corner_mark(i, "cloud", cloud_mark(state, t), (plate, corners), cx));
    }
    if is_locked(entry) {
        square = square.child(corner_mark(i, "lock", lock_mark(entry, t), (plate, corners), cx));
    }
    (square, status)
}

/// The item's tags, label and comment: the dots and the note on the picture's corner. Also gives the marks the name
/// is drawn and spoken with.
fn marks_corner<'a>(
    frame: &'a Frame,
    i: usize,
    entry: &FileEntry,
    mut square: Div,
    (plate, corners): (Plate, Corners),
    cx: &'a App,
) -> (Div, Option<Shown>, Option<&'a str>) {
    let t = &frame.tokens;
    // The item's tags, as the list's rows show them: small colored dots, on the thumbnail's bottom corner at the
    // reading direction's start (the cloud and lock marks are at its end).
    // Marks not read yet draw nothing; a label is the pill under the name, a comment the note beside the dots.
    let marks = frame.facts.read(cx).marks_of(&frame.facts_key, &entry.path);
    let seen = marks.map(|marks| shown(&crate::state::settings(cx).labels, marks));
    let comment = marks
        .and_then(|marks| marks.comment.as_deref())
        .filter(|c| !c.trim().is_empty());
    // In a block, because `dots` borrows from `seen`, which is returned.
    {
        let dots = seen
            .as_ref()
            .and_then(|seen| tag_dots(("file-grid-tags", i), &seen.tags, cx));
        let note = comment.map(|comment| note_mark(i, comment, t));
        if dots.is_some() || note.is_some() {
            let mark = div()
                .flex()
                .items_center()
                .gap(space(0.5))
                .children(dots)
                .children(note);
            square = square.child(on_corner(mark, i18n::is_rtl(), (plate, corners), cx));
        }
    }
    (square, seen, comment)
}

/// File Lego: the ring filling while the pointer dwells on this tile, then the pill saying what the drop does.
pub(super) fn lego_badge(frame: &Frame, i: usize, entry: &FileEntry, cx: &App) -> Option<AnyElement> {
    let (turn, words) = match (&frame.lego_arming, &frame.drop_pill) {
        (Some((path, turn)), _) if *path == entry.path => (*turn, None),
        (_, Some((path, words))) if *path == entry.path => (0, Some(SharedString::from(words.clone()))),
        _ => return None,
    };
    let id = ("file-grid-lego-pill", i);
    Some(crate::components::file_list::lego::badge(
        id,
        turn,
        words,
        &frame.tokens,
        cx,
    ))
}

/// The video's scrub overlay and File Lego's badge, over the picture.
fn scrub_and_lego(frame: &Frame, i: usize, entry: &FileEntry, mut square: Div, cx: &App) -> Div {
    if let Some((_, over)) = frame.scrub.as_ref().filter(|(path, _)| *path == entry.path) {
        square = square.child(over.clone());
    }
    // Over the picture's bottom edge, so it never moves a name.
    if let Some(badge) = lego_badge(frame, i, entry, cx) {
        square = square.child(
            div()
                .absolute()
                .bottom(space(1.))
                .left(space(1.))
                .right(space(1.))
                .flex()
                .justify_center()
                .child(badge),
        );
    }
    square
}

/// Where a tile's name is when it has no line of its own under the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Plate {
    /// It has a line of its own.
    None,
    /// On a plate over the tile's foot: the item isn't known by its picture (a folder, a file with an icon, its own
    /// or its kind's), or the keyboard is on it.
    Shown,
    /// On that plate while the pointer is on the tile.
    Pointed,
}

impl Plate {
    /// The plate of `entry`'s tile; `told` when its name shows whatever its picture is.
    fn of(frame: &Frame, i: usize, entry: &FileEntry, told: bool, cx: &App) -> Plate {
        if frame.names {
            return Plate::None;
        }
        let thumbs = frame.thumbs.read(cx);
        let pictured = !entry.dir
            && !has_own_icon(entry)
            && (frame.scrubs(entry, cx)
                || thumbs.is_coming(entry, frame.square_of(i, entry), frame.scale)
                || !matches!(thumbs.look(entry, frame.tile_of(i).thumb, frame.scale), Look::Icon));
        if pictured && !told {
            Plate::Pointed
        } else {
            Plate::Shown
        }
    }

    /// How far the marks on the picture's bottom corners are from its edge: over a plate that is there to stay.
    fn foot(self) -> Rems {
        match self {
            Plate::None | Plate::Pointed => space(1.),
            Plate::Shown => space(4.),
        }
    }
}

/// What hears a second click on a name, and the item it renames.
pub(super) type Clicks<'a> = Option<(&'a Entity<NameClick>, &'a Path)>;

/// The name of `entry` listens for a second click where it is all that is selected, in the pane the keyboard is in.
pub(super) fn clicks_on<'a>(frame: &'a Frame, paint: &Paint, entry: &'a FileEntry) -> Clicks<'a> {
    let only_one = paint.selected && paint.shown_focus && frame.selection.len() == 1;
    only_one.then_some((&frame.name_click, entry.path.as_path()))
}

/// `name`, listening to the `clicks` on it.
pub(super) fn with_clicks<E: InteractiveElement>(name: E, clicks: Clicks) -> E {
    match clicks {
        Some((click, path)) => NameClick::on(click, path, name),
        None => name,
    }
}

/// The name on a plate over the foot of its tile, on one line, or the box that renames it.
fn name_plate(
    i: usize,
    name: &str,
    renaming: Option<&super::rename::RenameView>,
    wash: Option<Hsla>,
    (plate, clicks): (Plate, Clicks),
    t: &theme::Tokens,
) -> AnyElement {
    let foot = div().absolute().bottom(space(1.)).left(space(1.)).right(space(1.));
    if let Some(rename) = renaming {
        return foot.child(super::rename::box_element(rename, t)).into_any_element();
    }
    let name = div()
        .max_w_full()
        .px(space(1.))
        .rounded(theme::size::RADIUS_SM)
        .when_some(wash, Styled::bg)
        .text_size(theme::size::XS)
        .line_height(rems(1.))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .child(isolate(name.to_string()));
    foot.flex()
        .justify_center()
        .child(
            div()
                .id(("file-grid-plate", i))
                .test_support()
                .min_w_0()
                .max_w_full()
                .rounded(theme::size::RADIUS_SM)
                .bg(t.popover.opacity(0.92))
                .text_color(t.popover_foreground)
                .child(with_clicks(name, clicks)),
        )
        .when(plate == Plate::Pointed, |foot| {
            foot.opacity(0.).group_hover(TILE_GROUP, |style| style.opacity(1.))
        })
        .into_any_element()
}

/// The name under the thumbnail, or the box that renames it.
fn name_label(
    i: usize,
    name: &str,
    renaming: Option<&super::rename::RenameView>,
    wash: Option<Hsla>,
    clicks: Clicks,
    t: &theme::Tokens,
) -> AnyElement {
    match renaming {
        Some(rename) => super::rename::box_element(rename, t).into_any_element(),
        // A label is the name's ground: a pill hugging its lines, under the tile's own fill.
        None => match wash {
            Some(wash) => div()
                .mt(space(1.5))
                .w_full()
                .flex()
                .justify_center()
                .child(
                    with_clicks(two_lines(isolate(name.to_string())), clicks)
                        .id(("file-grid-pill", i))
                        .test_support()
                        .min_w_0()
                        .max_w_full()
                        .px(space(1.))
                        .rounded(theme::size::RADIUS_SM)
                        .bg(wash),
                )
                .into_any_element(),
            None => with_clicks(two_lines(isolate(name.to_string())), clicks)
                .mt(space(1.5))
                .w_full()
                .into_any_element(),
        },
    }
}

/// A name on the two lines a tile has for it. A longer one ends in "…": without it, all that is left would go on the
/// second line, which is centered, and be cut off at both ends.
pub(super) fn two_lines(name: impl IntoElement) -> Div {
    div()
        .text_size(theme::size::XS)
        .line_height(rems(1.))
        .text_ellipsis()
        .line_clamp(2)
        .overflow_hidden()
        .child(name)
}

/// The tile's box: its look for the state it is in, and what a screen reader says of it. How its content stands in it
/// is the caller's to say.
pub(super) fn tile_box(
    frame: &Frame,
    i: usize,
    paint: &Paint,
    faded: Option<f32>,
    aria: String,
    line: &str,
) -> impl Styled + StatefulInteractiveElement + ParentElement + IntoElement + FluentBuilder + use<> {
    let t = &frame.tokens;
    let Paint {
        selected,
        fill,
        background,
        border,
        over,
        ..
    } = *paint;
    option(frame, i, paint, aria, line)
        .rounded(theme::size::RADIUS_LG)
        .border_1()
        .border_color(border)
        .bg(background)
        .when(fill == Fill::Easing, |tile| {
            tile.child(crate::components::file_list::calm::easing_fill(
                ("file-grid-select", (frame.fresh_turn << 24) | i),
                t.selected,
                theme::size::RADIUS_LG,
            ))
        })
        .when(fill == Fill::Dropping && frame.opening.is_some(), |tile| {
            tile.child(spring_bar("file-grid-spring", t.primary))
        })
        .when(!(fill == Fill::Dropping || selected && frame.inactive), |tile| {
            tile.hover(move |hover| hover.bg(over))
        })
        .when_some(faded, Styled::opacity)
}

/// The box of a tile as a screen reader hears of it, with no look of its own.
fn option(
    frame: &Frame,
    i: usize,
    paint: &Paint,
    aria: String,
    line: &str,
) -> impl Styled + StatefulInteractiveElement + ParentElement + IntoElement + FluentBuilder + use<> {
    div()
        .id(("file-grid-tile", i))
        .role(Role::ListBoxOption)
        .aria_label(aria)
        .aria_description(line.to_string())
        .aria_selected(paint.selected)
        .aria_position_in_set(i + 1)
        .aria_size_of_set(frame.rows.len())
        .when(paint.shown_focus, StatefulInteractiveElement::aria_active_descendant)
        .test_support()
        .group(TILE_GROUP)
        .relative()
        .size_full()
        .min_w_0()
}

/// What the pointer does on a tile: presses, hover and the tooltip.
pub(super) fn pointer_handlers<T: StatefulInteractiveElement + FluentBuilder>(
    tile: T,
    frame: &Rc<Frame>,
    i: usize,
    renaming: bool,
) -> T {
    let on_down = frame.on_down.clone();
    let on_down_right = frame.on_down.clone();
    let on_down_middle = frame.on_down.clone();
    let on_up = frame.on_right_up.clone();
    let on_hover = frame.on_hover.clone();
    let tip_frame = frame.clone();
    tile.on_mouse_down(MouseButton::Left, move |event, window, cx| {
        cx.stop_propagation();
        on_down(&(i, event.clone()), window, cx);
    })
    .window_control_area(WindowControlArea::DragOut)
    .on_mouse_down(MouseButton::Right, move |event, window, cx| {
        cx.stop_propagation();
        on_down_right(&(i, event.clone()), window, cx);
    })
    .on_mouse_down(MouseButton::Middle, move |event, window, cx| {
        cx.stop_propagation();
        on_down_middle(&(i, event.clone()), window, cx);
    })
    .on_mouse_up(MouseButton::Right, move |event, window, cx| {
        cx.stop_propagation();
        on_up(&(i, event.clone()), window, cx);
    })
    // Resting on any tile finds out about its item for the menu; hovering a folder also reads it ahead, and
    // a video gets its scrub overlay.
    .on_hover(move |hovered, window, cx| on_hover(&(i, *hovered), window, cx))
    // Not over the box being typed in.
    .when(!renaming, |tile| {
        tile.tooltip(move |window, cx| {
            let text = tip_frame
                .rows
                .get(i)
                .map(|entry| tooltip_text(&tip_frame, entry))
                .unwrap_or_default();
            tooltip_under(text, window, cx)
        })
    })
}

/// The line under the name: what a folder read ahead holds, or the size or place.
fn peek_line(i: usize, shown_focus: bool, peek: Option<SharedString>, line: String, t: &theme::Tokens) -> AnyElement {
    let under = div()
        .h(space(4.))
        .w_full()
        .flex_none()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .text_size(theme::size::XXS)
        .text_color(t.muted_foreground);
    match peek {
        Some(words) => {
            let under = under
                .id(("file-grid-peek", i))
                .role(Role::Note)
                .aria_label(words.clone())
                .test_support()
                .child(crate::kit::rtl_line(words));
            if shown_focus {
                under
            } else {
                under.opacity(0.).group_hover(TILE_GROUP, |style| style.opacity(1.))
            }
            .into_any_element()
        }
        None => under.child(line).into_any_element(),
    }
}

/// What a screen reader says of a tile: its name, then its label, tags and the comment's first line, when it has them.
pub(super) fn marked_name(name: &str, seen: Option<&Shown>, comment: Option<&str>) -> String {
    let label = seen
        .and_then(|seen| seen.label.as_deref())
        .map(|label| t!("label {name}", name = label));
    let tags = seen
        .filter(|seen| !seen.tags.is_empty())
        .map(|seen| t!("tags {list}", list = i18n::list(&seen.tags)));
    let comment = comment
        .and_then(|c| c.lines().map(str::trim).find(|l| !l.is_empty()))
        .map(|first| t!("comment: {first}", first = first));
    let parts = [
        name,
        label.as_deref().unwrap_or_default(),
        tags.as_deref().unwrap_or_default(),
        comment.as_deref().unwrap_or_default(),
    ];
    i18n::join(&parts, i18n::Separator::Comma)
}

/// The fill of a label's pill: the label's own color washed by `theme::label_wash`, or for a label this PC lacks the
/// color its name gets as a tag, at the same strength.
pub(super) fn pill_wash(seen: &Shown, cx: &App) -> Option<Hsla> {
    let name = seen.label.as_deref()?;
    let own = seen
        .place
        .and_then(|place| crate::state::settings(cx).labels.get(place));
    Some(match own {
        Some(label) => theme::label_wash(label.color),
        None => Hsla {
            a: theme::label_wash(0).a,
            ..tag_color(name)
        },
    })
}

/// The small note beside a tile's dots: a comment is there, its words in the tooltip.
pub(super) fn note_mark(i: usize, comment: &str, t: &theme::Tokens) -> impl IntoElement {
    let tip = SharedString::from(glint_model::marks::comment_brief(comment).into_owned());
    div()
        .id(("file-grid-note", i))
        .role(Role::Image)
        .aria_label(t!("Comment"))
        .aria_description(tip.clone())
        .test_support()
        .flex_none()
        .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
        .child(
            icon(IconName::StickyNote)
                .size(rems(0.75))
                .text_color(t.muted_foreground),
        )
}

/// How far below its cell's top a tile's picture starts, in pixels: the cell's inset, the tile's border and its
/// padding.
pub(super) fn picture_top(rem: f32) -> f32 {
    rem * 0.625 + 1.
}

/// How dim a tile is drawn, if at all: hidden and cut items are dim, as Explorer does (`opacity-55`); the ones being
/// dragged out of the window dimmer (`opacity-45`).
pub(super) fn faded(entry: &FileEntry, cut: &HashSet<PathBuf>, dragging: Option<&HashSet<PathBuf>>) -> Option<f32> {
    if dragging.is_some_and(|paths| paths.contains(&entry.path)) {
        Some(0.45)
    } else if is_hidden(entry) || cut.contains(&entry.path) {
        Some(0.55)
    } else {
        None
    }
}

/// What a corner mark shows: its icon, color and the words a screen reader says.
pub(super) struct Mark {
    glyph: IconName,
    color: Hsla,
    label: SharedString,
}

/// File Explorer's marks for cloud files' states.
pub(super) fn cloud_mark(state: CloudState, t: &theme::Tokens) -> Mark {
    match state {
        CloudState::Online => Mark {
            glyph: IconName::Cloud,
            color: t.primary,
            label: t!("Available when online"),
        },
        CloudState::Local => Mark {
            glyph: IconName::CircleCheck,
            color: t.success,
            label: t!("Available on this device"),
        },
        CloudState::Kept => Mark {
            glyph: IconName::CircleCheck,
            color: t.success,
            label: t!("Always available on this device"),
        },
        CloudState::Pending => Mark {
            glyph: IconName::RefreshCw,
            color: t.primary,
            label: t!("Sync pending"),
        },
    }
}

/// A key for a password, or a crossed-out file for what Glint can't read.
pub(super) fn lock_mark(entry: &FileEntry, t: &theme::Tokens) -> Mark {
    let password = entry.attrs & glint_model::entries::attr::ENCRYPTED != 0;
    Mark {
        glyph: if password { IconName::KeyRound } else { IconName::FileX },
        color: t.warning,
        label: if password {
            t!("Password-protected")
        } else {
            t!("Compressed in a way Glint can't read")
        },
    }
}

/// The diff badge's pill over the thumbnail's top corner at the reading direction's end (`top-0.5 end-0.5`), on the
/// background so it reads over any picture.
fn top_badge(pill: impl IntoElement, t: &theme::Tokens) -> Div {
    let corner = div()
        .absolute()
        .top(space(0.5))
        .rounded(theme::size::RADIUS_SM)
        .bg(t.background.opacity(0.9))
        .child(pill);
    // End is the right in English and the left in Arabic.
    if i18n::is_rtl() {
        corner.left(space(0.5))
    } else {
        corner.right(space(0.5))
    }
}

/// A small mark on the thumbnail's bottom corner at the reading direction's end.
fn corner_mark(i: usize, what: &'static str, mark: Mark, at: (Plate, Corners), cx: &App) -> impl IntoElement + use<> {
    on_corner(sign(i, what, mark, rems(1.)), !i18n::is_rtl(), at, cx)
}

/// `mark` alone, `side` wide.
pub(super) fn sign(i: usize, what: &'static str, mark: Mark, side: Rems) -> impl IntoElement {
    div()
        .id((SharedString::from(format!("file-grid-{what}")), i))
        .role(Role::Image)
        .aria_label(mark.label)
        .test_support()
        .flex_none()
        .size(side)
        .child(icon(mark.glyph).size(side).text_color(mark.color))
}

/// Puts `mark` on the lower corner of a tile's picture at its `right` or its left, and over the plate of the name that
/// is there to stay. It stands on a chip of its own: a green dot would be lost on a green page.
fn on_corner(mark: impl IntoElement, right: bool, (plate, corners): (Plate, Corners), cx: &App) -> Div {
    let chip = row()
        .p(space(0.5))
        .rounded_full()
        .bg(theme::tokens(cx).background)
        .shadow(theme::elevation::raised(cx))
        .child(mark);
    let corner = div().absolute().bottom(px(corners.foot)).pb(plate.foot()).child(chip);
    if right {
        corner.right(px(corners.side)).pr(space(1.))
    } else {
        corner.left(px(corners.side)).pl(space(1.))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::fake::{file, folder};

    /// A file's kind and size are set apart by the separator the language words, not by a " · " written in the code.
    #[test]
    fn a_files_kind_and_size_are_set_apart_by_the_languages_separator() {
        use glint_model::i18n::{Language, speaking};
        let entry = file("C:\\x", "a.txt", 2048, 1);
        let said = |language| speaking(language, || kind_and_size(&entry));
        assert_eq!(said(Language::En), format!("{} · 2.0 KB", type_label(&entry)));
        let apart = speaking(Language::Pseudo, || {
            i18n::join(&[type_label(&entry), "2.0 KB".to_string()], i18n::Separator::Dot)
        });
        assert_eq!(said(Language::Pseudo), apart);
    }

    #[test]
    fn cut_hidden_and_dragged_tiles_are_dimmed_by_how_much_the_web_app_dimmed_them() {
        let plain = file("C:\\x", "a.txt", 1, 1);
        let hidden = crate::explorer::fake::hidden("C:\\x", "h.txt");
        let none = HashSet::new();
        let only = |entry: &FileEntry| HashSet::from([entry.path.clone()]);
        assert_eq!(faded(&plain, &none, None), None);
        assert_eq!(faded(&hidden, &none, None), Some(0.55));
        assert_eq!(faded(&plain, &only(&plain), None), Some(0.55), "cut");
        // Being dragged out is dimmer than hidden or cut, whichever else it is.
        assert_eq!(faded(&plain, &none, Some(&only(&plain))), Some(0.45));
        assert_eq!(faded(&hidden, &only(&hidden), Some(&only(&hidden))), Some(0.45));
        // Another item being dragged doesn't dim this one.
        assert_eq!(faded(&plain, &none, Some(&only(&hidden))), None);
    }

    #[test]
    fn a_recycled_item_says_where_it_was_deleted_from() {
        let mut entry = file("C:\\bin", "a.txt", 1, 1);
        entry.attrs |= glint_model::entries::attr::RECYCLED;
        entry.origin = Some("C:\\Users\\me\\docs".into());
        assert_eq!(where_of(&RelativeTo::new(""), &entry), "C:\\Users\\me\\docs");
    }

    #[test]
    fn a_folders_size_shows_only_where_the_listing_has_it() {
        let mut dir = folder("C:\\x", "d");
        assert_eq!(size_text(&dir, false, None, false), "");
        assert_eq!(size_text(&dir, true, None, false), "");
        dir.size = 2048;
        assert_eq!(size_text(&dir, false, None, false), "");
        assert_eq!(size_text(&dir, true, None, false), "2.0 KB");
        assert_eq!(size_text(&file("C:\\x", "a", 1024, 1), false, None, false), "1.0 KB");
    }

    #[test]
    fn a_folder_measured_here_shows_its_size_and_one_being_measured_shows_an_ellipsis() {
        let dir = folder("C:\\x", "d");
        let measured = HashMap::from([("d".to_string(), 3 * 1024u64)]);
        assert_eq!(size_text(&dir, false, Some(&measured), false), "3.0 KB");
        assert_eq!(
            size_text(&dir, false, Some(&measured), true),
            "3.0 KB",
            "a size it has stays"
        );
        let other = folder("C:\\x", "other");
        assert_eq!(size_text(&other, false, Some(&measured), true), "…");
        assert_eq!(size_text(&other, false, Some(&measured), false), "");
        assert_eq!(size_text(&file("C:\\x", "a", 1024, 1), false, None, true), "1.0 KB");
    }
}
