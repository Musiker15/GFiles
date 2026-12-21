//! Windows 11's Fluent colors, as `WinUI` defines them for both modes, in `microsoft/microsoft-ui-xaml`:
//! `controls/dev/CommonStyles/Common_themeresources_any.xaml` (the `Light` and `Default` dictionaries) and
//! `controls/dev/Materials/Acrylic/AcrylicBrush_themeresources.xaml` for the menus' fallback fill.

use gpui_kit::Hsla;

/// A color written as XAML writes it, `#AARRGGBB`, given as `0xAARRGGBB`.
pub(crate) fn argb(hex: u32) -> Hsla {
    let [a, r, g, b] = hex.to_be_bytes();
    gpui_kit::Rgba {
        r: f32::from(r) / 255.,
        g: f32::from(g) / 255.,
        b: f32::from(b) / 255.,
        a: f32::from(a) / 255.,
    }
    .into()
}

/// The Fluent resources Files' surfaces are drawn with, for one mode.
pub(crate) struct Palette {
    /// `SolidBackgroundFillColorBase`: the window, under Mica's fallback.
    pub base: u32,
    /// `SolidBackgroundFillColorTertiary`: the layer over the base, opaque.
    pub layer_opaque: u32,
    /// `LayerFillColorDefault`: the content's layer over the window.
    pub layer: u32,
    /// `CardBackgroundFillColorDefault`.
    pub card: u32,
    /// `AcrylicInAppFillColorDefaultBrush`'s fallback color: menus and flyouts.
    pub flyout: u32,
    /// `TextFillColorPrimary`.
    pub text: u32,
    /// `TextFillColorSecondary`.
    pub text_secondary: u32,
    /// `ControlStrokeColorDefault`: the hairline round controls.
    pub control_stroke: u32,
    /// `DividerStrokeColorDefault`.
    pub divider: u32,
    /// `SubtleFillColorSecondary`: what the pointer is over, and what is selected.
    pub subtle_secondary: u32,
    /// `SubtleFillColorTertiary`: what is held down, and the selected item under the pointer.
    pub subtle_tertiary: u32,
    /// `ControlFillColorDefault`: a text field's fill.
    pub control: u32,
    /// `ControlFillColorInputActive`: a text field's fill while it has the keyboard.
    pub control_input_active: u32,
}

/// The `Light` dictionary.
pub(crate) const LIGHT: Palette = Palette {
    base: 0xFFF3_F3F3,
    layer_opaque: 0xFFF9_F9F9,
    layer: 0x80FF_FFFF,
    card: 0xB3FF_FFFF,
    flyout: 0xFFF9_F9F9,
    text: 0xE400_0000,
    text_secondary: 0x9E00_0000,
    control_stroke: 0x0F00_0000,
    divider: 0x0F00_0000,
    subtle_secondary: 0x0900_0000,
    subtle_tertiary: 0x0600_0000,
    control: 0xB3FF_FFFF,
    control_input_active: 0xFFFF_FFFF,
};

/// The `Default` dictionary, which is `WinUI`'s dark one.
pub(crate) const DARK: Palette = Palette {
    base: 0xFF20_2020,
    layer_opaque: 0xFF28_2828,
    layer: 0x4C3A_3A3A,
    card: 0x0DFF_FFFF,
    flyout: 0xFF2C_2C2C,
    text: 0xFFFF_FFFF,
    text_secondary: 0xC5FF_FFFF,
    control_stroke: 0x12FF_FFFF,
    divider: 0x15FF_FFFF,
    subtle_secondary: 0x0FFF_FFFF,
    subtle_tertiary: 0x0AFF_FFFF,
    control: 0x0FFF_FFFF,
    control_input_active: 0xB31E_1E1E,
};
