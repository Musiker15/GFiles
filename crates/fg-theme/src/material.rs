//! What of the desktop shows through the window, as `Helpers/UI/AppSystemBackdrop.cs` of Files has it.

use fg_import::Material;
use glint_kit::theme::{
    GlintTheme, Material as Drawn, apply, set_material_hook, supported_material, window_background,
};
use glint_win::registry;
use gpui_kit::{App, Global, WindowBackgroundAppearance};

/// The one that is wanted.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Wanted(Material);

impl Global for Wanted {}

/// How much of the window's color lies over what is blurred behind it, so that text stays readable on any desktop.
const ACRYLIC: f32 = 0.8;
const THIN: f32 = 0.6;

/// Where Windows keeps whether windows may be see-through at all.
const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

pub(crate) fn init(cx: &mut App) {
    set_material_hook(cx, |cx| {
        let wanted = cx.try_global::<Wanted>().copied().unwrap_or_default().0;
        drawn(wanted, supported_material(), sees_through())
    });
}

/// Looks again whether windows may be see-through, when one comes back to the front: someone may have changed it.
pub fn follow_windows(cx: &mut App) {
    let blurred = window_background(cx) == WindowBackgroundAppearance::Blurred;
    let wanted = cx.try_global::<Wanted>().copied().unwrap_or_default().0;
    if wanted.is_acrylic() && blurred != sees_through() {
        apply(cx);
    }
}

/// Windows' switch "Transparency effects", which is on unless someone turned it off.
fn sees_through() -> bool {
    !matches!(
        registry::get(PERSONALIZE, "EnableTransparency").and_then(|value| <[u8; 4]>::try_from(&value.data[..]).ok()),
        Some([0, 0, 0, 0])
    )
}

/// How `wanted` is drawn where Windows' best is `best`, which is none before Windows 11.
fn drawn(wanted: Material, best: Option<WindowBackgroundAppearance>, sees_through: bool) -> Option<Drawn> {
    let blurred = |veil: f32| Drawn {
        kind: WindowBackgroundAppearance::Blurred,
        veil: Some(veil),
    };
    let best = best?;
    match wanted {
        Material::MicaAlt => Some(Drawn::of(best)),
        Material::Mica => Some(Drawn::of(WindowBackgroundAppearance::MicaBackdrop)),
        // Without it Windows paints the window black behind.
        Material::Acrylic | Material::ThinAcrylic if !sees_through => None,
        Material::Acrylic => Some(blurred(ACRYLIC)),
        Material::ThinAcrylic => Some(blurred(THIN)),
    }
}

/// Gives the window this material from now on, while the settings want one at all.
pub fn set_material(cx: &mut App, material: Material) {
    if cx.try_global::<Wanted>().copied().unwrap_or_default().0 != material {
        cx.set_global(Wanted(material));
        if cx.has_global::<GlintTheme>() {
            apply(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use WindowBackgroundAppearance::{Blurred, MicaAltBackdrop, MicaBackdrop};

    #[test]
    fn each_material_is_drawn_where_windows_can() {
        let kind = |wanted, best, on| drawn(wanted, best, on).map(|drawn| drawn.kind);
        let new = Some(MicaAltBackdrop);
        assert_eq!(kind(Material::MicaAlt, new, true), new);
        assert_eq!(kind(Material::Mica, new, true), Some(MicaBackdrop));
        assert_eq!(kind(Material::MicaAlt, Some(MicaBackdrop), true), Some(MicaBackdrop));
        assert_eq!(kind(Material::Acrylic, new, true), Some(Blurred));
        // No window is left black.
        assert_eq!(kind(Material::ThinAcrylic, new, false), None);
        for material in Material::ALL {
            assert_eq!(kind(material, None, true), None, "Windows 10 has none");
        }
    }
}
