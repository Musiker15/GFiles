//! PDFs that take less room.

use super::{bytes, page, paper, read, says};
use crate::smaller::{Level, shrink};
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, RgbImage};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};

/// Something with many colors.
fn colorful(side: u32) -> RgbImage {
    RgbImage::from_fn(side, side, |x, y| {
        let wave = |by: u32| u8::try_from((x * by + y * (by + 3)) % 251).unwrap();
        image::Rgb([wave(1), wave(2), wave(5)])
    })
}

/// A page with a picture of `side` dots each way, `points` wide and high on it.
fn pictured(side: u32, points: u32, is_jpeg: bool, more: Dictionary) -> (Document, ObjectId) {
    let mut doc = paper(&["picture"]);
    let mut about = dictionary! {
        "Subtype" => "Image", "Width" => i64::from(side), "Height" => i64::from(side),
        "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8,
    };
    for (key, value) in more {
        about.set(key, value);
    }
    let dots = DynamicImage::from(colorful(side));
    let content = if is_jpeg {
        about.set("Filter", "DCTDecode");
        let mut bytes = Vec::new();
        dots.write_with_encoder(JpegEncoder::new_with_quality(&mut bytes, 95))
            .unwrap();
        bytes
    } else {
        dots.into_bytes()
    };
    let picture = doc.add_object(Stream::new(about, content));
    // In a drawing that is twice as large as it says.
    let form = dictionary! {
        "Subtype" => "Form", "Matrix" => vec![2.into(), 0.into(), 0.into(), 2.into(), 0.into(), 0.into()],
        "Resources" => dictionary! { "XObject" => dictionary! { "Im" => picture } },
    };
    let half = f64::from(points) / 2.;
    let form = doc.add_object(Stream::new(
        form,
        format!("q {half} 0 0 {half} 0 0 cm /Im Do Q").into_bytes(),
    ));
    let only = page(&doc, 0);
    let on = doc.get_dictionary_mut(only).unwrap();
    on.set("Resources", dictionary! { "XObject" => dictionary! { "Fm" => form } });
    let mut content = doc.get_page_content(only);
    content.extend_from_slice(b"\nq 1 0 0 1 50 50 cm /Fm Do Q");
    doc.change_page_content(only, content).unwrap();
    (doc, picture)
}

fn shrunk(mut doc: Document, level: Level) -> Document {
    shrink(&mut doc, level, &|_| {});
    read(&bytes(doc))
}

fn pictures(doc: &Document) -> Vec<&Stream> {
    let is_picture = |stream: &&Stream| {
        stream
            .dict
            .get(b"Subtype")
            .is_ok_and(|kind| kind.as_name().unwrap() == b"Image")
    };
    doc.objects
        .values()
        .filter_map(|object| object.as_stream().ok())
        .filter(is_picture)
        .collect()
}

fn width(picture: &Stream) -> i64 {
    picture.dict.get(b"Width").unwrap().as_i64().unwrap()
}

#[test]
fn a_picture_keeps_the_dots_that_are_seen() {
    // An inch and a half wide.
    for is_jpeg in [false, true] {
        for (level, dots) in [(Level::Lossless, 600), (Level::Screen, 225), (Level::Smallest, 144)] {
            let doc = shrunk(pictured(600, 108, is_jpeg, Dictionary::new()).0, level);
            assert_eq!(width(pictures(&doc)[0]), dots, "{level:?}, a JPEG: {is_jpeg}");
            assert_eq!(says(&doc), ["picture"]);
        }
    }
}

#[test]
fn without_loss_every_dot_stays_as_it_was() {
    let doc = shrunk(pictured(200, 100, false, Dictionary::new()).0, Level::Lossless);
    let content = pictures(&doc)[0].get_plain_content().unwrap();
    assert_eq!(content, colorful(200).into_raw());
    let (before, picture) = pictured(200, 100, true, Dictionary::new());
    let doc = shrunk(before.clone(), Level::Lossless);
    assert_eq!(
        pictures(&doc)[0].content,
        before.get_object(picture).unwrap().as_stream().unwrap().content
    );
}

#[test]
fn a_picture_isnt_made_larger() {
    let doc = shrunk(pictured(100, 400, false, Dictionary::new()).0, Level::Smallest);
    assert_eq!(width(pictures(&doc)[0]), 100);
}

#[test]
fn pictures_that_mean_something_else_are_left_alone() {
    let numbers = |all: &[i64]| Object::Array(all.iter().map(|&one| one.into()).collect());
    let turned = dictionary! { "Decode" => numbers(&[1, 0, 1, 0, 1, 0]) };
    let cut = dictionary! { "Mask" => numbers(&[0, 9, 0, 9, 0, 9]) };
    let ink = dictionary! { "ColorSpace" => "DeviceCMYK" };
    for more in [turned, cut, ink] {
        let (doc, _) = pictured(600, 108, false, more);
        let doc = shrunk(doc, Level::Smallest);
        assert_eq!(pictures(&doc)[0].get_plain_content().unwrap(), colorful(600).into_raw());
    }
    let usual = dictionary! { "Decode" => numbers(&[0, 1, 0, 1, 0, 1]) };
    assert_eq!(
        width(pictures(&shrunk(pictured(600, 108, false, usual).0, Level::Smallest))[0]),
        144
    );
}

#[test]
fn what_a_picture_is_seen_through_has_no_traces() {
    let (mut doc, picture) = pictured(600, 108, false, Dictionary::new());
    let edge: Vec<u8> = (0..600 * 600).map(|at| if at % 600 < 300 { 0 } else { 255 }).collect();
    let about = dictionary! {
        "Subtype" => "Image", "Width" => 600, "Height" => 600, "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8,
    };
    let mask = doc.add_object(Stream::new(about, edge));
    let Object::Stream(seen) = doc.get_object_mut(picture).unwrap() else {
        unreachable!()
    };
    seen.dict.set("SMask", mask);
    let doc = shrunk(doc, Level::Smallest);
    let all = pictures(&doc);
    let mask = all.iter().find(|one| !one.dict.has(b"SMask")).unwrap();
    assert_eq!(width(mask), 144);
    let content = mask.get_plain_content().unwrap();
    assert!(content.iter().filter(|&&value| value != 0 && value != 255).count() <= 144 * 2);
}

#[test]
fn what_is_there_twice_is_kept_once() {
    let mut doc = paper(&["same", "same", "other"]);
    shrink(&mut doc, Level::Lossless, &|_| {});
    let doc = read(&bytes(doc));
    assert_eq!(says(&doc), ["same", "same", "other"]);
    let content = |at| doc.get_page_contents(page(&doc, at));
    assert_eq!(content(0), content(1));
    assert_ne!(content(0), content(2));
}

#[test]
fn a_drawing_in_itself_ends() {
    let (mut doc, _) = pictured(100, 100, false, Dictionary::new());
    let (id, form) = doc
        .objects
        .iter()
        .find(|(_, object)| object.as_stream().is_ok_and(|stream| stream.dict.has(b"Matrix")))
        .map(|(&id, object)| (id, object.as_stream().unwrap().clone()))
        .unwrap();
    let mut form = Stream::new(form.dict, b"/Fm Do /Fm Do /Fm Do".to_vec());
    form.dict
        .set("Resources", dictionary! { "XObject" => dictionary! { "Fm" => id } });
    doc.objects.insert(id, form.into());
    shrink(&mut doc, Level::Screen, &|_| {});
}
