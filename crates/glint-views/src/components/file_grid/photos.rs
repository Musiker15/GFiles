//! The Photos layout: pictures and videos side by side, each whole and in its own shape ([`wall`](glint_model::wall)).
//!
//! What shape one has is said by the file, or else by its thumbnail. Both are read a moment after the folder was, and only
//! for what is in view or near it, so photos are laid out by what is known, and again whenever more is. What one looks at
//! stays where it is meanwhile.

use super::pane::heads;
use super::thumbnail::{Look, Thumbnails};
use super::tile::Shapes;
use super::{Context, FileGrid, Held, Measured, PaneView, Plan, Rc, Task};
use crate::components::row_facts::{MediaState, RowFacts};
use crate::explorer::Rows;
use glint_model::entries::FileEntry;
use glint_model::file_types::is_picture_or_video;
use glint_model::grid::GridRoom;
use glint_model::num::nearest_f32;
use glint_model::tiles::Slot;
use glint_model::wall::{Shape, WallRoom};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::time::{Duration, Instant};

/// How many shapes are kept. Beyond, only what is in view is looked up again.
const MOST_KNOWN: usize = 50_000;

/// A view that is off by less is where it was: some of the screen's pixels, which rounding leaves.
const NEAR: f32 = 1.;

/// How long the photos of a folder just opened show nothing while their shapes are read. Most of them are read by then, so
/// one doesn't see them take another shape and move the others.
const WAIT: Duration = Duration::from_millis(150);

/// How sure the shape of an item is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Sure {
    /// It is taken for a usual one.
    #[default]
    No,
    /// The file says so.
    Said,
    /// Its thumbnail has it: nothing knows it better.
    Seen,
    /// It is no picture: a folder, or a file that is shown by an icon.
    Plain,
}

/// What the photos of a grid are laid out by, and how they are laid out.
#[derive(Default)]
pub(super) struct Photos {
    /// Which rows they are ([`Rows::id`]), the shape of each, and how sure that is.
    rows: Option<u64>,
    shapes: Vec<Shape>,
    sure: Vec<Sure>,
    /// The first item of each group, and where in it the files begin that come after its folders ([`split_of`]).
    firsts: Vec<usize>,
    splits: Vec<usize>,
    /// The shapes that were learnt, by the item they are of ([`version_of`]), for when the rows are others.
    known: HashMap<u64, (Shape, Sure)>,
    room: WallRoom,
    head: f32,
    plan: Option<Rc<Plan>>,
    /// What stays where it is, and where the view was for that. As long as the view is there nothing drifts, however often
    /// they are laid out anew.
    pub(super) held: Option<(Held, f32)>,
    /// Where the view was when shapes were looked up for it last, and the items they were looked up of.
    looked: f32,
    near: Range<usize>,
    /// When they were first laid out in this place, whether they show nothing yet, and what wakes the view after that.
    since: Option<Instant>,
    waits: bool,
    wakes: Option<Task<()>>,
    /// How often they were laid out.
    #[cfg(test)]
    laid: usize,
}

impl Photos {
    /// Another view takes the place of this one. Only what was learnt stays, for when it is back.
    pub(super) fn pause(&mut self) {
        *self = Self {
            known: std::mem::take(&mut self.known),
            ..Self::default()
        };
    }

    /// The shapes that are to be known by now: of the items in view, a screen around it, and what is laid out with them.
    pub(super) fn shapes(&self) -> Shapes {
        Shapes {
            near: self.near.clone(),
            are_read: self.waits,
        }
    }

    #[cfg(test)]
    pub(super) fn laid(&self) -> usize {
        self.laid
    }

    /// The view is at `top` now, with `held` where it was.
    pub(super) fn holds(&mut self, held: Held, top: f32) {
        self.held = Some((held, top));
    }

    /// Takes over `rows`, each item in the shape that it is known to have. Whether they were others.
    fn take_rows(&mut self, rows: &Rows) -> bool {
        if self.rows.replace(rows.id()) == Some(rows.id()) {
            return false;
        }
        let shape_of = |entry: &FileEntry| match self.known.get(&version_of(entry)).filter(|_| !entry.dir) {
            Some(known) => *known,
            None if entry.dir => (Shape::SQUARE, Sure::Plain),
            None if is_picture_or_video(entry) => (Shape::USUAL, Sure::No),
            None => (Shape::SQUARE, Sure::No),
        };
        (self.shapes, self.sure) = rows.iter().map(shape_of).unzip();
        self.firsts = heads(rows)
            .map(|groups| groups.headers.iter().map(|head| head.first).collect())
            .unwrap_or_default();
        let firsts = if self.firsts.is_empty() { &[0][..] } else { &self.firsts };
        let ends = firsts.iter().skip(1).copied().chain([rows.len()]);
        self.splits = firsts
            .iter()
            .zip(ends)
            .map(|(&first, end)| split_of((first..end).filter_map(|item| rows.get(item)).map(|entry| entry.dir)))
            .collect();
        true
    }

