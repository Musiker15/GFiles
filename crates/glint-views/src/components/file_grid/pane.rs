//! What a frame of the grid is made from: the pane's tab copied out, the layout measured, the scroll kept and the
//! tiles gathered.

use super::{
    App, Cell, Context, DropOver, FileGrid, Flow, GridLayout, GridRoom, GridTile, LAST_SIZE, Measured, Metrics,
    MouseDownEvent, MouseUpEvent, PaneView, Path, Pixels, Plan, Rc, Size, SortPlace, SortScope, TileCell, ViewMode,
    Window, ahead, cards, empty, handler, lego, names, px, settle, size, state, theme, tile,
};
use crate::components::check_box;
use crate::components::file_list::HeadPart;
use crate::components::file_list::calm::LeftOut;
use crate::components::file_list::row_height;
use crate::explorer::{GroupLayout, Rows};
use glint_model::grid::{TileSize, cards_size, names_size};
use glint_model::habits::habits;
use glint_model::paths::RelativeTo;

/// How the tiles of a layout follow each other: names fill columns, everything else rows.
pub(super) fn flow_of(layout: ViewMode) -> Flow {
    if layout == ViewMode::Names {
        Flow::Down
    } else {
        Flow::Across
    }
}

/// The groups the tiles of `rows` stand in, each under its head. Rows on their way to or from the list can have heads
/// that are only the list's: where the grid has none, and a search's parts.
pub(super) fn heads(rows: &Rows) -> Option<&GroupLayout> {
    rows.groups()
        .filter(|groups| habits().all_layouts && groups.sections.is_none())
}

/// Whether pictures `side` wide show what is in a file in `layout`, and not only its kind.
pub(super) fn pictured(layout: ViewMode, side: f32, rem: f32) -> bool {
    layout != ViewMode::Names || names::pictured(side, rem)
}

impl FileGrid {
    /// What the pane's active tab holds, or `None` when the pane has no tab.
    pub(super) fn pane_view(&self, cx: &App) -> Option<PaneView> {
        let explorer = self.explorer.read(cx);
        let tab = explorer.pane_tab(self.pane)?;
        let view_key = tab.view_key();
        let recycled = tab.is_recycle_bin();
        let gallery = tab.location.is_gallery();
        let search = tab.find.is_some();
        let scope = SortScope {
            place: if recycled {
                SortPlace::RecycleBin
            } else if gallery {
                SortPlace::Gallery
            } else {
                SortPlace::Folder
            },
            in_search: search,
            in_archive: tab.archive().is_some(),
        };
        // The sizes "Folder sizes" measured for this folder (a search's results come from many folders).
        let run = explorer.size_run(&tab.location).filter(|_| !search);
        // How the items differ from the other pane's (search results have none).
        let diffs = explorer.comparison_of(tab.id).filter(|_| !search);
        let alike = diffs
            .as_ref()
            .filter(|_| explorer.dual_view.diff_only)
            .map(|diffs| diffs.alike())
            .unwrap_or_default();
        // A search speaks for itself; a plain folder, the Gallery and Recent by what the listing holds.
        let place = if gallery {
            empty::Place::Gallery
        } else if tab.location.is_recent() {
            empty::Place::Recent
        } else {
            empty::Place::Plain
        };
        let left_out = LeftOut::of(explorer, tab).map(empty::Empty::LeftOut);
        let empty = match &tab.find {
            Some(find) if left_out.is_some() && !find.running && find.error.is_none() => left_out,
            Some(find) => {
                let run = empty::Search {
                    query: find.query.clone(),
                    scope: find.scope.clone(),
                    running: find.running,
                    error: find.error.clone(),
                    skipped: find.skipped.clone(),
                };
                empty::Empty::of_search(&run, tab.rows.count() == 0, state::settings(cx).show_hidden)
            }
            None => (tab.rows.count() == 0 && tab.listing.is_some()).then(|| {
                let listed = tab.entries().len();
                left_out
                    .unwrap_or_else(|| empty::Empty::of(&tab.filter, recycled, listed, scope.in_archive, alike, place))
            }),
        };
        // The grid can be drawn once more as its tab turns into a list.
        let layout = if tab.view.tiled() { tab.view } else { self.layout };
        Some(PaneView {
            tab_id: tab.id,
            rows: tab.rows.clone(),
            selection: tab.selection.clone(),
            sort: tab.sort,
            order: tab.order(),
            lane: tab.id.to_string(),
            scope,
            // The tiles say where each result is from the folder's text.
            searched: tab
                .find
                .as_ref()
                .map(|find| find.scope.text().into_owned())
                .unwrap_or_default(),
            inactive: explorer.is_split() && explorer.active_pane() != self.pane,
            layout,
            tile_size: tab.tile_size(state::settings(cx)),
            names: state::settings(cx).grid.names,
            flashed: explorer.flashed().clone(),
            cut: explorer.cut_paths().clone(),
            saved: explorer.saved_scroll(tab.id, &format!("{view_key}:{}", layout.key())),
            sizes: run.map(|run| run.sizes.clone()),
            measuring: run.is_some_and(|run| run.running),
            diffs,
            empty,
            view_key,
        })
    }

