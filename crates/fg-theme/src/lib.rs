//! Files' look on Glint's views: the Fluent colors of Windows 11, which Files draws with, put into Glint's
//! theme tokens. The accent stays Windows' own, as Glint already takes it from there, and so do the colors
//! Fluent has nothing for (the loading sweep, good news and warnings, errors, code).

// A test panics when it fails. The workspace's check-private-items also makes missing_panics_doc ask every test
// function for a section saying so.
#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

mod fluent;
mod palette;

pub use palette::{FilesPalette, files_palette, palette};

use fluent::{DARK, LIGHT, argb};
use glint_kit::theme::{Looks, Tokens, set_token_hook};
use gpui_kit::App;

/// Glint's tokens `base` with Files' Fluent colors in place of Glint's own. A [`glint_kit::theme::TokenHook`].
#[must_use]
#[expect(
    clippy::needless_pass_by_value,
    reason = "a TokenHook takes Glint's tokens and gives back its own"
)]
pub fn files_tokens(base: Tokens, _looks: &Looks) -> Tokens {
    let fluent = if base.dark { &DARK } else { &LIGHT };
    Tokens {
        chrome: argb(fluent.base),
        sheet: argb(fluent.layer),
        // The layer over the base, opaque: what a header the rows scroll under, or a menu, must hide them with.
        background: argb(fluent.layer_opaque),
        card: argb(fluent.card),
        popover: argb(fluent.flyout),
        foreground: argb(fluent.text),
        popover_foreground: argb(fluent.text),
        muted_foreground: argb(fluent.text_secondary),
        stroke: argb(fluent.control_stroke),
        border: argb(fluent.divider),
        accent: argb(fluent.subtle_secondary),
        pressed: argb(fluent.subtle_tertiary),
        selected: argb(fluent.subtle_secondary),
        selected_hover: argb(fluent.subtle_tertiary),
        field: argb(fluent.control),
        field_focus: argb(fluent.control_input_active),
        input: argb(fluent.control_stroke),
        ..base
    }
}

/// Makes every theme Glint applies from now on Files' ([`files_tokens`]), and applies it.
pub fn init(cx: &mut App) {
    set_token_hook(cx, files_tokens);
}

#[cfg(test)]
mod tests;
