//! Pictures: read by the `image` crate, or by Windows' codecs where it has none for them, turned upright, made smaller
//! and written.

use crate::pdf::{Page, Pdf};
use crate::{Error, Options, Quality, Target, ending, facts};
use glint_core::{actions, avif, tools};
use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::codecs::tiff::TiffEncoder;
use image::imageops::FilterType as Resample;
use image::metadata::Orientation;
use image::{DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageError, ImageReader, Limits, RgbaImage};
use moxcms::{ColorProfile, DataColorSpace, Layout, TransformOptions};
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Cursor};
use std::path::Path;
use std::sync::atomic::AtomicBool;

/// The most memory the pixels of one picture may take: 2 GiB is a picture of 500 megapixels.
const MOST_BYTES: u64 = 2 << 30;
/// The longer side of a drawing that has no size anyone chose.
const DRAWN: f32 = 2048.;

/// A picture, upright.
struct Picture {
    pixels: DynamicImage,
    /// Its color profile, when it isn't sRGB for all we know.
    icc: Option<Vec<u8>>,
    /// What it says of itself: Exif data.
    facts: Option<Vec<u8>>,
}

/// Writes the picture at `path` as `target` to `made`.
///
/// # Errors
///
/// When it can't be read or written, or a tool it needs isn't there, fails or is stopped.
pub(crate) fn picture(
    path: &Path,
    made: &Path,
    target: Target,
    options: Options,
    stop: &AtomicBool,
) -> Result<(), Error> {
    if moves(path) && matches!(target, Target::Gif | Target::WebP) {
        return moving(path, made, target, options, stop);
    }
    let picture = read(path, options)?;
    if matches!(target, Target::WebP | Target::Avif) {
        return by_ffmpeg(picture, made, target, options, stop);
    }
    let file = BufWriter::new(File::create(made)?);
    write(picture, file, target, options)
}

/// Writes the pictures at `paths` to the PDF `made`, a page for each.
///
/// # Errors
///
/// When one of them can't be read, or the PDF can't be written.
pub(crate) fn pages(
    paths: &[impl AsRef<Path>],
    made: &Path,
    options: Options,
    stop: &AtomicBool,
    part: &(dyn Fn(f32) + Sync),
) -> Result<(), Error> {
    let mut pdf = Pdf::new(BufWriter::new(File::create(made)?))?;
    for (at, path) in paths.iter().enumerate() {
        let path = path.as_ref();
        // A scan can have many pages in one file.
        let scan = matches!(&*ending(path), "tif" | "tiff");
        let pages = if scan { frames(path).unwrap_or(1) } else { 1 };
        for page in 0..pages {
            if stop.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(actions::ToolError::Cancelled.into());
            }
            let picture = if pages > 1 {
                smaller(by_windows(path, page)?, options)
            } else {
                srgb(read(path, options)?)
            };
            let (width, height) = (picture.pixels.width(), picture.pixels.height());
            let mut jpeg = Vec::new();
            JpegEncoder::new_with_quality(&mut jpeg, jpeg_quality(options.quality))
                .encode_image(&on_white(picture.pixels))
                .map_err(unwritable)?;
            pdf.page(&Page { width, height, jpeg })?;
        }
        part(glint_model::num::nearest_f32(at + 1) / glint_model::num::nearest_f32(paths.len()));
    }
    pdf.end()?;
    Ok(())
}

fn unreadable(error: ImageError) -> Error {
    match error {
        ImageError::Limits(_) => Error::TooBig,
        ImageError::IoError(error) => Error::Io(error),
        error => Error::Unreadable(error.to_string()),
    }
}

fn unwritable(error: ImageError) -> Error {
    match error {
        ImageError::IoError(error) => Error::Io(error),
        error => Error::Unwritable(error.to_string()),
    }
}

