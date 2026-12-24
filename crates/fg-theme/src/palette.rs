//! The Fluent colors Files' own chrome is drawn with that Glint's tokens have no role for: what lies on Mica, the
//! cards, their strokes. Always made from the tokens in use, so it follows every light, dark and accent change.

use crate::fluent::{DARK, LIGHT, Palette, argb};
use fg_import::{Area, Colors};
use glint_kit::theme::{Tokens, picture_behind, tokens};
use gpui_kit::{App, Global, Hsla, Rgba};

/// Files' chrome colors for one mode. Names are `WinUI`'s resources, see `fluent.rs`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FilesPalette {
    /// What a theme lays over all of the window (`App.Theme.BackgroundBrush`), nothing without one.
    pub window: Hsla,
    /// `LayerOnMicaBaseAltFillColorDefault`: what the cards lie on.
    pub mica_layer: Hsla,
    /// The same for the tab shown and the navigation toolbar (`App.Theme.AddressBar.BackgroundBrush`).
    pub address_bar: Hsla,
    /// The command bar's and the filter bar's card (`App.Theme.Toolbar.BackgroundBrush`).
    pub toolbar: Hsla,
    /// The sidebar's card (`App.Theme.Sidebar.BackgroundBrush`).
    pub sidebar: Hsla,
    /// The info pane's card and the Shelf's (`App.Theme.InfoPane.BackgroundBrush`).
    pub info_pane: Hsla,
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
        window: argb(0),
        mica_layer: at(|f| f.mica_layer),
        address_bar: at(|f| f.mica_layer),
        toolbar: at(|f| f.card_secondary),
        sidebar: at(|f| f.card_secondary),
        info_pane: at(|f| f.card_secondary),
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

/// `top` laid over `under`, as one color.
fn over(top: Hsla, under: Hsla) -> Hsla {
    let (top, under) = (Rgba::from(top), Rgba::from(under));
    let alpha = top.a + under.a * (1. - top.a);
    if alpha <= 0. {
        return argb(0);
    }
    let part = |a: f32, b: f32| (a * top.a + b * under.a * (1. - top.a)) / alpha;
    Rgba {
        r: part(top.r, under.r),
        g: part(top.g, under.g),
        b: part(top.b, under.b),
        a: alpha,
    }
    .into()
}

impl FilesPalette {
    /// With the colors of a theme in place of its own.
    #[must_use]
    pub fn colored(mut self, colors: Colors) -> Self {
        for area in Area::ALL {
            if let Some(color) = colors.get(area) {
                *self.area(area) = argb(color);
            }
        }
        self
    }

    fn area(&mut self, area: Area) -> &mut Hsla {
        match area {
            Area::Window => &mut self.window,
            Area::AddressBar => &mut self.address_bar,
            Area::Toolbar => &mut self.toolbar,
            Area::Sidebar => &mut self.sidebar,
            Area::Files => &mut self.file_area,
            Area::OtherFiles => &mut self.file_area_inactive,
            Area::InfoPane => &mut self.info_pane,
        }
    }

    /// With `veil` under each part that has text on it, for a picture behind the window.
    fn over_picture(mut self, veil: Hsla) -> Self {
        for area in Area::ALL.into_iter().filter(|area| *area != Area::Window) {
            let color = self.area(area);
            *color = over(*color, veil);
        }
        self
    }

    /// The least contrast that text has on any part of a window with this palette, which has the opaque color `base`
    /// under it: 4.5 is what the Web's guidelines ask for (WCAG 2.2, 1.4.3).
    #[must_use]
    pub fn least_contrast(mut self, base: Hsla) -> f32 {
        // The tabs that aren't in front lie on the window itself.
        let window = over(self.window, base);
        let mut least = contrast(over(self.text, window), window);
        for area in Area::ALL.into_iter().filter(|area| *area != Area::Window) {
            let under = match area {
                Area::AddressBar => window,
                _ => over(self.mica_layer, window),
            };
            let under = over(*self.area(area), under);
            least = least.min(contrast(over(self.text, under), under));
        }
        least
    }
}

/// How well one opaque color stands off another, from 1 to 21.
fn contrast(one: Hsla, other: Hsla) -> f32 {
    let light = |color: Hsla| {
        let color = Rgba::from(color);
        let part = |part: f32| {
            if part <= 0.040_45 {
                part / 12.92
            } else {
                ((part + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(color.r) + 0.7152 * part(color.g) + 0.0722 * part(color.b)
    };
    let (one, other) = (light(one), light(other));
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

/// The colors in use, for a light window and for a dark one.
struct Colored {
    light: Colors,
    dark: Colors,
}

impl Global for Colored {}

/// Gives the window these colors from now on.
pub fn set_colors(cx: &mut App, light: Colors, dark: Colors) {
    let now = cx
        .try_global::<Colored>()
        .map(|now| (now.light, now.dark))
        .unwrap_or_default();
    if now != (light, dark) {
        cx.set_global(Colored { light, dark });
        cx.refresh_windows();
    }
}

/// The palette for the theme in use now. Cheap: a few dozen colors from the tokens.
#[must_use]
pub fn palette(cx: &App) -> FilesPalette {
    let tokens = tokens(cx);
    let own = cx
        .try_global::<Colored>()
        .map(|own| if tokens.dark { own.dark } else { own.light });
    let palette = files_palette(tokens).colored(own.unwrap_or_default());
    if picture_behind(cx) {
        palette.over_picture(tokens.sheet)
    } else {
        palette
    }
}

/// Whether text on a window with these colors is hard to read, in the light and in the dark.
#[must_use]
pub fn hard_to_read(light: Colors, dark: Colors) -> bool {
    let least =
        |colors: Colors, tokens: Tokens, base: u32| files_palette(&tokens).colored(colors).least_contrast(argb(base));
    least(light, Tokens::light(), LIGHT.base) < 4.5 || least(dark, Tokens::dark(), DARK.base) < 4.5
}