    /// Lays them out by the shapes that are known.
    fn lay(&mut self, pad: f32) -> Rc<Plan> {
        #[cfg(test)]
        {
            self.laid += 1;
        }
        let groups = (&*self.firsts, &*self.splits);
        let plan = Plan::of_photos(&self.shapes, self.room, pad, self.head, groups, self.plan.as_deref());
        self.plan.insert(Rc::new(plan)).clone()
    }

    /// Looks up the shapes of `items` that aren't seen yet, as `plan` has them. Whether one is another than it was taken
    /// for.
    fn learn(
        &mut self,
        items: Range<usize>,
        (plan, pane, room): (&Plan, &PaneView, &GridRoom),
        facts: &RowFacts,
        thumbs: &Thumbnails,
    ) -> bool {
        let mut is_new = false;
        for i in items {
            if !matches!(self.sure.get(i), Some(Sure::No | Sure::Said)) {
                continue;
            }
            let Some(entry) = pane.rows.get(i) else { continue };
            let square = square_of(plan, room, i, entry).unwrap_or_default();
            let said = facts.media_of(&pane.view_key, entry);
            let Some((shape, sure)) = shape_of(entry, (square, room.scale), said, thumbs) else {
                continue;
            };
            // A file says it exactly, and a small thumbnail does not.
            let stays = self.sure[i] == Sure::Said && self.shapes[i].is_near(shape);
            if !stays {
                is_new |= self.shapes[i] != shape;
                self.shapes[i] = shape;
            }
            self.sure[i] = sure;
            // An icon may give way to a picture, once the file is on this PC.
            if sure == Sure::Plain {
                continue;
            }
            if self.known.len() >= MOST_KNOWN {
                self.known.clear();
            }
            self.known.insert(version_of(entry), (self.shapes[i], sure));
        }
        is_new
    }
}

/// The shape of `entry`, as far as it is known: that of its thumbnail, which is asked for at `square` on a screen of
/// `scale`, or else what the file has `said`.
fn shape_of(
    entry: &FileEntry,
    (square, scale): (f32, f32),
    said: MediaState<'_>,
    thumbs: &Thumbnails,
) -> Option<(Shape, Sure)> {
    let says = || {
        let MediaState::Said(facts) = said else { return None };
        Shape::of(nearest_f32(facts.width?), nearest_f32(facts.height?))
    };
    match thumbs.look(entry, square, scale) {
        Look::Picture(drawn) if !drawn.icon => Some((Shape::of(drawn.width, drawn.height)?, Sure::Seen)),
        // It can be of the file as it was before it was edited.
        Look::StandIn(drawn) if !drawn.icon => {
            Some((says().or_else(|| Shape::of(drawn.width, drawn.height))?, Sure::Said))
        }
        Look::Icon if !thumbs.has_none(entry, square, scale) => Some((says()?, Sure::Said)),
        _ => Some((Shape::SQUARE, Sure::Plain)),
    }
}

/// Which file `entry` is, as it is now, for what is known of it.
fn version_of(entry: &FileEntry) -> u64 {
    let mut hasher = DefaultHasher::new();
    (&entry.path, entry.modified, entry.size).hash(&mut hasher);
    hasher.finish()
}

/// Where the files begin that come after the folders, or the folders after the files, by which of the items are folders:
/// they begin a row of their own. 0 where there is only one kind, or where they are mixed.
fn split_of(mut dirs: impl Iterator<Item = bool>) -> usize {
    let Some(first) = dirs.next() else { return 0 };
    let Some(more) = dirs.position(|dir| dir != first) else {
        return 0;
    };
    if dirs.any(|dir| dir == first) { 0 } else { more + 1 }
}

/// Whether `slot` has the shape that what is no photo has.
fn is_square(slot: Slot) -> bool {
    (slot.width - slot.height).abs() < 2.
}

