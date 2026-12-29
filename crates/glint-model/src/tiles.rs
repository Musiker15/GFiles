//! Where the tiles of a folder lie: in rows that scroll down, or in columns that scroll sideways, in one piece or in
//! groups, each under a head of its own. Kept free of the app so it can be tested on its own.
//!
//! A [`Plan`] is made once for some rows and a room. After that every question costs a search among the groups at
//! most, never a walk over the items: a folder can have a hundred thousand of them.
//!
//! Photos stand side by side in their own shapes instead, each group a [`Wall`]: there every line has a height of its own
//! and as many tiles as fill it.
//!
//! A line is a row of tiles, or a column where they fill columns. "Along" is a distance in the direction the tiles
//! scroll, from the start of the content.

use crate::grid::{Move, Point};
use crate::num::{nearest_f32, nearest_f64, saturating_usize};
use crate::wall::{Shape, Wall, WallRoom};
use std::ops::Range;
use std::sync::Arc;

/// How the tiles follow each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    /// Row after row, scrolled down.
    Across,
    /// Column after column, scrolled sideways.
    Down,
}

/// The room one tile takes, its gaps included, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cell {
    /// How wide it is.
    pub width: f32,
    /// How tall it is.
    pub height: f32,
}

/// A place in the content, in pixels from its start edge and its top.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slot {
    /// From the start edge: the left one, or the right one in a mirrored window.
    pub x: f32,
    /// From the top of the content, scrolled part included.
    pub y: f32,
    /// Its width.
    pub width: f32,
    /// Its height.
    pub height: f32,
}

/// Items that lie together, from the first of them to the next group's.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Group {
    /// Its first item.
    first: usize,
    /// Its first line, counted over all groups.
    line: usize,
}

/// The photos of a group.
#[derive(Debug, Clone, PartialEq)]
struct Photos {
    /// Where the group begins along the way, its head included.
    start: f32,
    wall: Arc<Wall>,
}

/// What stays where it is in the view while the tiles are laid out anew.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Held {
    /// The line that an item is in, by its middle: how far into the view that is.
    Middle(usize, f32),
    /// The place at the front of the view ([`Plan::place`]).
    Front(f32),
}

/// Where every tile lies.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    flow: Flow,
    cell: Cell,
    /// The room across the lines, for the heads over rows.
    across: f32,
    /// The space at the start and the end of the content's width.
    pad: f32,
    /// A head's height: 0 without groups.
    head: f32,
    /// Tiles to a line.
    per: usize,
    count: usize,
    /// How many lines there are.
    lines: usize,
    /// At least one, which has no head when nothing is grouped.
    groups: Vec<Group>,
    /// The photos of each group; none where all tiles have the size of the cell.
    photos: Vec<Photos>,
}

/// A size that can be divided by.
fn at_least_one(side: f32) -> f32 {
    // `max` answers with the other number where one is none.
    side.max(1.0)
}

/// How many times `side` goes into `room`: once at the least.
fn fits(room: f32, side: f32) -> usize {
    // A hair more, so that a share of the room isn't lost to its rounding.
    saturating_usize(((room / side) + 0.001).floor().max(1.0))
}

impl Plan {
    /// `count` tiles of `cell` in a `room` as wide and as tall as that, `pad` in from either side. `groups` are the
    /// first items of the groups, in order (none: nothing is grouped; the same twice: the first of the two shows none), and `head` is how tall what stands over each
    /// of them is.
    #[must_use]
    pub fn new(flow: Flow, cell: Cell, room: (f32, f32), pad: f32, head: f32, count: usize, groups: &[usize]) -> Self {
        let cell = Cell {
            width: at_least_one(cell.width),
            height: at_least_one(cell.height),
        };
        let head = if groups.is_empty() { 0.0 } else { head.max(0.0) };
        let across = (room.0 - 2.0 * pad).max(0.0);
        let per = match flow {
            Flow::Across => fits(across, cell.width),
            Flow::Down => fits(room.1 - head, cell.height),
        };
        let mut lines = 0;
        let firsts = if groups.is_empty() { &[0][..] } else { groups };
        let ends = firsts.iter().skip(1).copied().chain([count]);
        let groups = firsts
            .iter()
            .zip(ends)
            .map(|(&first, end)| {
                let group = Group { first, line: lines };
                let own = end.saturating_sub(first).div_ceil(per);
                // A closed group has nothing under its head, which has a column to itself where they stand side by side.
                let least = usize::from(flow == Flow::Down && head > 0.0);
                lines += own.max(least);
                group
            })
            .collect();
        Self {
            flow,
            cell,
            across,
            pad,
            head,
            per,
            count,
            lines,
            groups,
            photos: Vec::new(),
        }
    }

    /// Photos in `shapes`, side by side in rows as `room` has them, `pad` in from either side, with `groups` and `head` as
    /// [`new`](Self::new) has them. A group begins a new row at the item that `splits` has for it, counted from its first.
    /// What is as it was in `before` is taken from it.
    #[must_use]
    pub fn of_photos(
        shapes: &[Shape],
        room: WallRoom,
        pad: f32,
        head: f32,
        (groups, splits): (&[usize], &[usize]),
        before: Option<&Self>,
    ) -> Self {
        let count = shapes.len();
        let head = if groups.is_empty() { 0.0 } else { head.max(0.0) };
        let firsts = if groups.is_empty() { &[0][..] } else { groups };
        let ends = firsts.iter().skip(1).copied().chain([count]);
        let (mut lines, mut start) = (0, 0.0);
        let mut plan = Self {
            flow: Flow::Across,
            cell: room.usual(),
            across: room.width(),
            pad,
            head,
            per: room.usual_in_a_row(),
            count,
            lines: 0,
            groups: Vec::with_capacity(firsts.len()),
            photos: Vec::with_capacity(firsts.len()),
        };
        for (nth, (&first, end)) in firsts.iter().zip(ends).enumerate() {
            let was = before.and_then(|before| before.photos.get(nth)).map(|was| &*was.wall);
            let own = shapes.get(first..end).unwrap_or_default();
            let wall = Wall::of(own, splits.get(nth).copied().unwrap_or(0), room, was);
            plan.groups.push(Group { first, line: lines });
            lines += wall.rows();
            let next = start + nearest_f64(head) + nearest_f64(wall.height());
            plan.photos.push(Photos {
                start: nearest_f32(start),
                wall: Arc::new(wall),
            });
            start = next;
        }
        plan.lines = lines;
        plan
    }

