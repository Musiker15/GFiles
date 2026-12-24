//! Files' look on Glint's views: the Fluent colors of Windows 11, which Files draws with, put into Glint's
//! theme tokens. The accent is Windows' own, as Glint already takes it from there, or the green of `GFiles`' logo. The
//! colors Fluent has nothing for stay Glint's (good news and warnings, errors, code).

// A test panics when it fails. The workspace's check-private-items also makes missing_panics_doc ask every test
// function for a section saying so.
#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

mod fluent;
mod material;
mod palette;

pub use material::{follow_windows, set_material};
pub use palette::{FilesPalette, files_palette, hard_to_read, palette, set_colors};

pub use fluent::argb;
use fluent::{DARK, LIGHT};
use glint_kit::theme::{Looks, Tokens, WindowsAccent, set_app_accent, set_token_hook};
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

/// The green of the logo (`assets/logo/GFiles.svg`), the accent where Windows' isn't chosen. The logo's folder goes
/// from [`LOGO`]'s second lighter shade, which fills in the dark, to its base. What fills in the light is a little
/// darker than that, for white text on it to have 4.5:1.
pub const LOGO: WindowsAccent = WindowsAccent {
    accent: [0x0B, 0x8C, 0x64],
    light: [[0x15, 0xA6, 0x77], [0x1F, 0xC0, 0x8A], [0x5F, 0xD9, 0xAE]],
    dark: [[0x0A, 0x80, 0x5B], [0x0A, 0x66, 0x4A], [0x0A, 0x4F, 0x3C]],
};

/// Makes every theme Glint applies from now on Files' ([`files_tokens`]), with the logo's green for Glint's pink, and
/// applies it.
pub fn init(cx: &mut App) {
    set_app_accent(cx, LOGO);
    set_token_hook(cx, files_tokens);
    material::init(cx);
}

#[cfg(test)]
mod tests;
