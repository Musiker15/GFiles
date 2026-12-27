//! A PDF that takes less room.

use crate::objects::{DEEPEST, dictionary, every_dictionary, inner, list, redirect, tidy};
use glint_model::num::saturating_u32;
use image::codecs::jpeg::{JpegDecoder, JpegEncoder};
use image::imageops::{FilterType, resize};
use image::{ColorType, DynamicImage, GrayImage, ImageDecoder, Limits, RgbImage};
use lopdf::content::Content;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Cursor;
use std::sync::atomic::{AtomicUsize, Ordering};

/// How much may be lost.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Level {
    /// Nothing.
    #[default]
    Lossless,
    /// What isn't seen on a screen.
    Screen,
    /// As much as still can be read.
    Smallest,
}

impl Level {
    /// The most dots to the inch that a picture keeps, and how well it is kept, from 1 to 100.
    fn pictures(self) -> Option<(f64, u8)> {
        match self {
            Self::Lossless => None,
            Self::Screen => Some((150., 75)),
            Self::Smallest => Some((96., 50)),
        }
    }
}

/// The most bytes one part is unpacked to.
const MOST: usize = 256 << 20;
/// The fewest dots of a picture that is worth it.
const FEWEST: u32 = 64 * 64;
/// Points to the inch.
const INCH: f64 = 72.;

/// Makes `doc` smaller. `progress` hears how much of the work is done, from 0 to 1.
pub(crate) fn shrink(doc: &mut Document, level: Level, progress: &(dyn Fn(f32) + Sync)) {
    // Small pictures of the pages that no program needs.
    every_dictionary(doc, |one| {
        if one.has_type(b"Page") {
            one.remove(b"Thumb");
            one.remove(b"PieceInfo");
        }
    });
    tidy(doc);
    let sizes = level.pictures().map(|how| (sizes(doc), how));
    let masks = masks(doc);
    let work: Vec<(ObjectId, &Stream)> = doc
        .objects
        .iter()
        .filter_map(|(&id, object)| Some((id, object.as_stream().ok()?)))
        .collect();
    let (total, done) = (work.len().max(1), AtomicUsize::new(0));
    let made: Vec<(ObjectId, Stream)> = work
        .into_par_iter()
        .filter_map(|(id, stream)| {
            let picture = sizes
                .as_ref()
                .and_then(|(sizes, how)| picture(doc, stream, *sizes.get(&id)?, *how, masks.contains(&id)));
            let made = picture.or_else(|| packed(stream));
            #[expect(clippy::cast_precision_loss, reason = "a part of the whole, to be shown")]
            progress((done.fetch_add(1, Ordering::Relaxed) + 1) as f32 / total as f32);
            made.map(|made| (id, made))
        })
        .collect();
    doc.objects
        .extend(made.into_iter().map(|(id, stream)| (id, stream.into())));
    once(doc);
}

/// `stream` packed as well as it can be, where that is smaller.
fn packed(stream: &Stream) -> Option<Stream> {
    let filters = stream.filters().unwrap_or_default();
    let known = |filter: &&[u8]| {
        [
            &b"FlateDecode"[..],
            b"LZWDecode",
            b"ASCII85Decode",
            b"ASCIIHexDecode",
            b"RunLengthDecode",
        ]
        .contains(filter)
    };
    if !filters.iter().all(known) || stream.dict.has(b"F") || stream.dict.has_type(b"Metadata") {
        return None;
    }
    let mut plain = stream.clone();
    if !filters.is_empty() {
        let content = stream.decompressed_content_with_limit(MOST).ok()?;
        plain.set_plain_content(content);
    }
    plain.compress().ok()?;
    (plain.content.len() < stream.content.len()).then_some(plain)
}