    /// How many tiles there are.
    #[must_use]
    pub fn count(&self) -> usize {
        self.count
    }

    /// Whether they are photos, each in its own shape.
    #[must_use]
    pub fn has_photos(&self) -> bool {
        !self.photos.is_empty()
    }

    /// The square to ask for the picture of the photo `item` at. None where all tiles are alike.
    #[must_use]
    pub fn square(&self, item: usize) -> Option<f32> {
        let group = self.group_of(item);
        let wall = &self.photos.get(group)?.wall;
        let cell = wall.cell(item.checked_sub(self.groups[group].first)?)?;
        Some(wall.room().square(&cell))
    }

    /// The items that move when the shape of one in `items` becomes known: those laid out together with it.
    #[must_use]
    pub fn laid_with(&self, items: Range<usize>) -> Range<usize> {
        let Some(last) = items
            .end
            .checked_sub(1)
            .filter(|_| self.has_photos() && !items.is_empty())
        else {
            return items;
        };
        let around = |item: usize| {
            let group = self.group_of(item);
            let first = self.groups[group].first;
            let with = self.photos[group].wall.laid_with(item - first..item - first + 1);
            first + with.start..first + with.end
        };
        around(items.start).start..around(last).end
    }

    /// Which way the tiles run.
    #[must_use]
    pub fn flow(&self) -> Flow {
        self.flow
    }

    /// The room one tile takes, or one with a photo of the usual shape.
    #[must_use]
    pub fn cell(&self) -> Cell {
        self.cell
    }

    /// Tiles to a line: one at the least. Of photos, as many as go to one that has only usual ones.
    #[must_use]
    pub fn per_line(&self) -> usize {
        self.per
    }

    /// How many lines there are.
    #[must_use]
    pub fn lines(&self) -> usize {
        self.lines
    }

    /// How thick a line is along the way the tiles scroll. Those of photos are about as thick as this.
    #[must_use]
    pub fn line_size(&self) -> f32 {
        match self.flow {
            Flow::Across => self.cell.height,
            Flow::Down => self.cell.width,
        }
    }

    /// How long the content is along the way it scrolls.
    #[must_use]
    pub fn length(&self) -> f32 {
        if let Some(last) = self.photos.last() {
            return last.start + self.head + last.wall.height();
        }
        let lines = nearest_f32(self.lines) * self.line_size();
        match self.flow {
            Flow::Across => lines + nearest_f32(self.groups.len()) * self.head,
            Flow::Down => lines + 2.0 * self.pad,
        }
    }

    /// The number of the group `item` is in.
    fn group_of(&self, item: usize) -> usize {
        self.groups
            .partition_point(|group| group.first <= item)
            .saturating_sub(1)
    }

    /// The number of the group `line` is in.
    fn group_at_line(&self, line: usize) -> usize {
        self.groups
            .partition_point(|group| group.line <= line)
            .saturating_sub(1)
    }

    /// The items of a group.
    fn items(&self, group: usize) -> Range<usize> {
        let end = self.groups.get(group + 1).map_or(self.count, |next| next.first);
        self.groups[group].first..end
    }

    /// The line `item` is in, and where in it.
    fn line_and_place(&self, item: usize) -> (usize, usize) {
        let nth = self.group_of(item);
        let group = self.groups[nth];
        let within = item.saturating_sub(group.first);
        if let Some(photos) = self.photos.get(nth) {
            let (row, first) = photos
                .wall
                .line_of(within)
                .map_or((0, 0), |row| (row.number, row.items.start));
            return (group.line + row, within - first);
        }
        (group.line + within / self.per, within % self.per)
    }

    /// The items in `line`.
    fn items_in(&self, line: usize) -> Range<usize> {
        let group = self.group_at_line(line);
        let items = self.items(group);
        if let Some(row) = self.row(group, line) {
            return items.start + row.items.start..items.start + row.items.end;
        }
        let first = items.start + (line - self.groups[group].line.min(line)) * self.per;
        first.min(items.end)..(first + self.per).min(items.end)
    }

    /// The row of photos that is `line`, which is in `group`.
    fn row(&self, group: usize, line: usize) -> Option<crate::wall::Line> {
        let first = self.groups[group].line;
        self.photos.get(group)?.wall.line(line.checked_sub(first)?)
    }

    /// Where a group begins along the way, its head included.
    fn group_start(&self, group: usize) -> f32 {
        if let Some(photos) = self.photos.get(group) {
            return photos.start;
        }
        let lines = nearest_f32(self.groups[group].line) * self.line_size();
        match self.flow {
            Flow::Across => lines + nearest_f32(group) * self.head,
            Flow::Down => lines + self.pad,
        }
    }

    /// What the head over a line takes along the way.
    fn head_along(&self) -> f32 {
        match self.flow {
            Flow::Across => self.head,
            Flow::Down => 0.0,
        }
    }

    /// Where the tiles of `line` begin along the way.
    fn line_start(&self, line: usize) -> f32 {
        let group = self.group_at_line(line);
        if let Some(row) = self.row(group, line) {
            return self.group_start(group) + self.head + nearest_f32(row.top);
        }
        let within = nearest_f32(line - self.groups[group].line.min(line));
        self.group_start(group) + self.head_along() + within * self.line_size()
    }

    /// How thick `line` is along the way.
    fn thickness(&self, line: usize) -> f32 {
        self.row(self.group_at_line(line), line)
            .map_or_else(|| self.line_size(), |row| row.height)
    }

    /// From where to where `line` reaches along the way, with the head over it if it is the first of its group.
    fn extent(&self, line: usize) -> (f32, f32) {
        let start = self.line_start(line);
        let first = self.groups[self.group_at_line(line)].line == line;
        let head = if first { self.head_along() } else { 0.0 };
        // The first column begins with the space before it.
        let begins = if line == 0 && self.flow == Flow::Down {
            0.0
        } else {
            start - head
        };
        (begins, start + self.thickness(line))
    }

    /// The last group that begins at `along` or before it, or the first.
    fn group_before(&self, along: f32) -> usize {
        let (mut low, mut high) = (0, self.groups.len());
        while high - low > 1 {
            let middle = usize::midpoint(low, high);
            if self.group_start(middle) <= along {
                low = middle;
            } else {
                high = middle;
            }
        }
        low
    }