/// The picture at `path`, as large as `options` say.
///
/// # Errors
///
/// When it can't be read, is no picture or is too large.
fn read(path: &Path, options: Options) -> Result<Picture, Error> {
    let mut picture = match &*ending(path) {
        "svg" | "svgz" => drawing(path, options.most)?,
        // Many are a TIFF whose first picture is a small one to look at. Windows' codecs find the photo.
        ext if RAW.split(' ').any(|own| own == ext) => by_camera(path, options)?,
        _ => match decoded(path)? {
            Some(picture) => picture,
            None => match by_core(path, options) {
                Some(picture) => picture,
                None => by_camera(path, options)?,
            },
        },
    };
    if !options.facts {
        picture.facts = None;
    } else if picture.facts.is_none() && matches!(&*ending(path), "tif" | "tiff") {
        picture.facts = facts::of(path);
    }
    Ok(smaller(picture, options))
}

/// `picture` with no more pixels than asked for.
fn smaller(mut picture: Picture, options: Options) -> Picture {
    if let Some(most) = options.most
        && picture.pixels.width().max(picture.pixels.height()) > most
    {
        picture.pixels = picture.pixels.resize(most, most, Resample::Lanczos3);
    }
    picture
}

/// The endings of what cameras write that isn't a picture yet.
const RAW: &str = "dng cr2 cr3 nef nrw arw srf sr2 raf orf rw2 pef srw";

/// A phone's or a camera's photo at `path`, by Windows' codecs, with what it says of itself.
///
/// # Errors
///
/// As [`by_windows`].
fn by_camera(path: &Path, options: Options) -> Result<Picture, Error> {
    Ok(Picture {
        facts: options.facts.then(|| facts::of(path)).flatten(),
        ..by_windows(path, 0)?
    })
}

/// The AVIF at `path`, which needs none of Windows' codecs. Upright, in sRGB. None when it is no AVIF, or can't be read.
fn by_core(path: &Path, options: Options) -> Option<Picture> {
    let read = avif::whole(path)?;
    let mut rgba = read.bgra;
    for [blue, _, red, _] in rgba.as_chunks_mut::<4>().0 {
        std::mem::swap(blue, red);
    }
    Some(Picture {
        pixels: RgbaImage::from_raw(read.width, read.height, rgba)?.into(),
        icc: None,
        facts: options.facts.then(|| facts::of(path)).flatten(),
    })
}

/// The picture at `path`, read here. None when `image` has no codec for it.
///
/// # Errors
///
/// When it is damaged or too large.
fn decoded(path: &Path) -> Result<Option<Picture>, Error> {
    let reader = ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MOST_BYTES);
    let mut reader = reader;
    reader.limits(limits);
    let mut decoder = match reader.into_decoder() {
        Ok(decoder) => decoder,
        Err(ImageError::Unsupported(_)) => return Ok(None),
        Err(error) => return Err(unreadable(error)),
    };
    let icc = decoder.icc_profile().ok().flatten().filter(|icc| is_rgb(icc));
    let mut facts = decoder.exif_metadata().ok().flatten();
    let turned = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    // The pixels are turned instead, so nothing may turn them a second time.
    if let Some(facts) = &mut facts {
        let _ = Orientation::remove_from_exif_chunk(facts);
    }
    let mut pixels = match DynamicImage::from_decoder(decoder) {
        Ok(pixels) => pixels,
        Err(ImageError::Unsupported(_)) => return Ok(None),
        Err(error) => return Err(unreadable(error)),
    };
    pixels.apply_orientation(turned);
    Ok(Some(Picture { pixels, icc, facts }))
}

/// Whether the color profile is one for red, green and blue, as the pixels are once they are read. That of a picture for
/// print isn't.
fn is_rgb(icc: &[u8]) -> bool {
    icc.get(16..20) == Some(b"RGB ")
}

/// Whether the picture at `path` is several that take turns.
fn moves(path: &Path) -> bool {
    ending(path) == "gif" && frames(path).is_ok_and(|count| count > 1)
}