    /// The tiles are not the ones drawn last. Where they are the same ones with a few more or fewer, in the
    /// same layout, the tiles in view go to their places from where they were (`settle.rs`); anything else is
    /// simply shown. Before the scroll is kept: it is told from what was drawn last.
    pub(super) fn settle_tiles(&mut self, pane: &PaneView, m: &Measured, window: &Window, cx: &App) {
        let same_place = self.placed_for.as_ref() == Some(&(pane.tab_id, pane.grid_key()));
        let same_order = self.settle.order.replace(pane.order) == Some(pane.order);
        let same_layout = self.same_layout(m);
        let Some(old) = self.drawn.as_ref().filter(|old| !old.same_lists(&pane.rows)) else {
            // The same tiles, laid out anew: they are where that puts them.
            if !same_layout {
                self.settle.tiles = None;
            }
            return;
        };
        // A folder being read and a search still finding bring their tiles in as they come.
        let tab = self.explorer.read(cx).pane_tab(self.pane);
        let coming = tab.is_none_or(|tab| tab.loading || tab.find.as_ref().is_some_and(|find| find.running));
        // The way between two places is reckoned in whole lines of tiles, which groups break.
        let grouped = heads(old).is_some() || heads(&pane.rows).is_some();
        let settles = same_place && same_order && same_layout && !grouped && !coming && !cx.reduce_motion();
        self.settle.tiles = settles
            .then(|| {
                let view = settle::View {
                    top: self.scroll_top(),
                    tall: m.screen,
                    row: m.layout.row_height,
                    cols: m.cols,
                    lines: m.plan.lines(),
                    drawn: self.settle.painted.lines(),
                };
                let (before, now) = (self.settle.tiles.as_deref(), cx.background_executor().now());
                settle::Settle::between(old, &pane.rows, &view, before, now)
            })
            .flatten()
            .map(|settle| Rc::new(settle.with_images(&self.settle.painted, window)));
    }

