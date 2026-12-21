//! The Fluent colors Files' own chrome is drawn with that Glint's tokens have no role for: what lies on Mica, the
//! cards, their strokes. Always made from the tokens in use, so it follows every light, dark and accent change.

use crate::fluent::{DARK, LIGHT, argb};
use glint_kit::theme::{Tokens, tokens};
use gpui_kit::{App, Hsla};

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

/// The palette that goes with `tokens`: their mode picks Fluent's light or dark values, their accent is Windows'.
#[must_use]
pub fn files_palette(tokens: &Tokens) -> FilesPalette {
    let fluent = if tokens.dark { &DARK } else { &LIGHT };
    FilesPalette {
        mica_layer: argb(fluent.mica_layer),
        card_secondary: argb(fluent.card_secondary),
        card_stroke: argb(fluent.card_stroke),
        file_area: argb(fluent.file_area),
        file_area_inactive: argb(fluent.card_secondary),
        control: argb(fluent.control),
        control_secondary: argb(fluent.control_secondary),
        control_tertiary: argb(fluent.control_tertiary),
        subtle_secondary: argb(fluent.subtle_secondary),
        subtle_tertiary: argb(fluent.subtle_tertiary),
        divider: argb(fluent.divider),
        text: argb(fluent.text),
        text_secondary: argb(fluent.text_secondary),
        text_tertiary: argb(fluent.text_tertiary),
        track: argb(fluent.track),
        accent: tokens.primary,
    }
}

/// The palette for the theme in use now. Cheap: a dozen colors from the tokens.
#[must_use]
pub fn palette(cx: &App) -> FilesPalette {
    files_palette(tokens(cx))
}