/// Writes the GIF at `path`, which moves, as another one or as a WebP that moves.
///
/// # Errors
///
/// When it can't be read or written, or FFmpeg isn't there for a WebP, fails or is stopped.
fn moving(path: &Path, made: &Path, target: Target, options: Options, stop: &AtomicBool) -> Result<(), Error> {
    use image::AnimationDecoder as _;
    use image::codecs::gif::{GifDecoder, GifEncoder, Repeat};
    if target == Target::WebP {
        let mut command = tools::command("ffmpeg")?;
        command.args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y"]);
        command
            .args(["-protocol_whitelist", "file", "-format_whitelist", "gif", "-i"])
            .arg(path);
        if let Some(most) = options.most {
            command.arg("-vf");
            command.arg(format!(
                "scale='if(gt(iw,ih),min(iw,{most}),-1)':'if(gt(iw,ih),-1,min(ih,{most}))'"
            ));
        }
        command.args([
            "-c:v",
            "libwebp_anim",
            "-loop",
            "0",
            "-quality",
            webp_quality(options.quality),
        ]);
        command.arg(made);
        return Ok(actions::run_tool(command, "FFmpeg", stop, |_| {})?);
    }
    let decoder = GifDecoder::new(BufReader::new(File::open(path)?)).map_err(unreadable)?;
    let mut encoder = GifEncoder::new_with_speed(BufWriter::new(File::create(made)?), 10);
    encoder.set_repeat(Repeat::Infinite).map_err(unwritable)?;
    for frame in decoder.into_frames() {
        if stop.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(actions::ToolError::Cancelled.into());
        }
        let frame = frame.map_err(unreadable)?;
        let delay = frame.delay();
        let picture = Picture {
            pixels: DynamicImage::ImageRgba8(frame.into_buffer()),
            icc: None,
            facts: None,
        };
        let pixels = smaller(picture, options).pixels.into_rgba8();
        encoder
            .encode_frame(image::Frame::from_parts(pixels, 0, 0, delay))
            .map_err(unwritable)?;
    }
    Ok(())
}

/// Has Windows' codecs look at the picture at `path`, on a thread that is theirs alone.
///
/// # Errors
///
/// When there is no codec for it, or it is damaged.
fn with_windows<T: Send>(
    path: &Path,
    look: impl FnOnce(&windows::Graphics::Imaging::BitmapDecoder) -> windows::core::Result<T> + Send,
) -> Result<T, Error> {
    use windows::Graphics::Imaging::BitmapDecoder;
    use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
    let bytes = fs::read(path)?;
    let read = move || -> windows::core::Result<T> {
        glint_win::com::mta();
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream.GetOutputStreamAt(0)?)?;
        writer.WriteBytes(&bytes)?;
        writer.StoreAsync()?.join()?;
        writer.FlushAsync()?.join()?;
        look(&BitmapDecoder::CreateAsync(&stream)?.join()?)
    };
    let read = std::thread::scope(|scope| scope.spawn(read).join());
    read.map_err(|_| Error::Unreadable("the codec crashed".into()))?
        .map_err(|error| Error::Unreadable(error.message()))
}

/// How many pictures the file at `path` has.
///
/// # Errors
///
/// As [`with_windows`].
fn frames(path: &Path) -> Result<u32, Error> {
    with_windows(path, windows::Graphics::Imaging::BitmapDecoder::FrameCount)
}

/// The picture number `frame` in the file at `path` by the codecs Windows has. Upright, in sRGB.
///
/// # Errors
///
/// When Windows has no codec for it, or it is damaged or too large.
fn by_windows(path: &Path, frame: u32) -> Result<Picture, Error> {
    use windows::Graphics::Imaging::{
        BitmapAlphaMode, BitmapPixelFormat, BitmapTransform, ColorManagementMode, ExifOrientationMode,
    };
    let read = with_windows(path, |decoder| {
        let decoder = decoder.GetFrameAsync(frame)?.join()?;
        let (width, height) = (decoder.OrientedPixelWidth()?, decoder.OrientedPixelHeight()?);
        if u64::from(width) * u64::from(height) * 4 > MOST_BYTES {
            return Ok(None);
        }
        let pixels = decoder
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Rgba8,
                BitmapAlphaMode::Straight,
                &BitmapTransform::new()?,
                ExifOrientationMode::RespectExifOrientation,
                ColorManagementMode::ColorManageToSRgb,
            )?
            .join()?;
        Ok(Some((width, height, pixels.DetachPixelData()?.to_vec())))
    });
    let (width, height, rgba) = read?.ok_or(Error::TooBig)?;
    let pixels = RgbaImage::from_raw(width, height, rgba).ok_or_else(|| Error::Unreadable("it is cut off".into()))?;
    Ok(Picture {
        pixels: DynamicImage::ImageRgba8(pixels),
        icc: None,
        facts: None,
    })
}

