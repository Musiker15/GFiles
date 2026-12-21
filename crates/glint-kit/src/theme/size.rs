//! Text sizes and corner radii. The text sizes are rems, so the text-size setting scales them (a rem is 14, 16 or 18
//! pixels, 16 by default); the radii are fixed pixels.

use gpui_kit::{AbsoluteLength, Length, Pixels, Rems, px, rems};
use std::sync::atomic::{AtomicU32, Ordering};

/// The smallest text (badges): 11 pixels at the default text size.
pub const XXS: Rems = rems(0.6875);
/// Small text: 12 pixels at the default text size.
pub const XS: Rems = rems(0.75);
/// 14 pixels at the default text size.
pub const SM: Rems = rems(0.875);
/// Small things inside larger ones, such as a flyout's rows.
pub const RADIUS_SM: Pixels = px(4.);
/// Buttons and fields.
pub const RADIUS: Pixels = px(6.);
/// Cards and banners.
pub const RADIUS_LG: Pixels = px(8.);
/// Dialogs.
pub const RADIUS_XL: Pixels = px(12.);
/// The sheet the files are on (its one corner, where the bar meets the rail), and what is as large on the
/// chrome or over the sheet: the address field, the dock's island.
pub const RADIUS_SHEET: Corner = Corner::Sheet;
/// A row's or a tile's highlight (hover, selection): a rounded fill inside its line.
pub const RADIUS_ROW: Corner = Corner::Row;

/// The bits of 6.0 and 10.0, Glint's own radii of a row and a sheet. Process-wide and read as things are drawn.
static ROW_BITS: AtomicU32 = AtomicU32::new(0x40c0_0000);
static SHEET_BITS: AtomicU32 = AtomicU32::new(0x4120_0000);

/// A corner whose radius an app that embeds these views can set ([`set_corners`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    /// Of a row or a tile: 6 pixels.
    Row,
    /// Of a large sheet and what floats: 10 pixels.
    Sheet,
}

impl Corner {
    /// Its radius now.
    #[must_use]
    pub fn pixels(self) -> Pixels {
        let bits = match self {
            Self::Row => &ROW_BITS,
            Self::Sheet => &SHEET_BITS,
        };
        px(f32::from_bits(bits.load(Ordering::Relaxed)))
    }
}

/// Sets the corners of rows and of sheets, for the whole process. What is on screen takes them when it is next drawn.
pub fn set_corners(row: Pixels, sheet: Pixels) {
    ROW_BITS.store(row.as_f32().to_bits(), Ordering::Relaxed);
    SHEET_BITS.store(sheet.as_f32().to_bits(), Ordering::Relaxed);
}

impl From<Corner> for Pixels {
    fn from(corner: Corner) -> Self {
        corner.pixels()
    }
}

impl From<Corner> for AbsoluteLength {
    fn from(corner: Corner) -> Self {
        corner.pixels().into()
    }
}

impl From<Corner> for Length {
    fn from(corner: Corner) -> Self {
        corner.pixels().into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One test, since the radii are the process's: Glint's own first, then an app's, then Glint's again.
    #[test]
    fn corners_are_glints_until_an_app_sets_them() {
        assert_eq!((RADIUS_ROW.pixels(), RADIUS_SHEET.pixels()), (px(6.), px(10.)));
        set_corners(px(4.), px(8.));
        assert_eq!((RADIUS_ROW.pixels(), RADIUS_SHEET.pixels()), (px(4.), px(8.)));
        assert_eq!(AbsoluteLength::from(RADIUS_ROW), AbsoluteLength::from(px(4.)));
        assert_eq!(Length::from(RADIUS_SHEET), Length::from(px(8.)));
        set_corners(px(6.), px(10.));
        assert_eq!(RADIUS_ROW.pixels(), px(6.));
    }
}
