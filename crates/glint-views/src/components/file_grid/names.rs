//! The layout of names: a small picture and a name in one line, down one column and on in the next. What a tile is and
//! does (its fills, presses, renaming, its box) is the grid's; only what stands in it is told here.

use super::item::{self, Said};
use super::rename;
use super::tile::{self, Frame, Paint, cloud_mark, lock_mark, pointer_handlers, sign, tile_box, under_name};
use crate::components::check_box::check_box;
use crate::components::file_list::lego;
use crate::kit::prelude::*;
use crate::{i18n, theme};
use glint_model::entries::{FileEntry, cloud_state, is_locked};
use glint_model::grid::{GridTile, NAMES_SIZES};
use glint_model::paths::shown_name;
use std::rc::Rc;

/// How wide a column is, in pixels at the usual text size, as the lengths below are.
const WIDE: f32 = 260.;
/// The height of a line and the side of its picture, for each size.
const LINES: [(f32, f32); NAMES_SIZES] = [(24., 16.), (32., 16.), (36., 20.), (40., 24.), (44., 32.)];
/// Between the picture and the name.
const GAP: f32 = 5.;
/// The side of the check box, which takes the picture's place.
const BOX: f32 = 20.;
/// A picture smaller than this shows what kind of file it is, and not what is in it.
const PICTURED: f32 = 32.;
/// The space around a tile in its cell.
pub(super) const INSET: f32 = 1.;

/// The measures of a line of `size`, 1 to [`NAMES_SIZES`], in pixels where a rem has `rem` of them.
pub(super) fn measures(size: usize, rem: f32) -> GridTile {
    let (height, icon) = LINES[size.clamp(1, NAMES_SIZES) - 1];
    let scale = rem / 16.;
    GridTile {
        width: WIDE * scale,
        height: height * scale,
        thumb: icon * scale,
    }
}

/// Whether pictures `side` wide show what is in a file.
pub(super) fn pictured(side: f32, rem: f32) -> bool {
    side >= PICTURED * rem / 16.
}

/// One line: the picture or the box, the name or the field it is changed in, and the item's marks.
pub(super) fn line(frame: &Rc<Frame>, i: usize, entry: &FileEntry, cx: &App) -> AnyElement {
    let t = &frame.tokens;
    let paint = Paint::of(frame, entry);
    let selected = paint.selected;
    let rename = frame.rename.as_ref().filter(|rename| rename.path == entry.path);
    let said = Said::of(frame, i, entry, &paint, cx);

    let shown = shown_name(&entry.name, entry.dir, frame.habits.extensions);
    let name = match rename {
        Some(rename) => rename::box_element(rename, t)
            .mt(px(0.))
            .flex_1()
            .when(!i18n::is_rtl(), Styled::text_left)
            .when(i18n::is_rtl(), Styled::text_right)
            .into_any_element(),
        None => tile::with_clicks(div(), tile::clicks_on(frame, &paint, entry))
            .id(("file-grid-name", i))
            .test_support()
            .min_w_0()
            .truncate()
            .child(isolate(shown.to_string()))
            .into_any_element(),
    };
    let content = row_start()
        .relative()
        .size_full()
        .min_w_0()
        .gap(rems(GAP / 16.))
        .px(space(1.))
        .text_size(theme::size::SM)
        .child(mark(frame, i, entry, selected, rename.is_some(), cx))
        .child(name)
        .children(said.note)
        .children(said.badge)
        .children(said.named)
        .children(cloud_state(entry).map(|state| sign(i, "cloud", cloud_mark(state, t), rems(0.875))))
        .children(is_locked(entry).then(|| sign(i, "lock", lock_mark(entry, t), rems(0.875))));

    let tile =
        tile_box(frame, i, &paint, said.faded, said.aria, &under_name(frame, entry)).rounded(theme::size::RADIUS_ROW);
    let cell = div().size_full().p(rems(INSET / 16.)).child(
        pointer_handlers(tile, frame, i, rename.is_some())
            .children(said.wash.map(|wash| wash.rounded(theme::size::RADIUS_ROW)))
            .child(content)
            .children(tile::lego_badge(frame, i, entry, cx).map(lego::row_overlay)),
    );
    tile::hop_target(cell, frame, i, entry).into_any_element()
}

/// The item's small picture. Where boxes are the habit, a selected item has its box there, and any other while the
/// pointer is on the picture.
fn mark(frame: &Frame, i: usize, entry: &FileEntry, selected: bool, renaming: bool, cx: &App) -> AnyElement {
    const GROUP: &str = "file-grid-mark";
    let side = frame.tile.thumb;
    let place = side.max(BOX * frame.rem / 16.);
    let picture = div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(item::picture(frame, entry, side, cx));
    let cell = div()
        .id(("file-grid-picture", i))
        .test_support()
        .relative()
        .flex_none()
        .size(px(place));
    if !frame.habits.check_boxes || renaming {
        return cell.child(picture).into_any_element();
    }
    let on_box = frame.on_box.clone();
    let name = SharedString::from(entry.name.clone());
    let square = check_box(
        ("file-grid-check", i),
        name,
        selected,
        &frame.tokens,
        move |window, cx| on_box(&i, window, cx),
    )
    .absolute()
    .inset_0();
    if selected {
        return cell.child(square).into_any_element();
    }
    cell.group(GROUP)
        .child(picture.group_hover(GROUP, |picture| picture.opacity(0.)))
        .child(square.opacity(0.).group_hover(GROUP, |square| square.opacity(1.)))
        .into_any_element()
}