/// A drawing made of lines, in pixels: `most` of them on the longer side. What it links to is left out.
///
/// # Errors
///
/// When it can't be read or is no drawing.
fn drawing(path: &Path, most: Option<u32>) -> Result<Picture, Error> {
    use resvg::{tiny_skia, usvg};
    let options = usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    };
    let unreadable = |error: &dyn std::fmt::Display| Error::Unreadable(error.to_string());
    let tree = usvg::Tree::from_data(&fs::read(path)?, &options).map_err(|error| unreadable(&error))?;
    let size = tree.size();
    let longer = size.width().max(size.height());
    let wanted = most.map_or_else(|| longer.max(DRAWN), glint_model::num::nearest_f32);
    let scale = wanted / longer;
    let drawn = size
        .to_int_size()
        .scale_by(scale)
        .ok_or_else(|| unreadable(&"it has no size"))?;
    if u64::from(drawn.width()) * u64::from(drawn.height()) * 4 > MOST_BYTES {
        return Err(Error::TooBig);
    }
    let mut pixels = tiny_skia::Pixmap::new(drawn.width(), drawn.height()).ok_or(Error::TooBig)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixels.as_mut(),
    );
    let rgba = pixels
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let color = pixel.demultiply();
            [color.red(), color.green(), color.blue(), color.alpha()]
        })
        .collect();
    let pixels = RgbaImage::from_raw(drawn.width(), drawn.height(), rgba).ok_or(Error::TooBig)?;
    Ok(Picture {
        pixels: DynamicImage::ImageRgba8(pixels),
        icc: None,
        facts: None,
    })
}

/// `picture` in the colors of a screen, for a kind that keeps no color profile.
fn srgb(mut picture: Picture) -> Picture {
    let Some(icc) = picture.icc.take() else {
        return picture;
    };
    let Ok(profile) = ColorProfile::new_from_slice(&icc) else {
        return picture;
    };
    if profile.color_space != DataColorSpace::Rgb {
        return picture;
    }
    let to_srgb = profile.create_transform_8bit(
        Layout::Rgba,
        &ColorProfile::new_srgb(),
        Layout::Rgba,
        TransformOptions::default(),
    );
    let Ok(to_srgb) = to_srgb else {
        return picture;
    };
    let before = picture.pixels.to_rgba8();
    let mut after = RgbaImage::new(before.width(), before.height());
    if to_srgb.transform(before.as_raw(), &mut after).is_ok() {
        picture.pixels = DynamicImage::ImageRgba8(after);
    }
    picture
}

/// `pixels` on white, for a kind that has nothing see-through.
fn on_white(pixels: DynamicImage) -> DynamicImage {
    if !pixels.color().has_alpha() {
        return DynamicImage::ImageRgb8(pixels.into_rgb8());
    }
    let pixels = pixels.into_rgba8();
    let mut white = image::RgbImage::new(pixels.width(), pixels.height());
    for (to, from) in white.pixels_mut().zip(pixels.pixels()) {
        let [red, green, blue, alpha] = from.0.map(u16::from);
        let over = |color: u16| u8::try_from((color * alpha + 255 * (255 - alpha) + 127) / 255).unwrap_or(u8::MAX);
        to.0 = [over(red), over(green), over(blue)];
    }
    DynamicImage::ImageRgb8(white)
}

