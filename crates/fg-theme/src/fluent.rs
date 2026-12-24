//! Windows 11's Fluent colors, as `WinUI` defines them for both modes, in `microsoft/microsoft-ui-xaml`:
//! `controls/dev/CommonStyles/Common_themeresources_any.xaml` (the `Light` and `Default` dictionaries) and
//! `controls/dev/Materials/Acrylic/AcrylicBrush_themeresources.xaml` for the menus' fallback fill.

use gpui_kit::Hsla;

/// A color written as XAML writes it, `#AARRGGBB`, given as `0xAARRGGBB`.
#[must_use]
pub fn argb(hex: u32) -> Hsla {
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
    /// `LayerOnMicaBaseAltFillColorDefault`: the tab shown, the toolbar, what lies on Mica.
    pub mica_layer: u32,
    /// `CardBackgroundFillColorSecondary`: the sidebar's and the command bar's cards.
    pub card_secondary: u32,
    /// `CardStrokeColorDefault`: the hairline round cards.
    pub card_stroke: u32,
    /// Files' own file area (`App.Theme.FileArea.BackgroundBrush`, `App.xaml:125, 143`).
    pub file_area: u32,
    /// `ControlFillColorSecondary`: a selected sidebar item under the pointer.
    pub control_secondary: u32,
    /// `ControlFillColorTertiary`: a selected sidebar item held down.
    pub control_tertiary: u32,
    /// `TextFillColorTertiary`: the details view's column headers.
    pub text_tertiary: u32,
    /// `ControlStrongStrokeColorDefault`: a progress bar's track.
    pub track: u32,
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
    mica_layer: 0xB3FF_FFFF,
    card_secondary: 0x80F6_F6F6,
    card_stroke: 0x0F00_0000,
    // `#C0FCFCFC` in Files' `App.xaml:125`.
    file_area: 0xC0FC_FCFC,
    control_secondary: 0x80F9_F9F9,
    control_tertiary: 0x4DF9_F9F9,
    text_tertiary: 0x7200_0000,
    track: 0x7200_0000,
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
    mica_layer: 0x733A_3A3A,
    card_secondary: 0x08FF_FFFF,
    card_stroke: 0x1900_0000,
    // `CardBackgroundFillColorDefault` in Files' `App.xaml:143`.
    file_area: 0x0DFF_FFFF,
    control_secondary: 0x15FF_FFFF,
    control_tertiary: 0x08FF_FFFF,
    text_tertiary: 0x87FF_FFFF,
    track: 0x8BFF_FFFF,
};