    /// The layout of this frame: tiles of the tab's size, as they fill the room the pane has. The view's box is
    /// `wide` in this frame, and so is the body under the header: the tiles are laid out for the width there is
    /// now, not for the one the body was drawn at last (a pane opened beside this one would show one frame of
    /// tiles in the rows of the wider grid).
    pub(super) fn measure(
        &mut self,
        pane: &PaneView,
        wide: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Measured {
        let mut body = self.body.get().size;
        if body.width > px(0.) && wide > px(0.) {
            body.width = wide;
        }
        let last = LAST_SIZE.with_borrow_mut(|last| {
            if body.width > px(0.) {
                last.insert(self.pane, body);
            } else if wide > px(0.) {
                // Not drawn yet: as high as the pane's grid was last.
                let height = last.get(&self.pane).map_or(px(0.), |size| size.height);
                last.insert(self.pane, size(wide, height));
            }
            last.get(&self.pane).copied()
        });
        let guess = || size(window.viewport_size().width, px(0.));
        let Size { width, height } = last.unwrap_or_else(guess).map(f32::from);
        let rem = f32::from(window.rem_size());
        // The scroll bar sits over a gutter at the end of the list, so the tiles never run under it.
        let gutter = rem * 0.75;
        let room = GridRoom {
            width: (width - gutter).max(0.0),
            height: (height > 0.0).then_some(height),
            rem,
            scale: window.scale_factor(),
            names: pane.names,
            photos: pane.layout == ViewMode::Photos,
        };
        self.layout = pane.layout;
        let (tile, square, inset) = match pane.layout {
            ViewMode::Names => {
                let tile = names::measures(names_size(), rem);
                (tile, tile.thumb, names::INSET * rem / 16.)
            }
            ViewMode::Cards => {
                let tile = cards::measures(cards_size(), rem);
                (tile, tile.thumb, cards::INSET * rem / 16.)
            }
            ViewMode::Photos => {
                let wall = room.wall(pane.tile_size);
                let usual = wall.usual();
                self.cue_zoom(pane, usual.height, |size| room.wall(size).usual().height, window);
                let tile = room.tile_in(usual.height, usual.height);
                (tile, tile.thumb, wall.inset())
            }
            _ => {
                let tile = self.zoomed_tile(pane, room, window);
                let square = self.settled_size(pane, room, tile.thumb, last.is_some(), cx);
                (tile, square, rem * 0.125)
            }
        };
        self.thumb = tile.thumb;
        // What the tiles can fill: the bar is at the end of the rows, or under the columns.
        let body_height = f32::from(body.height);
        let flow = flow_of(pane.layout);
        let (space, edge, screen) = match flow {
            Flow::Across => ((room.width, body_height), room.width, body_height),
            Flow::Down => ((width, (body_height - gutter).max(0.0)), width, width),
        };
        let cell = TileCell {
            width: tile.width,
            height: tile.height,
        };
        let band = f32::from(row_height().to_pixels(px(rem)));
        let (plan, held) = if room.photos {
            self.lay_photos(pane, &room, (band, screen), cx)
        } else {
            (Self::even_plan(pane, (flow, cell), space, (room.pad(), band)), None)
        };
        Measured {
            width,
            body_height,
            room,
            guessed: last.is_none(),
            cols: plan.per_line(),
            tile,
            square,
            inset,
            layout: GridLayout {
                cols: plan.per_line(),
                row_height: plan.line_size(),
            },
            plan,
            held,
            edge,
            screen,
        }
    }

    /// Tiles that are all alike, in a `space` as wide and as tall as that, `pad` in from either side, under heads as tall
    /// as `head`.
    fn even_plan(
        pane: &PaneView,
        (flow, cell): (Flow, TileCell),
        space: (f32, f32),
        (pad, head): (f32, f32),
    ) -> Rc<Plan> {
        let firsts: Vec<usize> = heads(&pane.rows)
            .map(|groups| groups.headers.iter().map(|head| head.first).collect())
            .unwrap_or_default();
        Rc::new(Plan::new(flow, cell, space, pad, head, pane.rows.len(), &firsts))
    }

    /// A tile of the grid as it fills `room`. Another size than the one drawn last, in the same folder: the tiles zoom
    /// to it about the pointer (the old size grows, or shrinks, into the new one) instead of jumping.
    fn zoomed_tile(&mut self, pane: &PaneView, room: GridRoom, window: &Window) -> GridTile {
        let tile = room.fit(pane.tile_size).tile;
        self.cue_zoom(pane, tile.width, |size| room.fit(size).tile.width, window);
        tile
    }

    /// The tiles are `side` large now. Where another size was drawn last in this place, of which `side_of` says how large its
    /// tiles are here, they zoom to it.
    fn cue_zoom(&mut self, pane: &PaneView, side: f32, side_of: impl Fn(TileSize) -> f32, window: &Window) {
        let same_place = self.placed_for.as_ref() == Some(&(pane.tab_id, pane.grid_key()));
        let drawn = self.zoomed_to.replace(pane.tile_size).filter(|_| same_place);
        if let Some(was) = drawn.map(side_of).filter(|was| (was - side).abs() > 0.01) {
            self.zooms += 1;
            self.zoom_cue = Some(crate::stage::Cue {
                serial: self.zooms,
                plan: crate::stage::Plan::Resize {
                    ratio: side / was.max(1.),
                    pivot: Some(window.mouse_position()),
                },
            });
        }
    }

    /// Scroll position: restored for a folder just opened; kept (around the focused tile) when the layout changes
    /// under it (a zoom, a resize, names or cards in place of tiles).
    pub(super) fn keep_scroll(&mut self, pane: &PaneView, m: &Measured, cx: &mut Context<Self>) {
        let place_key = (pane.tab_id, pane.grid_key());
        let turned = self
            .plan
            .clone()
            .filter(|_| self.placed_for.as_ref() != Some(&place_key) && self.showed(pane))
            .map(|was| {
                let along = self.scroll_top();
                let seen = was.seen(along, along + self.scroll.screen());
                let focus_row = Self::focus_index(&pane.rows, &pane.selection).filter(|row| seen.contains(row));
                match pane.rows.len().checked_sub(1) {
                    Some(last) if focus_row.is_none() => m.plan.line_of(seen.start.min(last)).0,
                    _ => m.plan.keep(&was, along, m.screen, focus_row),
                }
            });
        self.scroll.turn(m.plan.flow(), m.most());
        if self.placed_for.as_ref() != Some(&place_key) {
            self.placed_for = Some(place_key);
            self.autoscroll = None;
            self.type_ahead.reset();
            // In another layout of the same folder what was seen stays in view, wherever the keyboard is.
            self.scrolled_to = turned.and_then(|_| pane.selection.focus()).map(Path::to_path_buf);
            self.shown.set(0);
            self.set_scroll_top(match turned {
                _ if m.held.is_some() => m.held.map_or(0., |held| m.plan.top_with(held, m.screen)),
                Some(along) => along,
                None if pane.saved > 0.0 => m.wanted_top(m.plan.top(pane.saved)),
                None => 0.0,
            });
            // What was held in the folder before says nothing of this one.
            self.photos.held = None;
            self.saved_place = Some(pane.saved);
            let (thumbs, scope_key) = (self.thumbs.clone(), pane.grid_key());
            // The tab's folder changed: what it waited for is dropped, and the burst is timed from here.
            thumbs.update(cx, |thumbs, cx| {
                thumbs.forget_lane(&pane.lane, cx);
                thumbs.time(&pane.lane, &scope_key, cx);
            });
        } else if let Some(held) = m.held {
            if self.drawn.as_ref().is_some_and(|old| old.same_lists(&pane.rows)) {
                self.move_marquee(&m.plan);
            }
            self.hold_photos(held, m);
        } else if let Some(was) = self.plan.clone().filter(|_| !self.same_layout(m)) {
            // Looking the focused item up is a scan of the rows, so it is done only when it is needed.
            let focus_row = Self::focus_index(&pane.rows, &pane.selection);
            self.set_scroll_top(m.plan.keep(&was, self.scroll_top(), m.screen, focus_row));
        }
        self.plan = Some(m.plan.clone());
        self.drawn = Some(pane.rows.clone());
        self.metrics = Some(Metrics {
            cols: m.cols,
            row_height: m.layout.row_height,
            edge: m.edge,
            inset: m.inset,
            rem: m.room.rem,
        });
    }

    /// Whether this is the folder that was drawn last, in whichever layout.
    pub(super) fn showed(&self, pane: &PaneView) -> bool {
        self.placed_for.as_ref().is_some_and(|(tab, key)| {
            let place = key.rsplit_once(':').map(|(place, _)| place);
            *tab == pane.tab_id && place == Some(pane.view_key.as_str())
        })
    }

    /// The focused item stays in view as the keyboard moves it.
    pub(super) fn follow_focus(&mut self, pane: &PaneView, m: &Measured) {
        let focus = pane.selection.focus().map(Path::to_path_buf);
        // The list gave way to the grid. Where the grid was left already shows the item the zoom was over: it
        // stays there, so going to the list and back comes back to the same place. Otherwise that item's row
        // goes under the pointer, where the list had it (the first one the list showed, with no pointer: to the
        // top), as near as the grid's ends allow.
        if let Some((path, under)) = self.landing.take()
            && let Some(at) = pane.rows.position_of(&path)
        {
            let (from, to) = m.plan.line_of(at);
            let along = self.scroll_top();
            if from < along || to - along > m.screen {
                // The list told how far down it was: that says nothing about columns.
                let down = under.filter(|_| m.plan.flow() == Flow::Across);
                let top = down.map_or(from, |y| f32::midpoint(from, to) - y);
                self.set_scroll_top(m.wanted_top(top));
            }
            // The zoom keeps what the pointer is on in view, not what the keyboard is on.
            if under.is_some() {
                self.scrolled_to.clone_from(&focus);
            }
        }
        if focus != self.scrolled_to {
            let row = Self::focus_index(&pane.rows, &pane.selection);
            if let Some(row) = row {
                self.scroll.bring(row);
            }
            self.awaits_row = focus.is_some() && row.is_none();
            self.scrolled_to.clone_from(&focus);
        }
    }

    /// Where the scroll is heading, one screenful of thumbnails is asked for ahead of it; and the place is
    /// remembered for the next visit, and the room there is for the next zoom.
    pub(super) fn track_scroll(&mut self, pane: &PaneView, m: &Measured, cx: &mut Context<Self>) {
        let scroll_top = self.scroll_top();
        if pictured(pane.layout, m.tile.thumb, m.room.rem) {
            self.scroll_ahead.follow(
                &self.thumbs,
                ahead::Scrolled {
                    lane: &pane.lane,
                    context: ahead::context_of(
                        &pane.lane,
                        &pane.view_key,
                        pane.rows.len(),
                        m.cols,
                        m.square,
                        m.room.scale,
                    ),
                    rows: &pane.rows,
                    plan: &m.plan,
                    top: scroll_top,
                    screen: m.screen,
                    square: m.square,
                    scale: m.room.scale,
                    room: &m.room,
                },
                cx,
            );
        }

        let place = m.plan.place(self.scroll_top());
        if self.saved_place != Some(place) {
            self.saved_place = Some(place);
            self.explorer.update(cx, |explorer, _| {
                explorer.save_scroll(pane.tab_id, &pane.grid_key(), place);
            });
        }
        if !m.guessed && pane.layout.zooms() && self.room.replace(m.room) != Some(m.room) {
            self.explorer
                .update(cx, |explorer, _| explorer.set_grid_room(self.pane, m.room));
        }
    }

    /// Everything the visible tiles need, gathered for this frame.
    pub(super) fn frame(
        &mut self,
        pane: PaneView,
        m: &Measured,
        drop_over: Option<&DropOver>,
        tokens: &theme::Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Rc<tile::Frame> {
        let (fresh, fresh_turn) = self.eased.read(pane.tab_id, &pane.selection, cx);
        let peeks = self.peeks.read(
            self.explorer.read(cx),
            (state::settings(cx).show_hidden, glint_model::entries::LeftOut::now()),
        );
        // The tiles on their way from the list's rows: drawn again each frame until they are in.
        let morph = self.morph.take().and_then(|morph| {
            let along = morph.progress(cx.background_executor().now())?;
            Some((morph, along))
        });
        if let Some((flying, _)) = &morph {
            self.morph = Some(flying.clone());
            window.request_animation_frame();
        }
        // And the ones on their way to their places since a few items came or went, unless they are flying.
        let settle = self.settle.tiles.take().filter(|_| morph.is_none()).and_then(|settle| {
            let along = settle.progress(cx.background_executor().now())?;
            Some((settle, along))
        });
        if let Some((settling, _)) = &settle {
            self.settle.tiles = Some(settling.clone());
            window.request_animation_frame();
        }
        // One more row is a lot where a row is over half the view: fewer, larger thumbnails.
        let tall = m.room.height.is_some_and(|height| m.layout.row_height * 2. > height);
        Rc::new(tile::Frame {
            habits: check_box::habits_in(self.explorer.read(cx)),
            morph,
            settle,
            painted: self.settle.painted.clone(),
            rem: m.room.rem,
            peeks,
            focus: pane.selection.focus().map(Path::to_path_buf),
            rows: pane.rows,
            selection: pane.selection,
            fresh,
            fresh_turn,
            inactive: pane.inactive,
            flashed: pane.flashed,
            cut: pane.cut,
            dragging: self.dragging.clone(),
            drop_tile: match drop_over {
                Some(DropOver::Tile(path) | DropOver::Lego { path, .. }) => Some(path.clone()),
                _ => None,
            },
            opening: self.held.waits_for().map(Path::to_path_buf),
            drop_pill: match drop_over {
                Some(DropOver::Lego { path, recipe }) => Some((path.clone(), lego::pill_text(recipe).to_string())),
                _ => None,
            },
            lego_arming: self
                .lego_hover
                .as_ref()
                .filter(|hover| !hover.ready && cx.has_active_drag())
                .map(|hover| (hover.path.clone(), hover.turn)),
            layout: pane.layout,
            tile: m.tile,
            room: m.room,
            inset: m.inset,
            square: m.square,
            names: pane.names,
            plan: m.plan.clone(),
            shapes: m.plan.has_photos().then(|| self.photos.shapes()),
            edge: m.edge,
            beyond: (!m.guessed).then_some(if tall { 1 } else { 2 }),
            place: pane.scope,
            sizes: pane.sizes,
            measuring: pane.measuring,
            diffs: pane.diffs,
            scope: RelativeTo::new(&pane.searched),
            lane: pane.lane,
            scale: m.room.scale,
            tokens: tokens.clone(),
            thumbs: self.thumbs.clone(),
            covers: (pane.layout.zooms() && state::settings(cx).grid.folder_pictures).then(|| self.covers.clone()),
            facts: self.facts.clone(),
            facts_key: pane.view_key,
            asked: self.asked.clone(),
            viewer: cx.entity_id(),
            shown: self.shown.clone(),
            arriving: Cell::new(false),
            scrub: self.scrub.current(),
            on_down: handler(cx, |this, (i, event): &(usize, MouseDownEvent), window, cx| {
                this.tile_down(*i, event, window, cx);
            }),
            name_click: self.name_click.clone(),
            on_box: handler(cx, |this, i: &usize, window, cx| this.box_down(*i, window, cx)),
            on_right_up: handler(cx, |this, (i, event): &(usize, MouseUpEvent), _, cx| {
                this.tile_context_menu(*i, event, cx);
            }),
            on_hover: handler(cx, |this, (i, hovered): &(usize, bool), window, cx| {
                this.tile_hover(*i, *hovered, window, cx);
            }),
            on_head: handler(
                cx,
                |this, (group, part, event): &(usize, HeadPart, MouseDownEvent), window, cx| {
                    this.head_down(*group, *part, event, window, cx);
                },
            ),
            rename: self.rename_view(cx),
        })
    }
}