const fn webp_quality(quality: Quality) -> &'static str {
    match quality {
        Quality::Small => "65",
        Quality::Good => "80",
        Quality::Best => "95",
    }
}

const fn jpeg_quality(quality: Quality) -> u8 {
    match quality {
        Quality::Small => 70,
        Quality::Good => 85,
        Quality::Best => 95,
    }
}

/// Writes `picture` as `target`, one of those made here.
///
/// # Errors
///
/// When it can't be written.
fn write<W: std::io::Write + std::io::Seek>(
    picture: Picture,
    mut out: W,
    target: Target,
    options: Options,
) -> Result<(), Error> {
    match target {
        Target::Jpeg => {
            let mut encoder = JpegEncoder::new_with_quality(&mut out, jpeg_quality(options.quality));
            keep(&mut encoder, picture.icc, picture.facts);
            encode(encoder, &on_white(picture.pixels))
        }
        Target::Png => {
            let mut encoder = PngEncoder::new_with_quality(&mut out, CompressionType::Default, FilterType::Adaptive);
            keep(&mut encoder, picture.icc, picture.facts);
            encode(encoder, &with_whole_numbers(picture.pixels))
        }
        Target::Tiff => {
            let mut encoder = TiffEncoder::new(&mut out);
            keep(&mut encoder, picture.icc, None);
            encode(encoder, &plain(picture.pixels))
        }
        Target::Bmp => {
            let picture = srgb(picture);
            let pixels = if picture.pixels.color().has_alpha() {
                DynamicImage::ImageRgba8(picture.pixels.into_rgba8())
            } else {
                DynamicImage::ImageRgb8(picture.pixels.into_rgb8())
            };
            pixels.write_to(&mut out, image::ImageFormat::Bmp).map_err(unwritable)
        }
        Target::Gif => {
            let pixels = DynamicImage::ImageRgba8(srgb(picture).pixels.into_rgba8());
            pixels.write_to(&mut out, image::ImageFormat::Gif).map_err(unwritable)
        }
        Target::Ico => icon(&srgb(picture).pixels, out),
        _ => Err(Error::NoProgram),
    }
}

/// Gives `encoder` the color profile and what the picture says of itself. A kind that has no room for them goes without.
fn keep(encoder: &mut impl ImageEncoder, icc: Option<Vec<u8>>, facts: Option<Vec<u8>>) {
    if let Some(icc) = icc {
        let _ = encoder.set_icc_profile(icc);
    }
    if let Some(facts) = facts {
        let _ = encoder.set_exif_metadata(facts);
    }
}

/// Writes `pixels` by `encoder`.
///
/// # Errors
///
/// When they can't be written.
fn encode(encoder: impl ImageEncoder, pixels: &DynamicImage) -> Result<(), Error> {
    pixels.write_with_encoder(encoder).map_err(unwritable)
}

/// `pixels` without the numbers with a point that some pictures are made of, which PNG can't hold.
fn with_whole_numbers(pixels: DynamicImage) -> DynamicImage {
    match pixels.color().into() {
        ExtendedColorType::Rgb32F => DynamicImage::ImageRgb16(pixels.into_rgb16()),
        ExtendedColorType::Rgba32F => DynamicImage::ImageRgba16(pixels.into_rgba16()),
        _ => pixels,
    }
}

/// `pixels` in a form TIFF has: gray with something see-through isn't one.
fn plain(pixels: DynamicImage) -> DynamicImage {
    match pixels.color().into() {
        ExtendedColorType::La8 => DynamicImage::ImageRgba8(pixels.into_rgba8()),
        ExtendedColorType::La16 => DynamicImage::ImageRgba16(pixels.into_rgba16()),
        _ => pixels,
    }
}

