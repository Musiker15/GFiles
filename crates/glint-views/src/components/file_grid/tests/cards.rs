//! The layout of cards: a picture and what there is to say of an item, beside or under it.

use super::*;
use crate::components::file_grid::cards::{INSET, extra, look};
use crate::components::row_facts::{self, MediaState, fake};
use glint_model::entries::MediaFacts;
use glint_model::format::format_date;
use glint_model::grid::set_cards_size;
use std::sync::Arc;

fn cards(env: &mut Env, size: usize) {
    set_cards_size(size);
    env.explorer
        .update(&mut env.visual, |e, cx| e.set_view(ViewMode::Cards, None, cx));
    env.grid.update(&mut env.visual, |_, cx| cx.notify());
    env.visual.run_until_parked();
    env.frame();
    env.frame();
}

fn spot(env: &mut Env, id: (&'static str, usize)) -> Bounds<Pixels> {
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        window.find(id).bounds()
    })
}

fn has(env: &mut Env, id: (&'static str, usize)) -> bool {
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
}

/// How wide and how high something is, in whole pixels.
fn measured(bounds: Bounds<Pixels>) -> (f32, f32) {
    (
        f32::from(bounds.size.width).round(),
        f32::from(bounds.size.height).round(),
    )
}

fn photo() -> MediaFacts {
    MediaFacts {
        width: Some(4032),
        height: Some(3024),
        ..MediaFacts::default()
    }
}

#[gpui_kit::test]
fn each_size_has_the_measures_of_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(6), plain());
    for (size, card, picture, icon) in [
        (1, (300., 104.), (104., 104.), 64.),
        (2, (240., 240.), (240., 96.), 64.),
        (3, (280., 272.), (280., 128.), 80.),
        (4, (320., 288.), (320., 160.), 96.),
    ] {
        let wanted = look(size);
        assert_eq!((wanted.cell.width, wanted.cell.height), card, "size {size}");
        assert_eq!((wanted.picture.width, wanted.picture.height), picture, "size {size}");
        cards(&mut env, size);
        let (first, second) = (
            spot(&mut env, ("file-grid-tile", 0)),
            spot(&mut env, ("file-grid-tile", 1)),
        );
        assert_eq!(measured(first), card, "size {size}");
        assert_eq!(
            f32::from(second.left() - first.right()).round(),
            2. * INSET,
            "size {size}"
        );
        assert_eq!(f32::from(px(env.thumb())).round(), icon, "size {size}");
    }
}

#[gpui_kit::test]
fn the_small_card_has_its_text_beside_the_picture(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(6), plain());
    for rtl in [false, true] {
        testing::set_rtl(rtl);
        for size in 1..=4 {
            cards(&mut env, size);
            let card = spot(&mut env, ("file-grid-tile", 1));
            let (picture, name) = (
                spot(&mut env, ("file-grid-picture", 1)),
                spot(&mut env, ("file-grid-name", 1)),
            );
            assert!(name.is_contained_within(&card), "size {size}: {name:?} in {card:?}");
            assert!(
                picture.is_contained_within(&card),
                "size {size}: {picture:?} in {card:?}"
            );
            if size > 1 {
                assert!(name.top() >= picture.bottom(), "size {size}: {name:?} {picture:?}");
            } else if rtl {
                assert!(name.right() <= picture.left(), "{name:?} {picture:?}");
            } else {
                assert!(name.left() >= picture.right(), "{name:?} {picture:?}");
            }
        }
    }
    testing::set_rtl(false);
}