/// The square that the picture of `entry` is asked for at, item `i` of `plan` in a view that has `room`. None where the
/// tiles are all alike, which ask for one of their own size.
pub(super) fn square_of(plan: &Plan, room: &GridRoom, i: usize, entry: &FileEntry) -> Option<f32> {
    let square = plan.square(i)?;
    let slot = plan.slot(i);
    // A document has the shape of its page as soon as that is known.
    Some(if is_square(slot) && !is_picture_or_video(entry) {
        room.tile_in(slot.height, slot.height).thumb
    } else {
        square
    })
}

impl FileGrid {
    /// Lays the photos of `pane` out in `room`, by the shapes that are known by now, under heads `title` high for a view
    /// `screen` long. Also says what stays where it is, where they are laid out otherwise than they were last.
    pub(super) fn lay_photos(
        &mut self,
        pane: &PaneView,
        room: &GridRoom,
        (title, screen): (f32, f32),
        cx: &mut Context<Self>,
    ) -> (Rc<Plan>, Option<Held>) {
        if !self.is_placed(pane) || self.photos.plan.is_none() {
            self.photos.since = Some(cx.background_executor().now());
        }
        let wall_room = room.wall(pane.tile_size);
        let held = self.held_photos(pane, &wall_room, screen);
        let photos = &mut self.photos;
        let is_other =
            photos.take_rows(&pane.rows) || photos.room != wall_room || photos.head.to_bits() != title.to_bits();
        (photos.room, photos.head) = (wall_room, title);
        let plan = match photos.plan.clone().filter(|_| !is_other) {
            Some(plan) => plan,
            None => photos.lay(room.pad()),
        };
        let plan = self.learn_around(plan, (pane, room), held, screen, cx);
        let is_same = self.is_placed(pane) && self.plan.as_ref().is_some_and(|was| Rc::ptr_eq(was, &plan));
        (plan, (!is_same).then_some(held))
    }

    /// Lays the photos of `plan` out by the shapes of what is in view and a screen around it, with `held` where it was. As
    /// that brings others into view, it goes on until there is nothing more to learn there.
    fn learn_around(
        &mut self,
        mut plan: Rc<Plan>,
        (pane, room): (&PaneView, &GridRoom),
        held: Held,
        screen: f32,
        cx: &mut Context<Self>,
    ) -> Rc<Plan> {
        // As they are laid out now the view is where it is: the wheel, the bar and a marquee take it on from there.
        let is_there = self.is_placed(pane) && self.plan.as_ref().is_some_and(|was| Rc::ptr_eq(was, &plan));
        let mut there = is_there.then(|| self.scroll_top());
        loop {
            let top = there.take().unwrap_or_else(|| plan.top_with(held, screen));
            self.photos.looked = top;
            // What is laid out with them too: they would all move by one's shape.
            let near = plan.laid_with(plan.seen(top - screen, top + screen * 2.));
            self.photos.near = near.clone();
            let (facts, thumbs) = (self.facts.read(cx), self.thumbs.read(cx));
            if !self.photos.learn(near, (&plan, pane, room), facts, thumbs) {
                break;
            }
            plan = self.photos.lay(room.pad());
        }
        let top = self.photos.looked;
        self.wait_for_shapes(pane, plan.seen(top, top + screen), cx);
        plan
    }