/// An icon with `pixels` in each size Windows asks for that isn't larger than they are, in the middle of a square.
///
/// # Errors
///
/// When it can't be written.
fn icon(pixels: &DynamicImage, out: impl std::io::Write) -> Result<(), Error> {
    const SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];
    let longer = pixels.width().max(pixels.height());
    let frames = SIZES
        .into_iter()
        .filter(|size| *size <= longer.max(SIZES[0]))
        .map(|size| {
            let small = pixels.resize(size, size, Resample::Lanczos3).into_rgba8();
            let mut square = RgbaImage::new(size, size);
            let at = |own: u32| i64::from((size - own.min(size)) / 2);
            image::imageops::overlay(&mut square, &small, at(small.width()), at(small.height()));
            IcoFrame::as_png(square.as_raw(), size, size, ExtendedColorType::Rgba8)
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(unwritable)?;
    IcoEncoder::new(out).encode_images(&frames).map_err(unwritable)
}

/// Writes `picture` as WebP or AVIF: FFmpeg makes it of a PNG beside `made`, which goes again.
///
/// # Errors
///
/// When FFmpeg isn't there, fails or is stopped, or a file can't be written.
fn by_ffmpeg(
    mut picture: Picture,
    made: &Path,
    target: Target,
    options: Options,
    stop: &AtomicBool,
) -> Result<(), Error> {
    let between = made.with_extension("between.png");
    let mut png = Cursor::new(Vec::new());
    let said = picture.facts.take();
    let pixels = srgb(picture).pixels;
    let pixels = if pixels.color().has_alpha() {
        DynamicImage::ImageRgba8(pixels.into_rgba8())
    } else {
        DynamicImage::ImageRgb8(pixels.into_rgb8())
    };
    let encoder = PngEncoder::new_with_quality(&mut png, CompressionType::Fast, FilterType::Adaptive);
    encode(encoder, &pixels)?;
    fs::write(&between, png.into_inner())?;
    let mut command = tools::command("ffmpeg")?;
    command.args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y"]);
    command.args(["-protocol_whitelist", "file", "-i"]).arg(&between);
    let quality = match (target, options.quality) {
        (Target::WebP, quality) => webp_quality(quality),
        (_, Quality::Small) => "36",
        (_, Quality::Good) => "26",
        (_, Quality::Best) => "16",
    };
    if target == Target::WebP {
        command.args(["-c:v", "libwebp", "-quality", quality, "-compression_level", "4"]);
    } else {
        command.args([
            "-c:v",
            "libaom-av1",
            "-still-picture",
            "1",
            "-cpu-used",
            "6",
            "-crf",
            quality,
        ]);
        // An alpha plane is a picture of its own in an AVIF, which FFmpeg makes of a second stream. The colors' own way of
        // being written, RGB, is none that a gray picture can have.
        if pixels.color().has_alpha() {
            command.args([
                "-filter_complex",
                "[0:v]split[c][a];[c]format=yuv444p[c1];[a]alphaextract,setparams=colorspace=bt709:range=pc[a1]",
            ]);
            command.args(["-map", "[c1]", "-map", "[a1]"]);
        } else {
            command.args(["-pix_fmt", "yuv420p"]);
        }
    }
    command.arg(made);
    let done = actions::run_tool(command, "FFmpeg", stop, |_| {});
    fs::remove_file(&between)?;
    done?;
    if target == Target::WebP
        && let Some(said) = said
        && let Some(whole) = facts::in_webp(&fs::read(made)?, &said, pixels.width(), pixels.height())
    {
        fs::write(made, whole)?;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    /// A picture of `width` x `height` pixels: red on the left, blue on the right.
    pub(crate) fn two_colors(width: u32, height: u32) -> DynamicImage {
        DynamicImage::ImageRgb8(image::RgbImage::from_fn(width, height, |x, _| {
            image::Rgb(if x < width / 2 { [220, 20, 20] } else { [20, 20, 220] })
        }))
    }

    /// Exif data that says only that the picture is to be turned, as a phone held upright writes it.
    pub(crate) fn turned() -> Vec<u8> {
        b"II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".to_vec()
    }

    pub(crate) fn jpeg(pixels: &DynamicImage, facts: Option<Vec<u8>>) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = JpegEncoder::new_with_quality(&mut out, 95);
        keep(&mut encoder, None, facts);
        encode(encoder, pixels).expect("it is written");
        out
    }
}
