//! The plan of the tiles as it is seen: how far it is scrolled, and which place in the window is which in the content.

use crate::i18n;
use crate::kit::prelude::*;
use glint_model::grid::Point as ContentPoint;
use glint_model::tiles::{Flow, Plan, Slot};
use std::cell::Cell;
use std::rc::Rc;

/// The tiles' plan in the box it was drawn in. A place in the content is reckoned from its start edge: the right one in
/// Arabic.
#[derive(Clone)]
pub(super) struct View {
    pub plan: Rc<Plan>,
    /// The box the tiles are drawn in, in the window.
    pub body: Bounds<Pixels>,
    /// How far from the body's left edge the start edge is in a mirrored window.
    pub edge: f32,
    /// How far it is scrolled, from the start of the content.
    pub along: f32,
}

impl View {
    /// How long the view is along the way the tiles scroll.
    pub(super) fn screen(&self) -> f32 {
        let Size { width, height } = self.body.size.map(f32::from);
        match self.plan.flow() {
            Flow::Across => height,
            Flow::Down => width,
        }
    }

    /// How far it is scrolled sideways, and down.
    fn scrolled(&self) -> (f32, f32) {
        match self.plan.flow() {
            Flow::Across => (0., self.along),
            Flow::Down => (self.along, 0.),
        }
    }

    /// Where a place in the content is in the window, in view or not.
    pub(super) fn on_screen(&self, slot: Slot) -> Bounds<Pixels> {
        let (across, down) = self.scrolled();
        let along = slot.x - across;
        let left = if i18n::is_rtl() {
            self.edge - along - slot.width
        } else {
            along
        };
        Bounds::new(
            self.body.origin + point(px(left), px(slot.y - down)),
            size(px(slot.width), px(slot.height)),
        )
    }

    /// Which place in the content is at `at` in the window.
    pub(super) fn in_content(&self, at: Point<Pixels>) -> ContentPoint {
        let (across, down) = self.scrolled();
        let from = (at - self.body.origin).map(f32::from);
        let along = if i18n::is_rtl() { self.edge - from.x } else { from.x };
        ContentPoint {
            x: along + across,
            y: from.y + down,
        }
    }
}

/// What is this much of a pixel away is taken for the same place.
pub(super) const HAIR: f32 = 0.01;

/// `slot`, `by` smaller on every side.
pub(super) fn inset(slot: Slot, by: f32) -> Slot {
    Slot {
        x: slot.x + by,
        y: slot.y + by,
        width: (slot.width - 2. * by).max(1.),
        height: (slot.height - 2. * by).max(1.),
    }
}

/// What scrolls the tiles, shared by its clones. It is told from the start of the content whichever way they run: in a
/// mirrored window columns begin at the right end of what GPUI scrolls.
#[derive(Clone)]
pub(super) struct Scroll {
    pub handle: ScrollHandle,
    flow: Rc<Cell<Flow>>,
    /// How far it can be scrolled where it is told from the far end.
    from_end: Rc<Cell<Option<f32>>>,
    /// The item to bring into view when the tiles are laid out next.
    wanted: Rc<Cell<Option<usize>>>,
}

impl Default for Scroll {
    fn default() -> Self {
        Self {
            handle: ScrollHandle::new(),
            flow: Rc::new(Cell::new(Flow::Across)),
            from_end: Rc::default(),
            wanted: Rc::default(),
        }
    }
}

impl Scroll {
    /// How far it is scrolled, from the start of the content.
    pub(super) fn along(&self) -> f32 {
        let offset = self.handle.offset().map(f32::from);
        let along = match (self.flow.get(), self.from_end.get()) {
            (Flow::Across, _) => -offset.y,
            (Flow::Down, None) => -offset.x,
            (Flow::Down, Some(most)) => most + offset.x,
        };
        along.max(0.)
    }

    /// How long the view was along the way the tiles scrolled, when they were drawn last.
    pub(super) fn screen(&self) -> f32 {
        let Size { width, height } = self.handle.bounds().size.map(f32::from);
        match self.flow.get() {
            Flow::Across => height,
            Flow::Down => width,
        }
    }

    /// Goes on by `by` with tiles that were laid out anew under the view. What is left of a wheel's glide goes along,
    /// where [`Self::set`] ends it.
    pub(super) fn shift(&self, by: f32) {
        self.handle.shift(match self.flow.get() {
            Flow::Across => point(px(0.), px(-by)),
            Flow::Down if self.from_end.get().is_some() => point(px(by), px(0.)),
            Flow::Down => point(px(-by), px(0.)),
        });
    }

    /// Scrolls to `along`, which the next frame keeps inside the content.
    pub(super) fn set(&self, along: f32) {
        let along = along.max(0.);
        self.handle.set_offset(match (self.flow.get(), self.from_end.get()) {
            (Flow::Across, _) => point(px(0.), px(-along)),
            (Flow::Down, None) => point(px(-along), px(0.)),
            (Flow::Down, Some(most)) => point(px((along - most).min(0.)), px(0.)),
        });
    }

    /// The tiles run this way now and can be scrolled this far: it stays as far from their start as it was.
    pub(super) fn turn(&self, flow: Flow, most: f32) {
        let from_end = (flow == Flow::Down && i18n::is_rtl()).then_some(most);
        if (self.flow.get(), self.from_end.get()) != (flow, from_end) {
            let along = self.along();
            self.flow.set(flow);
            self.from_end.set(from_end);
            self.set(along);
        }
    }

    /// `item` is brought into view when the tiles are laid out next, when it is known how much of them is seen.
    pub(super) fn bring(&self, item: usize) {
        self.wanted.set(Some(item));
    }

    /// The tiles of `plan` are laid out in a view `screen` long: it is scrolled no further than they go, and as little
    /// as brings the wanted one into view. Says how far it is scrolled then.
    pub(super) fn lay(&self, plan: &Plan, screen: f32) -> f32 {
        let most = (plan.length() - screen).max(0.);
        self.turn(plan.flow(), most);
        if self.along() > most {
            self.set(most);
        }
        if let Some(item) = self.wanted.take() {
            let (from, to) = plan.line_of(item);
            // The last line comes with the space after it.
            let to = if plan.length() - to < plan.line_size() / 2. {
                plan.length()
            } else {
                to
            };
            let along = self.along();
            if from < along {
                self.set(from.min(most));
            } else if to > along + screen {
                self.set((to - screen).clamp(0., most));
            }
        }
        self.along()
    }
}
