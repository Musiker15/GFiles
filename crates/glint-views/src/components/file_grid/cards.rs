//! The layout of cards: a picture and, beside or under it, the name, the kind, a line of the item's own, its size and
//! its marks. What a card is and does as a tile (its fills, presses, renaming, its box) is the grid's.

use super::item::{self, Said};
use super::rename;
use super::tile::{
    self, Frame, Paint, cloud_mark, corner_box, lock_mark, pointer_handlers, sign, tile_box, under_name,
};
use crate::components::file_list::lego;
use crate::components::row_facts::{Media, MediaState, dimensions_text, duration_text};
use crate::kit::prelude::*;
use crate::{i18n, t, theme};
use glint_model::entries::{FileEntry, MediaFacts, cloud_state, is_locked};
use glint_model::file_types::type_label;
use glint_model::format::format_date;
use glint_model::grid::{CARDS_SIZES, GridTile, cards_size};
use glint_model::paths::shown_name;
use glint_model::tiles::Cell;
use std::rc::Rc;

/// Half of what is between two cards, in pixels at the usual text size, as the lengths below are.
pub(super) const INSET: f32 = 4.;

/// The measures of a card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Look {
    pub cell: Cell,
    /// The part the picture stands in.
    pub picture: Cell,
    /// The side of the picture.
    pub icon: f32,
    /// The text is beside the picture, not under it, and leaves out the item's own line.
    pub beside: bool,
    /// How many lines a name has at most.
    pub name_lines: usize,
}

/// The card of `size`, 1 to [`CARDS_SIZES`].
pub(super) fn look(size: usize) -> Look {
    let under = |width, picture, text, icon, name_lines| Look {
        cell: Cell {
            width,
            height: picture + text,
        },
        picture: Cell { width, height: picture },
        icon,
        beside: false,
        name_lines,
    };
    match size.clamp(1, CARDS_SIZES) {
        1 => Look {
            cell: Cell {
                width: 300.,
                height: 104.,
            },
            picture: Cell {
                width: 104.,
                height: 104.,
            },
            icon: 64.,
            beside: true,
            name_lines: 2,
        },
        2 => under(240., 96., 144., 64., 2),
        3 => under(280., 128., 144., 80., 2),
        _ => under(320., 160., 128., 96., 1),
    }
}

/// The room a card of `size` takes with what is between it and the next, in pixels where a rem has `rem` of them.
pub(super) fn measures(size: usize, rem: f32) -> GridTile {
    let look = look(size);
    let scale = rem / 16.;
    GridTile {
        width: (look.cell.width + 2. * INSET) * scale,
        height: (look.cell.height + 2. * INSET) * scale,
        thumb: look.icon * scale,
    }
}

/// What the cards need read of the files they show: none of it where they leave out the line it is for.
pub(super) fn media() -> Media {
    if look(cards_size()).beside {
        Media::None
    } else {
        Media::AndVersions
    }
}

/// The line of its own that says most of `entry`: the pixels of a picture or a video, how long a song or a video is, a
/// program's version, or when anything else was modified. `None` while a file that may say more isn't read yet.
pub(super) fn extra(entry: &FileEntry, facts: MediaState<'_>) -> Option<String> {
    if let MediaState::Said(facts) = facts
        && let Some(said) = of_its_own(facts)
    {
        return Some(said);
    }
    if entry.modified == 0 || (!facts.is_read() && Media::AndVersions.reads(entry)) {
        return None;
    }
    let date = format_date(entry.modified, None, i18n::language());
    Some(t!("Modified: {date}", date = date).to_string())
}

fn of_its_own(facts: &MediaFacts) -> Option<String> {
    let dimensions = dimensions_text(facts);
    if !dimensions.is_empty() {
        return Some(t!("Dimensions: {size}", size = dimensions).to_string());
    }
    let duration = duration_text(facts);
    if !duration.is_empty() {
        return Some(t!("Duration: {time}", time = duration).to_string());
    }
    let version = facts.version.as_deref()?;
    Some(t!("Version: {version}", version = version).to_string())
}

/// The part of the card its picture stands in.
fn picture_part(frame: &Frame, look: &Look, i: usize, entry: &FileEntry, cx: &App) -> impl IntoElement + use<> {
    div()
        .id(("file-grid-picture", i))
        .test_support()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .bg(frame.tokens.muted.opacity(0.5))
        .map(|part| match (look.beside, i18n::is_rtl()) {
            (true, false) => part.rounded_l(theme::size::RADIUS_LG),
            (true, true) => part.rounded_r(theme::size::RADIUS_LG),
            (false, _) => part.rounded_t(theme::size::RADIUS_LG),
        })
        .map(|part| {
            if look.beside {
                part.w(rems(look.picture.width / 16.)).h_full()
            } else {
                part.h(rems(look.picture.height / 16.)).w_full()
            }
        })
        .child(item::picture(frame, entry, frame.tile.thumb, cx))
}