#[test]
fn a_picture_says_its_dimensions_and_a_text_its_date() {
    let _guard = testing::lock();
    let dated = |name: &str| file("C:\\x", name, 1, 1_700_000_000_000);
    let date = format!("Modified: {}", format_date(1_700_000_000_000, None, i18n::language()));
    let said = |name: &str, facts: &MediaFacts| extra(&dated(name), MediaState::Said(facts));
    let lasting = |seconds| MediaFacts {
        duration: Some(seconds),
        ..MediaFacts::default()
    };
    let version = MediaFacts {
        version: Some("10.0.1".into()),
        ..MediaFacts::default()
    };
    assert_eq!(said("a.jpg", &photo()).as_deref(), Some("Dimensions: 4032 × 3024"));
    assert_eq!(said("a.mp3", &lasting(65.)).as_deref(), Some("Duration: 1:05"));
    assert_eq!(said("a.exe", &version).as_deref(), Some("Version: 10.0.1"));
    // Nothing of its own: the date.
    assert_eq!(said("a.jpg", &MediaFacts::default()), Some(date.clone()));
    assert_eq!(extra(&dated("a.jpg"), MediaState::Silent), Some(date.clone()));
    assert_eq!(extra(&dated("a.txt"), MediaState::Unread), Some(date));
    // One that may still say something says nothing until it is read, and so does an item without a date.
    for name in ["a.jpg", "a.mp3", "a.exe"] {
        assert_eq!(extra(&dated(name), MediaState::Unread), None, "{name}");
    }
    assert_eq!(extra(&file("C:\\x", "a.txt", 1, 0), MediaState::Unread), None);
}

#[gpui_kit::test]
fn the_small_card_leaves_the_extra_line_out(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(6), plain());
    let file = 3;
    for size in 1..=4 {
        cards(&mut env, size);
        assert_eq!(has(&mut env, ("file-grid-own", file)), size > 1, "size {size}");
        assert!(has(&mut env, ("file-grid-kind", file)), "size {size}");
        assert!(has(&mut env, ("file-grid-size", file)), "size {size}");
    }
}

#[gpui_kit::test]
fn a_card_without_facts_keeps_its_height(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let long = "a very long name that needs two lines of a card, and would need three of them if it could.jpg";
    let disk = FakeDisk::new();
    disk.folder("C:\\x", vec![file("C:\\x", long, 1, 0), file("C:\\x", "b.jpg", 0, 5)]);
    let mut env = env(cx, &disk, plain());
    for size in 1..=4 {
        cards(&mut env, size);
        assert!(
            !has(&mut env, ("file-grid-own", 0)),
            "size {size}: no date and nothing read"
        );
        let (first, second) = (
            spot(&mut env, ("file-grid-tile", 0)),
            spot(&mut env, ("file-grid-tile", 1)),
        );
        assert_eq!(measured(first), measured(second), "size {size}");
        // Every line keeps its own height and stays in the card.
        for part in ["file-grid-name", "file-grid-kind", "file-grid-size"] {
            let line = spot(&mut env, (part, 0));
            assert!(
                line.is_contained_within(&first),
                "size {size}: {part} {line:?} in {first:?}"
            );
        }
        let (kind, below) = (
            spot(&mut env, ("file-grid-kind", 0)),
            spot(&mut env, ("file-grid-size", 0)),
        );
        assert!(kind.bottom() <= below.top(), "size {size}: {kind:?} {below:?}");
    }
}

#[gpui_kit::test]
fn facts_are_asked_for_cards_in_view_only(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let names: Vec<String> = (0..400).map(|i| format!("p{i:03}.jpg")).collect();
    let disk = FakeDisk::new();
    disk.folder("C:\\x", names.iter().map(|name| file("C:\\x", name, 1, 1)).collect());
    let media = fake::Media::with(vec![("C:\\x\\p000.jpg", photo())]);
    let source: Arc<dyn row_facts::MediaSource> = media.clone();
    cx.update(|cx| row_facts::init_with(cx, source));
    let mut env = env(cx, &disk, plain());
    assert_eq!(media.paths_read(), 0, "pictures over names say nothing of a file");
    cards(&mut env, 1);
    assert_eq!(media.paths_read(), 0, "nor does the small card");
    cards(&mut env, 2);
    env.settle(|env| {
        env.visual
            .update(|window, _| window.try_find(("file-grid-own", 0usize)).is_some())
    });
    let read = media.paths_read();
    assert!((1..200).contains(&read), "{read} of 400 read");
}