    /// The line that `along` is in, a head counted to the line under it: the first or the last for what is before
    /// or after them all.
    fn line_at(&self, along: f32) -> usize {
        let low = self.group_before(along);
        let first = self.groups[low].line;
        if let Some(photos) = self.photos.get(low) {
            // In the head, or in a closed group: the line under it.
            let within = photos.wall.row_at(along - photos.start - self.head).unwrap_or(0);
            return (first + within).min(self.lines.saturating_sub(1));
        }
        let end = self.groups.get(low + 1).map_or(self.lines, |next| next.line);
        let within = (along - self.group_start(low) - self.head_along()) / self.line_size();
        let line = first.saturating_add(saturating_usize(within.floor().max(0.0)));
        line.min(end.saturating_sub(1))
    }

    /// Where `item` lies.
    #[must_use]
    pub fn slot(&self, item: usize) -> Slot {
        let group = self.group_of(item);
        if let Some(photos) = self.photos.get(group) {
            let cell = photos.wall.cell(item.saturating_sub(self.groups[group].first));
            let from = photos.start + self.head;
            return cell.map_or(
                Slot {
                    x: self.pad,
                    y: from,
                    width: 1.0,
                    height: 1.0,
                },
                |cell| Slot {
                    x: self.pad + cell.along,
                    y: from + nearest_f32(cell.top),
                    width: cell.width,
                    height: cell.height,
                },
            );
        }
        let (line, place) = self.line_and_place(item);
        let (along, place) = (self.line_start(line), nearest_f32(place));
        let (x, y) = match self.flow {
            Flow::Across => (self.pad + place * self.cell.width, along),
            Flow::Down => (along, self.head + place * self.cell.height),
        };
        Slot {
            x,
            y,
            width: self.cell.width,
            height: self.cell.height,
        }
    }

    /// Where the head of a group lies: over all of its columns, or as wide as the rows.
    #[must_use]
    pub fn head(&self, group: usize) -> Slot {
        let start = self.group_start(group);
        let (x, y, width) = match self.flow {
            Flow::Across => (self.pad, start, self.across),
            Flow::Down => {
                let lines = self.items(group).len().div_ceil(self.per).max(1);
                (start, 0.0, nearest_f32(lines) * self.cell.width)
            }
        };
        Slot {
            x,
            y,
            width,
            height: self.head,
        }
    }

    /// Where the head of a group is drawn in a view that begins at `from`. Over columns it goes along with the view up to
    /// the last of them, so it can be read as long as any of them is seen.
    #[must_use]
    pub fn head_from(&self, group: usize, from: f32) -> Slot {
        let head = self.head(group);
        let end = head.x + head.width;
        let start = from.min(end - self.cell.width);
        if self.flow == Flow::Across || start <= head.x {
            return head;
        }
        Slot {
            x: start,
            width: end - start,
            ..head
        }
    }

    /// Where a point is on the wall of `group`.
    fn on_wall(&self, group: usize, point: Point) -> Point {
        Point {
            x: point.x - self.pad,
            y: point.y - self.photos[group].start - self.head,
        }
    }

    /// The item under a point, if there is one: heads and what is beside the tiles are none.
    #[must_use]
    pub fn at(&self, point: Point) -> Option<usize> {
        if self.has_photos() {
            let group = self.group_before(point.y);
            let within = self.photos[group].wall.at(self.on_wall(group, point))?;
            return Some(self.groups[group].first + within);
        }
        let along = match self.flow {
            Flow::Across => point.y,
            Flow::Down => point.x,
        };
        let line = self.line_at(along);
        let start = self.line_start(line);
        if !(along >= start && along < start + self.line_size()) {
            return None;
        }
        let place = match self.flow {
            Flow::Across => (point.x - self.pad) / self.cell.width,
            Flow::Down => (point.y - self.head) / self.cell.height,
        };
        if !(place >= 0.0 && place < nearest_f32(self.per)) {
            return None;
        }
        self.items_in(line).nth(saturating_usize(place.floor()))
    }

    /// The items a rectangle touches, `a` and `b` two corners of it, in order. The space at either side of the rows
    /// counts to the tiles beside it.
    #[must_use]
    pub fn hits(&self, a: Point, b: Point) -> Vec<usize> {
        let (left, right) = (a.x.min(b.x), a.x.max(b.x));
        let (top, bottom) = (a.y.min(b.y), a.y.max(b.y));
        if self.has_photos() {
            // Beside the rows, what is at their ends counts; past that there is nothing.
            let (first, end) = (self.pad, self.pad + self.across - 1.0);
            if self.count == 0 || left > self.across + 2.0 * self.pad {
                return Vec::new();
            }
            let (from, to) = (
                Point {
                    x: left.min(end),
                    y: top,
                },
                Point {
                    x: right.max(first),
                    y: bottom,
                },
            );
            let groups = self.group_before(top)..=self.group_before(bottom);
            let hits = groups.flat_map(|group| {
                let on_wall = self.photos[group]
                    .wall
                    .hits(self.on_wall(group, from), self.on_wall(group, to));
                on_wall.into_iter().map(move |item| self.groups[group].first + item)
            });
            return hits.collect();
        }
        let last = nearest_f32(self.per - 1);
        let (from, to, first, end) = match self.flow {
            Flow::Across => {
                let place = |x: f32| ((x - self.pad) / self.cell.width).floor();
                let beyond = left > nearest_f32(self.per) * self.cell.width + 2.0 * self.pad;
                let first = if beyond { last + 1.0 } else { place(left).min(last) };
                (top, bottom, first, place(right).max(0.0))
            }
            Flow::Down => {
                let place = |y: f32| ((y - self.head) / self.cell.height).floor();
                (left, right, place(top), place(bottom))
            }
        };
        let (first, end) = (first.max(0.0), end.min(last));
        if self.count == 0 || first.is_nan() || end.is_nan() || end < first {
            return Vec::new();
        }
        let places = saturating_usize(first)..saturating_usize(end) + 1;
        let mut hits = Vec::new();
        for line in self.line_at(from)..=self.line_at(to) {
            let start = self.line_start(line);
            if to < start || from >= start + self.line_size() {
                continue;
            }
            let items = self.items_in(line);
            hits.extend((items.start + places.start..items.start + places.end).filter(|item| items.contains(item)));
        }
        hits
    }

    /// The lines between two distances along the way.
    fn lines_seen(&self, from: f32, to: f32) -> Range<usize> {
        if self.count == 0 {
            return 0..0;
        }
        self.line_at(from)..self.line_at(to) + 1
    }

    /// The items to draw for what is in view from one distance along the way to another: whole lines.
    #[must_use]
    pub fn seen(&self, from: f32, to: f32) -> Range<usize> {
        let lines = self.lines_seen(from, to);
        if lines.is_empty() {
            return 0..0;
        }
        self.items_in(lines.start).start..self.items_in(lines.end - 1).end
    }