/// The item's name, or the box it is changed in.
fn name(frame: &Frame, look: &Look, i: usize, entry: &FileEntry) -> AnyElement {
    if let Some(rename) = frame.rename.as_ref().filter(|rename| rename.path == entry.path) {
        return rename::box_element(rename, &frame.tokens)
            .mt(px(0.))
            .when(!i18n::is_rtl(), Styled::text_left)
            .when(i18n::is_rtl(), Styled::text_right)
            .into_any_element();
    }
    let shown = shown_name(&entry.name, entry.dir, frame.habits.extensions);
    tile::with_clicks(div(), tile::clicks_on(frame, &Paint::of(frame, entry), entry))
        .id(("file-grid-name", i))
        .test_support()
        .w_full()
        .line_clamp(look.name_lines)
        .text_ellipsis()
        .text_size(theme::size::SM)
        .line_height(rems(1.25))
        .font_weight(FontWeight::SEMIBOLD)
        .child(isolate(shown.to_string()))
        .into_any_element()
}

/// One of the quiet lines under the name.
fn quiet(id: (&'static str, usize), text: String, t: &theme::Tokens) -> impl IntoElement + use<> {
    div()
        .id(id)
        .test_support()
        .w_full()
        .flex_none()
        .truncate()
        .text_size(theme::size::XS)
        .line_height(rems(1.))
        .text_color(t.muted_foreground)
        .child(isolate(text))
}

/// What the card says: the name and the kind at the top; the line of the item's own, its size and its marks at the
/// foot.
fn text_part(
    frame: &Frame,
    look: &Look,
    i: usize,
    entry: &FileEntry,
    marks: Div,
    size: &str,
    cx: &App,
) -> impl IntoElement + use<> {
    let t = &frame.tokens;
    let own = (!look.beside)
        .then(|| extra(entry, frame.facts.read(cx).media_of(&frame.facts_key, entry)))
        .flatten();
    // Two lines of a name just fit beside the picture.
    let gap = rems(if look.beside { 0.125 } else { 0.25 });
    let part = || div().flex().flex_col().gap(gap).min_w_0();
    part()
        .flex_1()
        .min_h_0()
        .justify_between()
        .overflow_hidden()
        .px(rems(0.75))
        .py(rems(0.25))
        .when(i18n::is_rtl(), Styled::text_right)
        .child(
            part()
                .child(name(frame, look, i, entry))
                .child(quiet(("file-grid-kind", i), type_label(entry), t)),
        )
        .child(
            part()
                .children(own.map(|own| quiet(("file-grid-own", i), own, t)))
                .children((!size.is_empty()).then(|| quiet(("file-grid-size", i), size.to_string(), t)))
                .child(marks),
        )
}

/// One card.
pub(super) fn card(frame: &Rc<Frame>, i: usize, entry: &FileEntry, cx: &App) -> AnyElement {
    let t = &frame.tokens;
    let look = look(cards_size());
    let paint = Paint::of(frame, entry);
    let selected = paint.selected;
    let renaming = frame.rename.as_ref().is_some_and(|rename| rename.path == entry.path);
    let said = Said::of(frame, i, entry, &paint, cx);
    let under = under_name(frame, entry);
    let marks = row_start()
        .w_full()
        .min_w_0()
        .h(rems(1.))
        .overflow_hidden()
        .gap(space(1.))
        .children(said.named)
        .children(said.note)
        .children(said.badge)
        .child(div().flex_1())
        .children(cloud_state(entry).map(|state| sign(i, "cloud", cloud_mark(state, t), rems(1.))))
        .children(is_locked(entry).then(|| sign(i, "lock", lock_mark(entry, t), rems(1.))));

    let content = if look.beside {
        row_start()
    } else {
        div().flex().flex_col()
    }
    .items_stretch()
    .size_full()
    .child(picture_part(frame, &look, i, entry, cx))
    .child(text_part(frame, &look, i, entry, marks, &under, cx));
    let tile = tile_box(frame, i, &paint, said.faded, said.aria, &under);
    // The card's own ground lies under the fills of the tile.
    let ground = div()
        .size_full()
        .rounded(theme::size::RADIUS_LG)
        .bg(t.card)
        .shadow(vec![BoxShadow {
            color: t.border,
            offset: Point::default(),
            blur_radius: px(0.),
            spread_radius: px(1.),
            inset: false,
        }])
        .child(
            pointer_handlers(tile, frame, i, renaming)
                .children(said.wash.map(|wash| wash.rounded(theme::size::RADIUS_LG)))
                .child(content)
                .when(frame.habits.check_boxes && !renaming, |tile| {
                    tile.child(corner_box(frame, i, entry, selected))
                })
                .children(tile::lego_badge(frame, i, entry, cx).map(lego::row_overlay)),
        );
    let cell = div().size_full().p(rems(INSET / 16.)).child(ground);
    tile::hop_target(cell, frame, i, entry).into_any_element()
}