/// Keeps one of each of the streams that are the same: a letterhead on every page, a font in every part.
fn once(doc: &mut Document) {
    // What is the same can refer to what is the same, a picture to its mask.
    for _ in 0..3 {
        let mut known: HashMap<u64, Vec<ObjectId>> = HashMap::new();
        let mut same = HashMap::new();
        for (&id, object) in &doc.objects {
            let Object::Stream(stream) = object else {
                continue;
            };
            let mut hasher = DefaultHasher::new();
            stream.content.hash(&mut hasher);
            let alike = known.entry(hasher.finish()).or_default();
            let twin = alike.iter().find(|&&other| {
                doc.get_object(other)
                    .and_then(Object::as_stream)
                    .is_ok_and(|other| other.content == stream.content && other.dict == stream.dict)
            });
            match twin {
                Some(&twin) => {
                    same.insert(id, twin);
                }
                None => alike.push(id),
            }
        }
        if same.is_empty() {
            return;
        }
        redirect(doc, &same);
        for id in same.keys() {
            doc.objects.remove(id);
        }
    }
}

/// How large each picture is drawn at most, in points.
type Sizes = HashMap<ObjectId, (f64, f64)>;

/// Two rows of a matrix, as a PDF has it: `[a b c d e f]` without where it moves to.
type Matrix = [f64; 4];

const AS_IT_IS: Matrix = [1., 0., 0., 1.];

/// What `first` does and then `then`.
fn times(first: Matrix, then: Matrix) -> Matrix {
    let row = |x: f64, y: f64| (x * then[0] + y * then[2], x * then[1] + y * then[3]);
    let (above, below) = (row(first[0], first[1]), row(first[2], first[3]));
    [above.0, above.1, below.0, below.1]
}

fn matrix(numbers: &[Object]) -> Matrix {
    let mut matrix = AS_IT_IS;
    for (into, number) in matrix.iter_mut().zip(numbers) {
        *into = number.as_float_f64().unwrap_or(*into);
    }
    matrix
}

fn sizes(doc: &Document) -> Sizes {
    let mut sizes = Sizes::new();
    let mut left = MOST_FORMS;
    for page in doc.page_iter() {
        let Ok(on) = doc.get_dictionary(page) else {
            continue;
        };
        let unit = on.get(b"UserUnit").and_then(Object::as_float_f64).unwrap_or(1.);
        let content = doc.get_page_content_with_limit(page, MOST).unwrap_or_default();
        // It can come from the pages it is in.
        let own = doc.get_page_resources(page).ok();
        let above = own
            .iter()
            .flat_map(|(_, above)| above)
            .filter_map(|&id| doc.get_dictionary(id).ok());
        let resources: Vec<&Dictionary> = own.iter().filter_map(|(own, _)| *own).chain(above).collect();
        drawn(
            doc,
            &content,
            &resources,
            [unit, 0., 0., unit],
            0,
            &mut left,
            &mut sizes,
        );
        // Notes and stamps.
        for note in list(doc, on, b"Annots") {
            let Some(looks) = dictionary(doc, note).and_then(|note| inner(doc, note, b"AP")) else {
                continue;
            };
            if let Ok((_, Object::Stream(look))) = looks.get(b"N").and_then(|look| doc.dereference(look)) {
                form(doc, look, &resources, AS_IT_IS, 0, &mut left, &mut sizes);
            }
        }
    }
    sizes
}

/// The most drawings in drawings that are looked into, for a file made to have no end of them.
const MOST_FORMS: usize = 100_000;

fn form(
    doc: &Document,
    form: &Stream,
    around: &[&Dictionary],
    now: Matrix,
    depth: usize,
    left: &mut usize,
    sizes: &mut Sizes,
) {
    if depth == DEEPEST || *left == 0 {
        return;
    }
    *left -= 1;
    let content = if form.is_compressed() {
        form.decompressed_content_with_limit(MOST).unwrap_or_default()
    } else {
        form.content.clone()
    };
    let now = times(matrix(list(doc, &form.dict, b"Matrix")), now);
    let own = inner(doc, &form.dict, b"Resources");
    let resources = own.map_or_else(|| around.to_vec(), |own| vec![own]);
    drawn(doc, &content, &resources, now, depth + 1, left, sizes);
}

