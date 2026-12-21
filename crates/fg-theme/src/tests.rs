use super::*;
use crate::fluent::argb;
use glint_kit::theme::{Looks, Tokens};
use glint_model::store::Settings;
use gpui_kit::Hsla;

fn close(a: Hsla, b: Hsla) -> bool {
    (a.h - b.h).abs() < 1e-3 && (a.s - b.s).abs() < 1e-3 && (a.l - b.l).abs() < 1e-3 && (a.a - b.a).abs() < 1e-3
}

fn looks() -> Looks {
    Looks::from(&Settings::default())
}

#[test]
fn argb_reads_alpha_first() {
    let half_white = argb(0x80FF_FFFF);
    assert!((half_white.a - 128. / 255.).abs() < 0.002, "{half_white:?}");
    assert!((half_white.l - 1.).abs() < 1e-6, "{half_white:?}");
    let gray = argb(0xFF20_2020);
    assert!(
        (gray.a - 1.).abs() < 1e-6 && (gray.l - 32. / 255.).abs() < 0.002,
        "{gray:?}"
    );
}

/// The window is Fluent's base fill, and the content Fluent's layer over it, made opaque.
#[test]
fn light_window_is_fluent_base() {
    let tokens = files_tokens(Tokens::light(), &looks());
    assert!(close(tokens.chrome, argb(0xFFF3_F3F3)), "{:?}", tokens.chrome);
    assert!(close(tokens.sheet, argb(0x80FF_FFFF)), "{:?}", tokens.sheet);
    assert!(close(tokens.background, argb(0xFFF9_F9F9)), "{:?}", tokens.background);
}

#[test]
fn dark_window_is_fluent_base() {
    let tokens = files_tokens(Tokens::dark(), &looks());
    assert!(close(tokens.chrome, argb(0xFF20_2020)), "{:?}", tokens.chrome);
    assert!(close(tokens.sheet, argb(0x4C3A_3A3A)), "{:?}", tokens.sheet);
    assert!(close(tokens.background, argb(0xFF28_2828)), "{:?}", tokens.background);
    assert!(tokens.dark);
}

#[test]
fn light_text_is_fluent_primary() {
    let tokens = files_tokens(Tokens::light(), &looks());
    assert!(close(tokens.foreground, argb(0xE400_0000)), "{:?}", tokens.foreground);
    assert!(
        close(tokens.muted_foreground, argb(0x9E00_0000)),
        "{:?}",
        tokens.muted_foreground
    );
}

#[test]
fn dark_text_is_fluent_primary() {
    let tokens = files_tokens(Tokens::dark(), &looks());
    assert!(close(tokens.foreground, argb(0xFFFF_FFFF)), "{:?}", tokens.foreground);
    assert!(
        close(tokens.muted_foreground, argb(0xC5FF_FFFF)),
        "{:?}",
        tokens.muted_foreground
    );
}

#[test]
fn the_accent_is_left_to_windows() {
    for base in [Tokens::light(), Tokens::dark()] {
        let tokens = files_tokens(base.clone(), &looks());
        assert!(close(tokens.primary, base.primary));
        assert!(close(tokens.primary_foreground, base.primary_foreground));
        assert!(close(tokens.ring, base.ring));
        assert!(close(tokens.glint_from, base.glint_from) && close(tokens.glint_to, base.glint_to));
    }
}

#[test]
fn the_palette_is_fluents_for_the_mode() {
    let light = files_palette(&files_tokens(Tokens::light(), &looks()));
    assert!(close(light.mica_layer, argb(0xB3FF_FFFF)), "{:?}", light.mica_layer);
    assert!(close(light.file_area, argb(0xC0FC_FCFC)), "{:?}", light.file_area);
    assert!(
        close(light.card_secondary, argb(0x80F6_F6F6)),
        "{:?}",
        light.card_secondary
    );
    let dark = files_palette(&files_tokens(Tokens::dark(), &looks()));
    assert!(close(dark.mica_layer, argb(0x733A_3A3A)), "{:?}", dark.mica_layer);
    assert!(close(dark.file_area, argb(0x0DFF_FFFF)), "{:?}", dark.file_area);
    assert!(close(dark.card_stroke, argb(0x1900_0000)), "{:?}", dark.card_stroke);
}

#[test]
fn the_palette_takes_windows_accent() {
    let mut tokens = Tokens::light();
    tokens.primary = argb(0xFF00_5FB8);
    assert!(close(files_palette(&tokens).accent, tokens.primary));
}

#[gpui_kit::test]
fn the_palette_follows_a_switch_to_dark(cx: &mut gpui_kit::TestAppContext) {
    use glint_kit::theme::{apply, set_looks};
    use glint_model::store::{Backdrop, Theme as ThemeSetting};
    let _guard = glint_kit::testing::lock();
    cx.update(|cx| {
        glint_kit::testing::init(cx);
        init(cx);
        assert!(close(palette(cx).card_secondary, argb(0x80F6_F6F6)));
        set_looks(
            cx,
            Looks {
                theme: ThemeSetting::Dark,
                backdrop: Backdrop::Solid,
                ..looks()
            },
        );
        apply(cx);
        assert!(close(palette(cx).card_secondary, argb(0x08FF_FFFF)));
    });
}