    /// The groups whose heads to draw for what is in view.
    #[must_use]
    pub fn heads_seen(&self, from: f32, to: f32) -> Range<usize> {
        if self.head <= 0.0 {
            return 0..0;
        }
        self.group_before(from)..self.group_before(to) + 1
    }

    /// From where to where the line of `item` reaches along the way, with the head over it if it is the first of its
    /// group: what is brought into view with it.
    #[must_use]
    pub fn line_of(&self, item: usize) -> (f32, f32) {
        self.extent(self.line_and_place(item).0)
    }

    /// Where `step` moves the cursor from item `at` (none when nothing is focused), with a screen that is `screen`
    /// long along the way. `None` when it moves nowhere: there are no items, or the step is sideways where one item
    /// stands to a row.
    ///
    /// In columns, up and down go to the item before and after, and sideways to the same place in the next column.
    /// Over the edge of a group, a step lands in the same place of the line there, or on its last item.
    #[must_use]
    pub fn step(&self, step: Move, at: Option<usize>, screen: f32) -> Option<usize> {
        let last = self.count.checked_sub(1)?;
        if self.has_photos() && matches!(step, Move::Up | Move::Down | Move::PageUp | Move::PageDown) {
            let page_from_none = at.is_none() && step != Move::PageDown;
            return if page_from_none {
                Some(0)
            } else {
                Some(self.step_aside(step, at, screen, None)?.0)
            };
        }
        // One line less than the screen holds, so that one of them stays in view.
        let page = saturating_usize((screen / self.line_size()).floor())
            .saturating_sub(1)
            .max(1);
        // A line of a closed group has none: the nearest one that has, `ahead` first.
        let line = |to: usize, place: usize, ahead: bool| {
            let to = to.min(self.lines - 1);
            let has = |line: &usize| !self.items_in(*line).is_empty();
            let (after, before) = ((to..self.lines).find(has), (0..=to).rev().find(has));
            let found = if ahead { after.or(before) } else { before.or(after) };
            let items = self.items_in(found.unwrap_or(to));
            (items.start + place).min(items.end.saturating_sub(1))
        };
        let Some(at) = at else {
            return match step {
                Move::Next | Move::Previous if self.is_list() => None,
                Move::End => Some(last),
                Move::PageDown => Some(line(page - 1, self.per - 1, true)),
                _ => Some(0),
            };
        };
        let (on, place) = self.line_and_place(at.min(last));
        // Whether the step goes to the item beside or to the next line depends on the way they run.
        let (ahead, back) = match self.flow {
            Flow::Across => (Move::Next, Move::Previous),
            Flow::Down => (Move::Down, Move::Up),
        };
        let paged = nearest_f32(page) * self.line_size();
        let to = match step {
            Move::Next | Move::Previous if self.is_list() => return None,
            Move::Home => 0,
            Move::End => last,
            _ if step == ahead => at.saturating_add(1),
            _ if step == back => at.saturating_sub(1),
            Move::Down | Move::Next if self.items_in(on).end <= last => line(on + 1, place, true),
            Move::Up | Move::Previous if self.items_in(on).start > 0 => line(on - 1, place, false),
            Move::Down | Move::Next | Move::Up | Move::Previous => at,
            Move::PageDown => {
                let to = self.line_start(on) + paged;
                if to >= self.extent(self.lines - 1).1 {
                    last
                } else {
                    line(self.line_at(to).max(on + 1), place, true)
                }
            }
            Move::PageUp => {
                let to = self.line_start(on) - paged;
                if to < self.extent(0).0 {
                    0
                } else {
                    line(self.line_at(to).min(on.saturating_sub(1)), place, false)
                }
            }
        };
        Some(to.min(last))
    }

    /// [`step`](Self::step), and how far along the rows of photos the cursor stays while it goes on up or down: `aside`, or
    /// the middle of what it leaves, so that it comes back to where it was. None where that doesn't matter.
    #[must_use]
    pub fn step_aside(
        &self,
        step: Move,
        at: Option<usize>,
        screen: f32,
        aside: Option<f32>,
    ) -> Option<(usize, Option<f32>)> {
        let last = self.count.checked_sub(1)?;
        let at = at.map(|at| at.min(last));
        let on = at.map_or(0, |at| self.line_and_place(at).0);
        let vertical = matches!(step, Move::Up | Move::Down | Move::PageUp | Move::PageDown);
        if !self.has_photos() || at.is_none() && step != Move::PageDown || !vertical {
            return Some((self.step(step, at, screen)?, None));
        }
        let from = self.line_start(on);
        // How far a page goes: until the line it began in is at the other end of the view.
        let paged = (screen - self.thickness(on)).max(1.0);
        let to = match step {
            Move::Up => on.checked_sub(1),
            Move::Down => Some(on + 1).filter(|to| *to < self.lines),
            Move::PageUp if on == 0 => return Some((0, None)),
            Move::PageDown if on + 1 >= self.lines => return Some((last, None)),
            Move::PageUp => {
                let to = self.line_at(from - paged);
                let whole = self.line_start(to) >= from - paged;
                Some(if whole { to } else { to + 1 }.min(on - 1))
            }
            _ => {
                let end = from + self.thickness(on) + paged;
                let to = self.line_at(end);
                let whole = self.extent(to).1 <= end + 0.01;
                Some(if whole { to } else { to.saturating_sub(1) }.max(on + 1))
            }
        };
        let Some(at) = at else {
            return Some((self.items_in(to.unwrap_or(0)).end.saturating_sub(1), None));
        };
        let slot = self.slot(at);
        let aside = aside.unwrap_or(slot.x + slot.width / 2.0);
        let to = to.map_or(at, |to| {
            let mut items = self.items_in(to);
            let end = items.end.saturating_sub(1);
            items
                .find(|item| {
                    let slot = self.slot(*item);
                    aside < slot.x + slot.width
                })
                .unwrap_or(end)
        });
        Some((to, Some(aside)))
    }

    /// One item to a row: nothing stands beside another.
    fn is_list(&self) -> bool {
        self.flow == Flow::Across && self.per == 1
    }

    /// Where the content is scrolled to, as a place that outlasts its plan: the first item of the line at the front,
    /// plus how far into that line it is scrolled.
    #[must_use]
    pub fn place(&self, along: f32) -> f32 {
        if self.count == 0 {
            return 0.0;
        }
        let line = self.line_at(along);
        let (start, end) = self.extent(line);
        nearest_f32(self.items_in(line).start) + ((along - start) / (end - start)).clamp(0.0, 0.999)
    }