/// Goes through what draws a page, for the pictures in it.
fn drawn(
    doc: &Document,
    content: &[u8],
    resources: &[&Dictionary],
    start: Matrix,
    depth: usize,
    left: &mut usize,
    sizes: &mut Sizes,
) {
    let Ok(content) = Content::decode(content) else {
        return;
    };
    let (mut now, mut before) = (start, Vec::new());
    for step in &content.operations {
        match step.operator.as_str() {
            "q" => before.push(now),
            "Q" => now = before.pop().unwrap_or(start),
            "cm" => now = times(matrix(&step.operands), now),
            "Do" => {
                let Some(Object::Name(name)) = step.operands.first() else {
                    continue;
                };
                let named = resources
                    .iter()
                    .find_map(|one| inner(doc, one, b"XObject")?.get(name).ok());
                let Some(Ok((Some(id), Object::Stream(one)))) = named.map(|one| doc.dereference(one)) else {
                    continue;
                };
                let kind = one.dict.get(b"Subtype").and_then(Object::as_name);
                if kind.as_ref().is_ok_and(|kind| *kind == b"Form") {
                    form(doc, one, resources, now, depth, left, sizes);
                } else if kind.is_ok_and(|kind| kind == b"Image") {
                    let [a, b, c, d] = now;
                    let (width, height) = (a.hypot(b), c.hypot(d));
                    let mut keep = |id| {
                        let size = sizes.entry(id).or_insert((0., 0.));
                        *size = (size.0.max(width), size.1.max(height));
                    };
                    keep(id);
                    // Where one can be seen through it.
                    if let Ok(mask) = one.dict.get(b"SMask").and_then(Object::as_reference) {
                        keep(mask);
                    }
                }
            }
            _ => {}
        }
    }
}

/// The dots of a picture that can be made another one of.
fn dots(doc: &Document, stream: &Stream) -> Option<DynamicImage> {
    let number = |key: &[u8]| doc.dereference(stream.dict.get(key).ok()?).ok()?.1.as_i64().ok();
    let (width, height) = (
        u32::try_from(number(b"Width")?).ok()?,
        u32::try_from(number(b"Height")?).ok()?,
    );
    let is_stencil = stream.dict.get(b"ImageMask").and_then(Object::as_bool).unwrap_or(false);
    // Another one that goes with it dot by dot.
    let is_tied = stream.dict.has(b"Mask")
        || stream.dict.has(b"Matte")
        || inner(doc, &stream.dict, b"SMask").is_some_and(|mask| mask.has(b"Matte"));
    if is_stencil || is_tied || is_turned(doc, &stream.dict) || number(b"BitsPerComponent")? != 8 {
        return None;
    }
    let bytes = usize::try_from(u64::from(width) * u64::from(height)).ok()?;
    if width.checked_mul(height)? < FEWEST || bytes > MOST / 3 {
        return None;
    }
    let colors = colors(doc, stream.dict.get(b"ColorSpace").ok()?)?;
    let filters = stream.filters().unwrap_or_default();
    if let Some((&b"DCTDecode", others)) = filters.split_last() {
        let mut inside = stream.clone();
        if !others.is_empty() {
            // Packed once more around it.
            inside.dict.set(
                "Filter",
                others.iter().map(|&one| Object::Name(one.to_vec())).collect::<Vec<_>>(),
            );
            inside.dict.remove(b"DecodeParms");
            inside.content = inside.decompressed_content_with_limit(MOST).ok()?;
        }
        let mut decoder = JpegDecoder::new(Cursor::new(inside.content)).ok()?;
        let mut limits = Limits::default();
        limits.max_alloc = Some(MOST as u64);
        decoder.set_limits(limits).ok()?;
        let fits = matches!(
            (decoder.color_type(), colors),
            (ColorType::L8, 1) | (ColorType::Rgb8, 3)
        );
        return (fits && decoder.dimensions() == (width, height)).then(|| DynamicImage::from_decoder(decoder).ok())?;
    }
    let content = if filters.is_empty() {
        stream.content.clone()
    } else {
        stream.decompressed_content_with_limit(MOST).ok()?
    };
    // Some have a byte too many at the end.
    let mut content = content;
    content.truncate(bytes * colors);
    if colors == 1 {
        GrayImage::from_raw(width, height, content).map(DynamicImage::ImageLuma8)
    } else {
        RgbImage::from_raw(width, height, content).map(DynamicImage::ImageRgb8)
    }
}