    /// For the first moment in a folder, photos `in_view` whose shapes aren't known wait for them. Not where they fly in
    /// from another view, which had them on screen.
    fn wait_for_shapes(&mut self, pane: &PaneView, mut in_view: Range<usize>, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let since = self.photos.since.map(|since| now.saturating_duration_since(since));
        let left = since
            .and_then(|since| WAIT.checked_sub(since))
            .filter(|left| !left.is_zero() && self.morph.is_none());
        let photos = &mut self.photos;
        let is_unknown =
            |i: usize| photos.sure.get(i) == Some(&Sure::No) && pane.rows.get(i).is_some_and(is_picture_or_video);
        let is_seen = !in_view.is_empty();
        photos.waits = left.is_some() && in_view.any(is_unknown);
        // Once they are shown they don't go again, wherever in the folder one goes.
        if is_seen && !photos.waits {
            photos.since = None;
        }
        match left.filter(|_| photos.waits) {
            Some(left) if photos.wakes.is_none() => {
                photos.wakes = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(left).await;
                    this.update(cx, |this, cx| {
                        this.photos.wakes = None;
                        cx.notify();
                    })
                    .ok();
                }));
            }
            Some(_) => {}
            None => photos.wakes = None,
        }
    }

    /// The focus took the view elsewhere: the photos are laid out by the shapes of what is there in this frame too.
    pub(super) fn look_again(&mut self, pane: &PaneView, m: &mut Measured, cx: &mut Context<Self>) {
        if !m.plan.has_photos() || m.screen <= 0. {
            return;
        }
        let top = self.scroll.lay(&m.plan, m.screen);
        if (top - self.photos.looked).abs() < NEAR {
            return;
        }
        let held = m
            .plan
            .held_whole(top, m.screen, Self::focus_index(&pane.rows, &pane.selection));
        m.plan = self.learn_around(m.plan.clone(), (pane, &m.room), held, m.screen, cx);
        self.move_marquee(&m.plan);
        self.plan = Some(m.plan.clone());
        self.hold_photos(held, m);
    }

    /// Whether the tiles drawn last are this pane's, in the same layout.
    fn is_placed(&self, pane: &PaneView) -> bool {
        self.placed_for.as_ref() == Some(&(pane.tab_id, pane.grid_key()))
    }

    /// What stays where it is in a view `screen` long while the photos of `pane` are laid out in `room`.
    fn held_photos(&self, pane: &PaneView, room: &WallRoom, screen: f32) -> Held {
        let is_placed = self.is_placed(pane);
        let (Some(was), Some(old)) = (&self.plan, &self.drawn) else {
            return Held::Front(pane.saved);
        };
        if !is_placed && !self.showed(pane) {
            return Held::Front(pane.saved);
        }
        let top = self.scroll_top();
        // One who is at the top stays there, and sees what comes in there.
        if top < NEAR && is_placed {
            return Held::Front(0.);
        }
        let is_same = old.same_lists(&pane.rows);
        let kept = self.photos.held.filter(|(_, there)| (there - top).abs() < NEAR);
        if let Some((held, _)) = kept.filter(|_| is_placed && is_same && self.photos.room == *room) {
            return held;
        }
        // In another layout what one saw stays in view, wherever the keyboard is.
        let view = if is_placed { screen } else { self.scroll.screen() };
        let focus = Self::focus_index(old, &pane.selection);
        if is_same && is_placed && self.photos.room == *room {
            return was.held_whole(top, view, focus);
        }
        let held = was.held(top, view, focus);
        if is_same {
            return held;
        }
        // Another item came or went: the one that is held may be another one in number. In another order the view stays as
        // far down as it is, whatever comes to be there.
        let now = |item: usize| {
            let entry = old.get(item).filter(|_| self.settle.order == Some(pane.order))?;
            pane.rows.position_of(&entry.path)
        };
        let found = match held {
            Held::Middle(item, middle) => now(item).map(|item| Held::Middle(item, middle)),
            Held::Front(place) => {
                let item = glint_model::num::saturating_usize(place.floor());
                now(item).map(|now| Held::Front(nearest_f32(now) + place - place.floor()))
            }
        };
        found.unwrap_or_else(|| Held::Front(was.place(top)))
    }

    /// The photos are about to be laid out as in `now`: a marquee under way stays begun at the photo it began at.
    pub(super) fn move_marquee(&mut self, now: &Plan) {
        if let (Some(was), Some(marquee)) = (&self.plan, &mut self.marquee) {
            marquee.start.y = was.moved(now, marquee.start.y);
        }
    }

    /// The photos of `m` are laid out anew: the view goes to where what is held is where it was. A wheel's glide goes on
    /// from there.
    pub(super) fn hold_photos(&mut self, held: Held, m: &Measured) {
        // By whole pixels of the screen: what is drawn stays sharp.
        let by = m.plan.top_with(held, m.screen) - self.scroll_top();
        let by = (by * m.room.scale).round() / m.room.scale;
        if by.abs() >= NEAR / 2. {
            self.scroll.shift(by);
        }
        let top = self.scroll_top();
        self.photos.holds(held, top);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_begin_a_row_of_their_own_unless_folders_are_among_them() {
        let split = |kinds: &str| split_of(kinds.chars().map(|kind| kind == 'd'));
        assert_eq!((split("ddff"), split("fffd"), split("d")), (2, 3, 0));
        assert_eq!((split(""), split("dfdf"), split("fdf")), (0, 0, 0));
    }
}