    /// How far to scroll for `place` ([`Self::place`]) to be at the front.
    #[must_use]
    pub fn top(&self, place: f32) -> f32 {
        // The very front is before the heads of closed groups too, which come before the first item.
        if self.count == 0 || place <= 0.0 {
            return 0.0;
        }
        let first = place.floor();
        let (start, end) = self.line_of(saturating_usize(first).min(self.count - 1));
        start + (place - first) * (end - start)
    }

    /// What is to stay where it is when the tiles are laid out anew, in a view scrolled to `along` on a `screen` that long:
    /// item `keep` (the focused one) if any of it is on screen, otherwise what is at the front.
    #[must_use]
    pub fn held(&self, along: f32, screen: f32, keep: Option<usize>) -> Held {
        let shown = keep.filter(|&kept| kept < self.count).and_then(|kept| {
            let line = self.line_and_place(kept).0;
            let (at, thick) = (self.line_start(line) - along, self.thickness(line));
            (at < screen && at + thick > 0.0).then_some(Held::Middle(kept, at + thick / 2.0))
        });
        shown.unwrap_or_else(|| Held::Front(self.place(along)))
    }

    /// What is to stay where it is while the shapes of photos become known, as [`held`](Self::held): `keep` only if its whole
    /// line is on screen, for one half out of the view is on its way out of it.
    #[must_use]
    pub fn held_whole(&self, along: f32, screen: f32, keep: Option<usize>) -> Held {
        let is_whole = |&kept: &usize| {
            let line = self.line_and_place(kept).0;
            let at = self.line_start(line) - along;
            at >= 0.0 && at + self.thickness(line) <= screen
        };
        let keep = keep.filter(|&kept| kept < self.count).filter(is_whole);
        self.held(along, screen, keep)
    }

    /// Where `along` is in `now`, which takes the place of this plan: at the same item.
    #[must_use]
    pub fn moved(&self, now: &Plan, along: f32) -> f32 {
        let place = self.place(along);
        along + now.top(place) - self.top(place)
    }

    /// Where to scroll for `held` to be where it was on a `screen` that long, as far as the whole of its line fits and the
    /// ends let it.
    #[must_use]
    pub fn top_with(&self, held: Held, screen: f32) -> f32 {
        let next = match held {
            Held::Middle(kept, middle) if kept < self.count => {
                let line = self.line_and_place(kept).0;
                let thick = self.thickness(line);
                let at = (middle - thick / 2.0).max(0.0).min((screen - thick).max(0.0));
                self.line_start(line) - at
            }
            Held::Middle(..) => 0.0,
            Held::Front(place) => self.top(place),
        };
        next.min(self.length() - screen).max(0.0)
    }