/// How many values a dot has, for the colors that a JPEG can hold.
fn colors(doc: &Document, space: &Object) -> Option<usize> {
    match doc.dereference(space).ok()?.1 {
        Object::Name(name) => match name.as_slice() {
            b"DeviceGray" | b"CalGray" | b"G" => Some(1),
            b"DeviceRGB" | b"CalRGB" | b"RGB" => Some(3),
            _ => None,
        },
        Object::Array(parts) => match parts.first()?.as_name().ok()? {
            b"CalGray" => Some(1),
            b"CalRGB" => Some(3),
            b"ICCBased" => match dictionary(doc, parts.get(1)?)?.get(b"N").ok()?.as_i64().ok()? {
                1 => Some(1),
                3 => Some(3),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    }
}

/// The picture with as many dots as are seen where it is drawn, if that makes it smaller.
fn picture(
    doc: &Document,
    stream: &Stream,
    drawn: (f64, f64),
    (dots_to_inch, quality): (f64, u8),
    is_mask: bool,
) -> Option<Stream> {
    let before = dots(doc, stream)?;
    let (width, height) = (before.width(), before.height());
    let fits = |dots: u32, points: f64| f64::from(dots) / (points / INCH * dots_to_inch).max(1.);
    let too_many = fits(width, drawn.0).min(fits(height, drawn.1));
    let less = |dots: u32| saturating_u32((f64::from(dots) / too_many).round()).max(1);
    let after = if too_many > 1.1 {
        let (width, height) = (less(width), less(height));
        match before {
            DynamicImage::ImageLuma8(image) => resize(&image, width, height, FilterType::Triangle).into(),
            image => resize(&image.into_rgb8(), width, height, FilterType::Triangle).into(),
        }
    } else {
        before
    };
    let mut made = stream.clone();
    made.dict.remove(b"DecodeParms");
    made.dict.set("Width", i64::from(after.width()));
    made.dict.set("Height", i64::from(after.height()));
    if is_mask {
        // The traces a JPEG has at edges would be seen through.
        made.set_plain_content(after.into_bytes());
        made.compress().ok()?;
    } else {
        let mut bytes = Vec::new();
        after
            .write_with_encoder(JpegEncoder::new_with_quality(&mut bytes, quality))
            .ok()?;
        made.dict.set("Filter", "DCTDecode");
        made.set_content(bytes);
    }
    (made.content.len() < stream.content.len()).then_some(made)
}

/// The pictures that others are seen through.
fn masks(doc: &Document) -> HashSet<ObjectId> {
    let mask = |object: &Object| object.as_stream().ok()?.dict.get(b"SMask").ok()?.as_reference().ok();
    doc.objects.values().filter_map(mask).collect()
}

/// Whether the values of a picture mean something else than usual.
fn is_turned(doc: &Document, dictionary: &Dictionary) -> bool {
    let usual = list(doc, dictionary, b"Decode").chunks(2).all(|pair| {
        let [from, to] = [0, 1].map(|at| pair.get(at).and_then(|value| value.as_float_f64().ok()));
        from == Some(0.) && to == Some(1.)
    });
    !usual
}
