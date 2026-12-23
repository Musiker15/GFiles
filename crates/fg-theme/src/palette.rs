//! The Fluent colors Files' own chrome is drawn with that Glint's tokens have no role for: what lies on Mica, the
//! cards, their strokes. Always made from the tokens in use, so it follows every light, dark and accent change.

use crate::fluent::{DARK, LIGHT, Palette, argb};
use glint_kit::theme::{Tokens, tokens};
use gpui_kit::{App, Hsla, Rgba};

/// Files' chrome colors for one mode. Names are `WinUI`'s resources, see `fluent.rs`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FilesPalette {
    /// `LayerOnMicaBaseAltFillColorDefault`: the tab shown and the navigation toolbar.
    pub mica_layer: Hsla,
    /// `CardBackgroundFillColorSecondary`: the sidebar's and the command bar's cards.
    pub card_secondary: Hsla,
    /// `CardStrokeColorDefault`: the hairline round cards.
    pub card_stroke: Hsla,
    /// The file area's fill in the pane the keyboard is in.
    pub file_area: Hsla,
    /// The file area's fill in the other pane (`CardBackgroundFillColorSecondary`).
    pub file_area_inactive: Hsla,
    /// `ControlFillColorDefault`: the omnibar, a selected sidebar item.
    pub control: Hsla,
    /// `ControlFillColorSecondary`.
    pub control_secondary: Hsla,
    /// `ControlFillColorTertiary`.
    pub control_tertiary: Hsla,
    /// `SubtleFillColorSecondary`: what the pointer is over.
    pub subtle_secondary: Hsla,
    /// `SubtleFillColorTertiary`: what is held down.
    pub subtle_tertiary: Hsla,
    /// `DividerStrokeColorDefault`.
    pub divider: Hsla,
    /// `TextFillColorPrimary`.
    pub text: Hsla,
    /// `TextFillColorSecondary`.
    pub text_secondary: Hsla,
    /// `TextFillColorTertiary`.
    pub text_tertiary: Hsla,
    /// `ControlStrongStrokeColorDefault`.
    pub track: Hsla,
    /// `AccentFillColorDefault`: Windows' accent, as the tokens have it.
    pub accent: Hsla,
}

/// The color at `t` (0 to 1) of the way from `a` to `b`, in as much of each as it is opaque, as the tokens go
/// (`glint_kit::theme`). At the ends it is `a` and `b` themselves.
fn between(a: Hsla, b: Hsla, t: f32) -> Hsla {
    if t <= 0. {
        return a;
    }
    if t >= 1. {
        return b;
    }
    let (from, to) = (Rgba::from(a), Rgba::from(b));
    let (of_a, of_b) = (from.a * (1. - t), to.a * t);
    let alpha = of_a + of_b;
    if alpha <= 0. {
        return a;
    }
    let part = |a: f32, b: f32| (a * of_a + b * of_b) / alpha;
    Rgba {
        r: part(from.r, to.r),
        g: part(from.g, to.g),
        b: part(from.b, to.b),
        a: alpha,
    }
    .into()
}

/// The palette that goes with `tokens`: how dark they are picks Fluent's light or dark values, and those between the two
/// while the theme turns. Their accent is Windows'.
#[must_use]
pub fn files_palette(tokens: &Tokens) -> FilesPalette {
    let at = |of: fn(&Palette) -> u32| between(argb(of(&LIGHT)), argb(of(&DARK)), tokens.darkness);
    FilesPalette {
        mica_layer: at(|f| f.mica_layer),
        card_secondary: at(|f| f.card_secondary),
        card_stroke: at(|f| f.card_stroke),
        file_area: at(|f| f.file_area),
        file_area_inactive: at(|f| f.card_secondary),
        control: at(|f| f.control),
        control_secondary: at(|f| f.control_secondary),
        control_tertiary: at(|f| f.control_tertiary),
        subtle_secondary: at(|f| f.subtle_secondary),
        subtle_tertiary: at(|f| f.subtle_tertiary),
        divider: at(|f| f.divider),
        text: at(|f| f.text),
        text_secondary: at(|f| f.text_secondary),
        text_tertiary: at(|f| f.text_tertiary),
        track: at(|f| f.track),
        accent: tokens.primary,
    }
}

/// The palette for the theme in use now. Cheap: a dozen colors from the tokens.
#[must_use]
pub fn palette(cx: &App) -> FilesPalette {
    files_palette(tokens(cx))
}