    /// Where to scroll as this plan takes the place of `was`, which was scrolled to `along` on a `screen` that long:
    /// item `keep` (the focused one) stays about where it was if any of it was on screen, whole if it fits. Otherwise
    /// what was at the front stays there.
    #[must_use]
    pub fn keep(&self, was: &Plan, along: f32, screen: f32, keep: Option<usize>) -> f32 {
        self.top_with(was.held(along, screen, keep.filter(|&kept| kept < self.count)), screen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::{GridLayout, grid_move, keep_place, marquee_hits, place_of, top_of};

    const CELL: Cell = Cell {
        width: 100.0,
        height: 50.0,
    };

    const MOVES: [Move; 8] = [
        Move::Next,
        Move::Previous,
        Move::Up,
        Move::Down,
        Move::PageUp,
        Move::PageDown,
        Move::Home,
        Move::End,
    ];

    /// Rows of `cols` tiles, scrolled down, with `groups`.
    fn rows(cols: usize, count: usize, groups: &[usize]) -> Plan {
        let wide = nearest_f32(cols) * CELL.width + 16.0;
        Plan::new(Flow::Across, CELL, (wide, 200.0), 8.0, 30.0, count, groups)
    }

    /// Columns of `tall` tiles, scrolled sideways, with `groups`.
    fn columns(tall: usize, count: usize, groups: &[usize]) -> Plan {
        let head = if groups.is_empty() { 0.0 } else { 30.0 };
        let high = nearest_f32(tall) * CELL.height + head + 10.0;
        Plan::new(Flow::Down, CELL, (450.0, high), 8.0, 30.0, count, groups)
    }

    fn pt(x: f32, y: f32) -> Point {
        Point { x, y }
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn without_groups_the_plan_is_the_grid_of_today() {
        for cols in [1, 2, 7] {
            for count in [0, 1, 10, 1000] {
                let plan = rows(cols, count, &[]);
                assert_eq!(plan.per_line(), cols);
                let ats = [None, Some(0), Some(1), Some(count / 2), count.checked_sub(1)];
                for step in MOVES {
                    for at in ats.into_iter().filter(|at| at.is_none_or(|at| at < count)) {
                        // Four rows on the screen are pages of three.
                        let today = grid_move(step, at, count, cols, 3);
                        assert_eq!(
                            plan.step(step, at, 200.0),
                            today,
                            "{step:?} from {at:?} in {count} by {cols}"
                        );
                    }
                }
                let wide = nearest_f32(cols) * CELL.width + 16.0;
                let middle = pt(wide / 2.0, 120.0);
                let points = [pt(0.0, 0.0), pt(9.0, 49.0), middle, pt(wide, 70.0), pt(12.0, 9000.0)];
                for a in points {
                    for b in points {
                        let today = marquee_hits(a, b, count, CELL.height, cols, wide, 8.0);
                        assert_eq!(plan.hits(a, b), today, "{a:?} to {b:?} in {count} by {cols}");
                    }
                }
            }
        }
    }

    #[test]
    fn without_groups_a_place_is_kept_as_today() {
        let was = GridLayout {
            cols: 7,
            row_height: 50.0,
        };
        let now = GridLayout {
            cols: 2,
            row_height: 50.0,
        };
        let (before, after) = (rows(7, 1000, &[]), rows(2, 1000, &[]));
        for top in [0.0, 25.0, 333.0, 5000.0] {
            assert!(close(before.place(top), place_of(top, was)));
            assert!(close(after.top(before.place(top)), top_of(place_of(top, was), now)));
            for keep in [None, Some(0), Some(50), Some(999)] {
                let today = keep_place(was, now, top, 200.0, 500, keep);
                assert!(close(after.keep(&before, top, 200.0, keep), today), "{top} {keep:?}");
            }
        }
    }

    #[test]
    fn a_place_among_groups_comes_back() {
        for plan in [rows(3, 20, &[0, 4, 5]), columns(3, 20, &[0, 4, 5])] {
            for along in [0.0, 10.0, 45.0, 110.0, 200.0] {
                assert!(close(plan.top(plan.place(along)), along), "{along}");
            }
        }
    }

    #[test]
    fn down_fills_a_column_before_the_next() {
        let plan = columns(4, 10, &[]);
        assert_eq!(plan.per_line(), 4);
        let at = |item| (plan.slot(item).x, plan.slot(item).y);
        assert_eq!(
            [at(0), at(3), at(4), at(9)],
            [(8.0, 0.0), (8.0, 150.0), (108.0, 0.0), (208.0, 50.0)]
        );
        // Three columns, and the space at either side.
        assert!(close(plan.length(), 316.0));
    }

    #[test]
    fn a_closed_group_is_a_head_with_nothing_under_it() {
        // The first, the third and the last of five show none.
        let firsts = [0, 0, 4, 4, 9];
        let across = rows(3, 9, &firsts);
        assert_eq!(across.lines(), 4);
        assert!(close(across.length(), 4.0 * 50.0 + 5.0 * 30.0));
        let tops: Vec<f32> = (0..5).map(|group| across.head(group).y).collect();
        assert_eq!(tops, [0.0, 30.0, 160.0, 190.0, 320.0]);
        assert!(close(across.slot(0).y, 60.0) && close(across.slot(4).y, 220.0));
        assert_eq!(across.heads_seen(0.0, 349.0), 0..5);
        assert_eq!(across.heads_seen(200.0, 210.0), 3..4);
        assert_eq!(across.at(pt(20.0, 170.0)), None, "on the closed head");
        // Side by side each closed one has a column to itself.
        let down = columns(3, 9, &firsts);
        let at: Vec<f32> = (0..5).map(|group| down.head(group).x).collect();
        assert_eq!(at, [8.0, 108.0, 308.0, 408.0, 608.0]);
        assert!(close(down.head(4).width, 100.0) && close(down.length(), 716.0));
        for plan in [across, down] {
            for item in 0..9 {
                let slot = plan.slot(item);
                assert_eq!(plan.at(pt(slot.x + 50.0, slot.y + 25.0)), Some(item));
                for step in MOVES {
                    let to = plan.step(step, Some(item), 200.0);
                    assert!(to.is_none_or(|to| to < 9), "{step:?} from {item}: {to:?}");
                }
            }
            let end = plan.length();
            assert_eq!(plan.seen(0.0, end), 0..9);
            let lasso = plan.hits(pt(0.0, 0.0), pt(2000.0, 2000.0));
            assert_eq!(lasso, (0..9).collect::<Vec<_>>());
        }
        assert_eq!(rows(3, 9, &firsts).step(Move::Down, Some(3), 200.0), Some(4));
        assert_eq!(columns(3, 9, &firsts).step(Move::Next, Some(3), 200.0), Some(4));
        assert_eq!(columns(3, 9, &firsts).step(Move::Previous, Some(4), 200.0), Some(3));
    }

    #[test]
    fn with_every_group_closed_only_heads_are_left() {
        for plan in [rows(3, 0, &[0, 0, 0]), columns(3, 0, &[0, 0, 0])] {
            assert_eq!(plan.heads_seen(0.0, plan.length()), 0..3);
            assert!(plan.length() > 80.0);
            assert_eq!(plan.seen(0.0, 500.0), 0..0);
            assert_eq!(plan.step(Move::Down, None, 200.0), None);
            assert_eq!(plan.hits(pt(0.0, 0.0), pt(900.0, 900.0)), [] as [usize; 0]);
        }
    }

    #[test]
    fn every_slot_is_found_again_at_its_middle() {
        for groups in [&[][..], &[0, 1, 5, 12]] {
            for plan in [rows(3, 20, groups), columns(4, 20, groups)] {
                for item in 0..20 {
                    let slot = plan.slot(item);
                    let middle = pt(slot.x + slot.width / 2.0, slot.y + slot.height / 2.0);
                    assert_eq!(plan.at(middle), Some(item), "{groups:?}");
                    assert_eq!(plan.hits(middle, middle), [item], "{groups:?}");
                }
                assert_eq!(plan.at(pt(-1.0, 10.0)), None);
                assert_eq!(plan.at(pt(20.0, 90_000.0)), None);
                assert_eq!(plan.at(pt(90_000.0, 40.0)), None);
            }
        }
    }

    #[test]
    fn a_group_starts_on_a_line_of_its_own() {
        // Five tiles, then two, three to a row.
        let plan = rows(3, 7, &[0, 5]);
        assert_eq!((plan.head(0).y, plan.slot(0).y), (0.0, 30.0));
        assert_eq!((plan.head(1).y, plan.slot(5).y), (130.0, 160.0));
        assert_eq!(plan.slot(5).x, plan.slot(0).x);
        assert!(close(plan.length(), 210.0));
        // In columns the groups stand side by side, each under its head.
        let plan = columns(3, 7, &[0, 5]);
        assert_eq!((plan.head(1).x, plan.head(1).y), (208.0, 0.0));
        assert_eq!((plan.slot(5).x, plan.slot(5).y), (208.0, 30.0));
        assert!(close(plan.head(0).width, 200.0));
        // A head is no tile.
        assert_eq!(plan.at(pt(220.0, 10.0)), None);
    }

    #[test]
    fn steps_cross_a_short_group() {
        // Two tiles, then four, then three, four to a row.
        let plan = rows(4, 9, &[0, 2, 6]);
        let step = |step, at| plan.step(step, Some(at), 200.0);
        assert_eq!(step(Move::Down, 1), Some(3));
        assert_eq!(step(Move::Up, 5), Some(1), "to the end of the short group above");
        assert_eq!(step(Move::Up, 3), Some(1));
        assert_eq!(step(Move::Down, 5), Some(8), "to the end of the short group below");
        assert_eq!(step(Move::Down, 7), Some(7));
        assert_eq!(step(Move::Up, 0), Some(0));
        assert_eq!(step(Move::Next, 1), Some(2));
        // In columns, up and down go through the items and left and right to the column beside.
        let plan = columns(3, 9, &[0, 2, 6]);
        let step = |step, at| plan.step(step, Some(at), 450.0);
        assert_eq!(step(Move::Down, 1), Some(2));
        assert_eq!(step(Move::Up, 2), Some(1));
        assert_eq!(step(Move::Next, 1), Some(3));
        assert_eq!(
            step(Move::Next, 3),
            Some(5),
            "the second column of the group has one item"
        );
        assert_eq!(step(Move::Previous, 5), Some(2));
        assert_eq!(step(Move::Next, 8), Some(8));
    }

    #[test]
    fn a_page_always_moves() {
        for groups in [&[][..], &[0, 1, 2, 3, 4, 5, 6, 7]] {
            for plan in [rows(2, 40, groups), columns(2, 40, groups)] {
                // Not even one line fits.
                for screen in [0.0, 20.0, 170.0] {
                    for at in 0..40 {
                        let (down, up) = (
                            plan.step(Move::PageDown, Some(at), screen),
                            plan.step(Move::PageUp, Some(at), screen),
                        );
                        let last = close(plan.slot(39).x, plan.slot(at).x) || at >= 38;
                        assert!(down > Some(at) || last, "{at} {screen}");
                        assert!(up < Some(at) || at < 2, "{at} {screen}");
                    }
                }
            }
        }
    }

    #[test]
    fn only_what_is_seen_is_named() {
        let plan = rows(3, 300, &[]);
        assert_eq!(plan.seen(0.0, 99.0), 0..6);
        assert_eq!(plan.seen(60.0, 140.0), 3..9);
        assert_eq!(plan.heads_seen(0.0, 99.0), 0..0);
        let plan = rows(3, 20, &[0, 5, 9]);
        // The second group's head is in view, its tiles aren't yet.
        assert_eq!((plan.seen(40.0, 140.0), plan.heads_seen(40.0, 140.0)), (0..8, 0..2));
        assert_eq!(plan.seen(0.0, 1e9), 0..20);
        let plan = columns(3, 20, &[0, 5, 9]);
        assert_eq!((plan.seen(210.0, 300.0), plan.heads_seen(210.0, 300.0)), (5..8, 1..2));
        assert_eq!(rows(3, 0, &[]).seen(0.0, 100.0), 0..0);
    }

    #[test]
    fn a_head_over_columns_goes_along_to_the_last_of_them() {
        // Five columns of three, 100 wide each, after a space of 8.
        let plan = columns(3, 20, &[0, 15]);
        let reach = |from: f32| {
            let head = plan.head_from(0, from);
            (head.x, head.x + head.width)
        };
        assert_eq!(reach(0.0), (8.0, 508.0));
        assert_eq!(reach(250.0), (250.0, 508.0));
        assert_eq!(reach(470.0), (408.0, 508.0), "whole over the last column");
        assert_eq!(plan.head_from(1, 250.0), plan.head(1), "one that begins in view stays");
        let plan = rows(3, 20, &[0, 15]);
        assert_eq!(plan.head_from(0, 100.0), plan.head(0), "over rows it goes with them");
    }

    #[test]
    fn a_line_comes_with_the_head_over_it() {
        let plan = rows(3, 7, &[0, 5]);
        assert_eq!(plan.line_of(4), (80.0, 130.0));
        assert_eq!(plan.line_of(5), (130.0, 210.0));
        let plan = columns(3, 7, &[0, 5]);
        assert_eq!(plan.line_of(5), (208.0, 308.0));
    }

    #[test]
    fn a_room_narrower_than_a_cell_has_one_line() {
        for (flow, room) in [
            (Flow::Across, (20.0, 200.0)),
            (Flow::Across, (0.0, 0.0)),
            (Flow::Down, (400.0, 10.0)),
            (Flow::Down, (0.0, 0.0)),
        ] {
            let plan = Plan::new(flow, CELL, room, 8.0, 30.0, 5, &[0, 2]);
            assert_eq!(plan.per_line(), 1);
            for item in 0..5 {
                let slot = plan.slot(item);
                assert!(slot.x >= 0.0 && slot.y >= 0.0 && slot.width > 0.0);
            }
            assert!(plan.head(0).width >= 0.0);
        }
        // A cell without a size is no reason to fall over.
        let flat = Cell {
            width: 0.0,
            height: f32::NAN,
        };
        let plan = Plan::new(Flow::Across, flat, (100.0, 100.0), 0.0, 0.0, 5, &[]);
        assert!(plan.length() > 0.0 && plan.per_line() >= 1);
        assert_eq!(plan.step(Move::End, None, 100.0), Some(4));
    }

    #[test]
    fn a_marquee_over_two_heads_takes_what_it_covers() {
        // Groups of two, two and three, three to a row: heads at 0, 80 and 160.
        let plan = rows(3, 7, &[0, 2, 4]);
        assert_eq!(plan.hits(pt(120.0, 60.0), pt(130.0, 200.0)), [1, 3, 5]);
        assert_eq!(
            plan.hits(pt(20.0, 60.0), pt(190.0, 100.0)),
            [0, 1],
            "only the head of the second"
        );
        assert_eq!(plan.hits(pt(20.0, 85.0), pt(190.0, 100.0)), [0; 0], "a head alone");
        // In columns: a head at the top of each, and nothing under the last row.
        let plan = columns(2, 7, &[0, 2, 4]);
        assert_eq!(plan.hits(pt(20.0, 40.0), pt(320.0, 50.0)), [0, 2, 4, 6]);
        assert_eq!(plan.hits(pt(20.0, 5.0), pt(320.0, 25.0)), [0; 0]);
        assert_eq!(plan.hits(pt(20.0, 132.0), pt(320.0, 139.0)), [0; 0]);
    }

    /// A room for photos `width` wide and 800 high.
    fn wall_room(width: f32) -> WallRoom {
        let room = crate::grid::GridRoom {
            width,
            height: Some(800.0),
            rem: 16.0,
            scale: 1.0,
            names: false,
            photos: true,
        };
        room.wall(crate::grid::TileSize::Medium)
    }

    /// Photos that lie, stand and are square by turns.
    fn shapes(count: usize) -> Vec<Shape> {
        let sizes = [(3.0, 2.0), (2.0, 3.0), (4.0, 3.0), (16.0, 9.0), (1.0, 1.0)];
        let nth = |item: usize| sizes[item * item % sizes.len()];
        (0..count)
            .filter_map(|item| Shape::of(nth(item).0, nth(item).1))
            .collect()
    }

    /// `count` photos, the groups beginning at `firsts`.
    fn photos(count: usize, firsts: &[usize]) -> Plan {
        Plan::of_photos(&shapes(count), wall_room(1000.0), 8.0, 30.0, (firsts, &[]), None)
    }

    #[test]
    fn photos_lie_in_their_groups_one_under_the_other() {
        // The second group is closed.
        for firsts in [&[][..], &[0, 40, 40, 47]] {
            let plan = photos(100, firsts);
            let mut end = 0.0;
            for line in 0..plan.lines() {
                let (from, to) = plan.extent(line);
                assert!(
                    (from - end).abs() < 0.1 || firsts.len() == 4 && (from - end - 30.0).abs() < 0.1,
                    "{line}"
                );
                end = to;
                let mut x = plan.pad;
                for item in plan.items_in(line) {
                    let slot = plan.slot(item);
                    assert!((slot.x - x).abs() < 0.01 && slot.width > 20.0, "{item}");
                    x += slot.width;
                    let middle = Point {
                        x: slot.x + slot.width / 2.0,
                        y: slot.y + slot.height / 2.0,
                    };
                    assert_eq!(plan.at(middle), Some(item));
                    assert_eq!(plan.hits(middle, middle), [item]);
                    assert_eq!(plan.line_and_place(item).0, line);
                }
                assert!(x < 1000.0, "{x}");
            }
            assert!((end - plan.length()).abs() < 0.1);
            assert_eq!(plan.seen(0.0, plan.length()), 0..100);
            let all = plan.hits(Point { x: 0.0, y: 0.0 }, Point { x: 990.0, y: 1e6 });
            assert_eq!(all, (0..100).collect::<Vec<_>>());
            assert_eq!(plan.heads_seen(0.0, plan.length()), 0..firsts.len());
        }
        let plan = photos(100, &[0, 40, 40, 47]);
        let under_head = Point {
            x: 50.0,
            y: plan.head(3).y + 5.0,
        };
        assert_eq!(plan.at(under_head), None);
        assert!(
            (plan.head(2).y - plan.head(1).y - 30.0).abs() < 0.1,
            "nothing is under a closed one"
        );
        let none = photos(0, &[]);
        assert_eq!((none.at(under_head), none.seen(0.0, 500.0)), (None, 0..0));
        assert_eq!(none.step(Move::Down, None, 500.0), None);
        assert_eq!(none.hits(under_head, under_head), Vec::<usize>::new());
    }

    #[test]
    fn up_and_down_among_photos_come_back_to_where_they_began() {
        let plan = photos(300, &[0, 100, 100, 110]);
        let start = plan.items_in(3).start + 1;
        let (mut at, mut aside) = (start, None);
        for step in std::iter::repeat_n(Move::Down, 30).chain(std::iter::repeat_n(Move::Up, 30)) {
            let on = plan.line_and_place(at).0;
            (at, aside) = plan.step_aside(step, Some(at), 600.0, aside).expect("a step");
            assert_eq!(
                plan.line_and_place(at).0,
                if step == Move::Down { on + 1 } else { on - 1 }
            );
        }
        assert_eq!(at, start);
        let go = |step, at| plan.step(step, at, 600.0);
        assert_eq!(
            (go(Move::Next, Some(299)), go(Move::Previous, Some(0))),
            (Some(299), Some(0))
        );
        assert_eq!((go(Move::Up, Some(0)), go(Move::Down, Some(299))), (Some(0), Some(299)));
        assert_eq!((go(Move::Home, Some(50)), go(Move::End, None)), (Some(0), Some(299)));
        assert_eq!((go(Move::Down, None), go(Move::PageUp, Some(2))), (Some(0), Some(0)));
        assert_eq!(go(Move::PageDown, Some(299)), Some(299));
        for from in [4, 11, 20] {
            let to = plan
                .line_and_place(go(Move::PageDown, Some(plan.items_in(from).start)).expect("a page"))
                .0;
            assert!(
                to > from + 1 && plan.extent(to).1 <= plan.line_start(from) + 600.1,
                "{from} {to}"
            );
            // From the furthest row up a page down comes to the same one.
            let up = go(Move::PageUp, Some(plan.items_in(to).start)).expect("a page");
            assert!(plan.line_and_place(up).0 <= from + 1);
            let again = go(Move::PageDown, Some(up)).expect("a page");
            assert_eq!(plan.line_and_place(again).0, to, "{from}");
        }
        // Down from none to the last one in view, never past the end.
        let first_page = go(Move::PageDown, None).expect("a page");
        assert!(plan.line_of(first_page).1 <= 600.1);
        assert_eq!(photos(3, &[]).step(Move::PageDown, None, 600.0), Some(2));
    }

    #[test]
    fn what_is_held_stays_while_photos_get_their_shapes() {
        let room = wall_room(1000.0);
        let mut known = vec![Shape::USUAL; 300];
        let lay =
            |known: &[Shape], before: Option<&Plan>| Plan::of_photos(known, room, 8.0, 30.0, (&[0, 120], &[]), before);
        let before = lay(&known, None);
        let along = before.line_of(200).0 + 7.0;
        let (front, focused) = (before.held(along, 600.0, None), before.held(along, 600.0, Some(210)));
        assert_eq!(front, Held::Front(before.place(along)));
        for (item, shape) in shapes(130).into_iter().enumerate() {
            known[item] = shape;
        }
        let now = lay(&known, Some(&before));
        assert!((now.length() - before.length()).abs() > 1.0);
        // Those after the ones that changed lie among each other as before.
        let along_now = now.top_with(front, 600.0);
        assert!((now.slot(200).y - along_now - (before.slot(200).y - along)).abs() < 0.5);
        let along_now = now.top_with(focused, 600.0);
        assert!((now.slot(210).y - along_now - (before.slot(210).y - along)).abs() < 0.5);
        // Only what is laid out with one moves by its shape, within its group.
        let with = before.laid_with(130..131);
        assert!(with.contains(&130) && with.start >= 120 && with.len() < 60, "{with:?}");
        assert_eq!(before.laid_with(5..5), 5..5);
    }

    #[test]
    fn a_group_begins_a_row_where_its_files_do() {
        let mut known = vec![Shape::SQUARE; 3];
        known.extend(shapes(20));
        let plan = Plan::of_photos(&known, wall_room(1000.0), 8.0, 30.0, (&[0, 10], &[3, 0]), None);
        assert_eq!(plan.items_in(0), 0..3);
        assert!(plan.square(4).is_some_and(|side| side > 50.0));
        assert_eq!(rows(5, 50, &[]).square(4), None);
    }
}
