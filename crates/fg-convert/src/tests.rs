//! Conversions from file to file. Those by another program are `#[ignore]`d: they run where it is installed.

use super::pictures::testing::{jpeg, turned, two_colors};
use super::*;
use image::{DynamicImage, GenericImageView, ImageDecoder, ImageReader, Rgba};
use std::fs;
use std::sync::atomic::AtomicU32;

/// A folder that goes when it is dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let own = MADE.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("fg-convert ä {}-{own}", std::process::id()));
        fs::create_dir_all(&folder).expect("a folder");
        Self(folder)
    }

    fn put(&self, name: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, bytes).expect("it is written");
        path
    }

    fn names(&self) -> Vec<String> {
        let entries = fs::read_dir(&self.0).expect("the folder");
        let mut names: Vec<String> = entries
            .map(|entry| into_text(entry.expect("an entry").file_name()))
            .collect();
        names.sort();
        names
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn beside() -> Output {
    Output::Beside { suffix: String::new() }
}

fn run(files: Vec<PathBuf>, target: Target, options: Options) -> Report {
    convert(files, target, options, &beside(), &AtomicBool::new(false), &|_| {}).expect("it runs")
}

fn made(path: &Path, target: Target, options: Options) -> PathBuf {
    let report = run(vec![path.to_path_buf()], target, options);
    assert_eq!(report.failed, [], "{target:?}");
    report.made.first().map(PathBuf::from).expect("one file")
}

fn opened(path: &Path) -> DynamicImage {
    let reader = ImageReader::open(path)
        .expect("it is there")
        .with_guessed_format()
        .expect("it is read");
    reader.decode().expect("it is a picture")
}

fn near(pixel: Rgba<u8>, wanted: [u8; 3]) -> bool {
    pixel
        .0
        .iter()
        .zip(wanted)
        .all(|(own, wanted)| own.abs_diff(wanted) < 12)
}

#[test]
fn each_kind_of_picture_is_one_again_when_it_is_opened() {
    let dir = Scratch::new();
    let photo = dir.put("photo.jpg", jpeg(&two_colors(80, 40), None));
    for target in [Target::Png, Target::Tiff, Target::Bmp, Target::Gif, Target::Jpeg] {
        let made = made(&photo, target, Options::default());
        let picture = opened(&made);
        assert_eq!(picture.dimensions(), (80, 40), "{target:?}");
        assert!(near(picture.get_pixel(5, 5), [220, 20, 20]), "{target:?}");
        assert!(near(picture.get_pixel(75, 35), [20, 20, 220]), "{target:?}");
    }
    // Nothing was written over: the original is a JPEG too.
    assert!(dir.names().contains(&"photo (2).jpg".to_owned()), "{:?}", dir.names());
}

#[test]
fn a_photo_held_upright_stays_upright_and_is_turned_once() {
    let dir = Scratch::new();
    let photo = dir.put("photo.jpg", jpeg(&two_colors(80, 40), Some(turned())));
    for target in [Target::Png, Target::Jpeg] {
        let made = made(&photo, target, Options::default());
        let picture = opened(&made);
        assert_eq!(picture.dimensions(), (40, 80), "{target:?}");
        assert!(near(picture.get_pixel(20, 5), [220, 20, 20]), "{target:?}");
        let mut decoder = ImageReader::open(&made).expect("it").into_decoder().expect("a picture");
        assert_eq!(
            decoder.orientation().expect("one"),
            image::metadata::Orientation::NoTransforms,
            "{target:?}"
        );
    }
}

#[test]
fn what_a_picture_says_of_itself_goes_along_unless_it_is_to_stay_behind() {
    let dir = Scratch::new();
    let photo = dir.put("photo.jpg", jpeg(&two_colors(8, 8), Some(turned())));
    assert!(says(&photo, Target::Png, true));
    assert!(!says(&photo, Target::Png, false));
}

/// Whether the picture made of `photo` says something of itself.
fn says(photo: &Path, target: Target, facts: bool) -> bool {
    let options = Options {
        facts,
        ..Options::default()
    };
    let made = made(photo, target, options);
    let mut decoder = ImageReader::open(made).expect("it").into_decoder().expect("a picture");
    decoder.exif_metadata().expect("it is read").is_some()
}

#[test]
#[ignore = "needs FFmpeg"]
fn a_picture_for_the_web_keeps_what_it_says_of_itself() {
    use_tools();
    let dir = Scratch::new();
    let photo = dir.put("photo.jpg", jpeg(&two_colors(80, 40), Some(turned())));
    assert!(says(&photo, Target::WebP, true));
    assert!(!says(&photo, Target::WebP, false));
}

#[test]
fn a_picture_is_made_smaller_and_never_larger() {
    let dir = Scratch::new();
    let photo = dir.put("photo.jpg", jpeg(&two_colors(400, 200), None));
    let size = |most| {
        let options = Options {
            most: Some(most),
            ..Options::default()
        };
        opened(&made(&photo, Target::Png, options)).dimensions()
    };
    assert_eq!(size(100), (100, 50));
    assert_eq!(size(1000), (400, 200));
}

#[test]
fn what_is_see_through_becomes_white_where_nothing_can_be() {
    let dir = Scratch::new();
    let mut picture = image::RgbaImage::from_pixel(20, 20, Rgba([0, 0, 0, 0]));
    picture.put_pixel(0, 0, Rgba([10, 10, 10, 255]));
    let path = dir.0.join("logo.png");
    DynamicImage::ImageRgba8(picture).save(&path).expect("it is written");
    let on_white = opened(&made(&path, Target::Jpeg, Options::default()));
    assert!(near(on_white.get_pixel(15, 15), [255, 255, 255]));
    let kept = opened(&made(&path, Target::Tiff, Options::default()));
    assert_eq!(kept.get_pixel(15, 15).0[3], 0);
}

#[test]
fn an_icon_has_every_size_up_to_that_of_the_picture() {
    let dir = Scratch::new();
    let photo = dir.put("photo.jpg", jpeg(&two_colors(100, 50), None));
    let icon = fs::read(made(&photo, Target::Ico, Options::default())).expect("it");
    let sizes: Vec<u8> = icon[6..]
        .chunks(16)
        .take(usize::from(icon[4]))
        .map(|entry| entry[0])
        .collect();
    assert_eq!(sizes, [16, 24, 32, 48, 64]);
}

#[test]
fn pictures_become_one_pdf_together() {
    let dir = Scratch::new();
    let first = dir.put("a.jpg", jpeg(&two_colors(80, 40), None));
    let second = dir.put("b.jpg", jpeg(&two_colors(40, 80), None));
    let report = run(vec![first, second], Target::Pdf, Options::default());
    assert_eq!(report.failed, []);
    assert_eq!(dir.names(), ["a.jpg", "a.pdf", "b.jpg"]);
    let pdf = fs::read(dir.0.join("a.pdf")).expect("it");
    let count = |needle: &[u8]| pdf.windows(needle.len()).filter(|part| *part == needle).count();
    assert_eq!(count(b"/Type/Page/"), 2);
}

#[test]
fn a_drawing_is_drawn_and_what_it_links_to_is_left_out() {
    let dir = Scratch::new();
    dir.put("secret.png", b"");
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="10" height="5">
        <rect width="10" height="5" fill="#dc1414"/><image xlink:href="secret.png" width="10" height="5"/></svg>"##;
    let drawing = dir.put("drawing.svg", svg);
    let options = Options {
        most: Some(200),
        ..Options::default()
    };
    let picture = opened(&made(&drawing, Target::Png, options));
    assert_eq!(picture.dimensions(), (200, 100));
    assert!(near(picture.get_pixel(100, 50), [220, 20, 20]));
}

#[test]
fn a_broken_picture_leaves_nothing_behind_and_says_why() {
    let dir = Scratch::new();
    let whole = jpeg(&two_colors(80, 40), None);
    let broken = dir.put("broken.png", b"\x89PNG\r\n\x1a\nnothing");
    let fine = dir.put("fine.jpg", whole);
    let report = run(vec![broken, fine], Target::Bmp, Options::default());
    assert_eq!((report.made.len(), report.failed.len()), (1, 1));
    assert_eq!(dir.names(), ["broken.png", "fine.bmp", "fine.jpg"]);
}

#[test]
fn a_kind_is_known_by_its_ending_and_only_what_goes_together_is_converted_together() {
    let family_of = |names: &[&str]| shared_family(names.iter().map(Path::new));
    assert_eq!(family_of(&["a.JPG", "b.heic"]), Some(Family::Picture));
    assert_eq!(family_of(&["a.mp3", "b.flac"]), Some(Family::Sound));
    assert_eq!(family_of(&["a.docx", "b.xlsx"]), Some(Family::Office));
    assert_eq!(family_of(&["b.xlsx", "a.docx"]), Some(Family::Office));
    assert_eq!(family_of(&["a.jpg", "b.mp3"]), None);
    assert_eq!(family_of(&["a.exe"]), None);
    assert_eq!(family_of(&[]), None);
    for target in Target::ALL {
        let fits = [
            Family::Picture,
            Family::Sound,
            Family::Video,
            Family::Text,
            Family::Office,
        ];
        assert!(
            fits.into_iter().any(|family| target.fits(family)),
            "{target:?} is made of nothing"
        );
    }
}

/// A tone and a picture that moves, made by FFmpeg.
fn clip(dir: &Scratch, name: &str) -> PathBuf {
    let path = dir.0.join(name);
    let mut command = tools::command("ffmpeg").expect("FFmpeg");
    command.args(["-hide_banner", "-loglevel", "error", "-y"]);
    command.args(["-f", "lavfi", "-i", "testsrc=s=640x360:d=1:r=15"]);
    command.args(["-f", "lavfi", "-i", "sine=d=1", "-shortest"]).arg(&path);
    assert!(command.status().expect("it runs").success());
    path
}

fn use_tools() {
    glint_core::host::set_identifier("dev.musiker15.gfiles");
    tools::init_outside_app();
}

#[test]
#[ignore = "needs FFmpeg"]
fn a_video_becomes_each_other_kind() {
    use_tools();
    let dir = Scratch::new();
    let video = clip(&dir, "clip.mkv");
    for target in Target::ALL.into_iter().filter(|target| target.fits(Family::Video)) {
        let options = Options {
            most: target.has_size(Family::Video).then_some(180),
            ..Options::default()
        };
        let made = made(&video, target, options);
        let probe = media_tools::probe(&made).expect("it is read");
        if target.is_sound() {
            assert!(
                !probe.audio.is_empty() && probe.video.is_empty(),
                "{target:?}: {probe:?}"
            );
        } else {
            assert_eq!(
                probe.height,
                if target == Target::Mkv { 360 } else { 180 },
                "{target:?}: {probe:?}"
            );
        }
    }
}

#[test]
fn an_avif_becomes_others_without_a_codec_of_windows() {
    let dir = Scratch::new();
    // Red over blue on the left, and nothing on the right.
    let fixture = include_bytes!("../../glint-core/src/avif/fixtures/see-through.avif");
    let clear = dir.put("clear.avif", fixture);
    // Some that are saved from the web have another picture's name.
    let named = dir.put("named.jpg", fixture);
    for (path, target) in [(&clear, Target::Png), (&named, Target::Png), (&clear, Target::Tiff)] {
        let picture = opened(&made(path, target, Options::default()));
        assert_eq!(picture.dimensions(), (48, 32));
        let near = |x: u32, y: u32, color: [u8; 3]| near(picture.get_pixel(x, y), color);
        assert!(near(12, 8, [220, 40, 30]) && near(12, 24, [40, 70, 210]), "{target:?}");
        assert_eq!([picture.get_pixel(12, 8).0[3], picture.get_pixel(36, 8).0[3]], [255, 0]);
    }
}

#[test]
#[ignore = "needs FFmpeg"]
fn a_picture_becomes_a_smaller_one_for_the_web() {
    use_tools();
    let dir = Scratch::new();
    let photo = dir.put("photo.jpg", jpeg(&two_colors(80, 40), None));
    let webp = opened(&made(&photo, Target::WebP, Options::default()));
    assert!(near(webp.get_pixel(5, 5), [220, 20, 20]));
    let avif = fs::read(made(&photo, Target::Avif, Options::default())).expect("it");
    assert_eq!(avif.get(4..12), Some(&b"ftypavif"[..]));
    let clear = dir.0.join("clear.png");
    let pixels = image::RgbaImage::from_pixel(64, 64, Rgba([200, 0, 0, 100]));
    DynamicImage::ImageRgba8(pixels).save(&clear).expect("it is written");
    let webp = opened(&made(&clear, Target::WebP, Options::default()));
    assert!(webp.get_pixel(9, 9).0[3].abs_diff(100) < 5);
    made(&clear, Target::Avif, Options::default());
    assert_eq!(dir.names().len(), 6, "{:?}", dir.names());
}

const LETTER: &str = "# Größe\n\nA *letter* with ![a picture](red.png) and ![one from afar](http://127.0.0.1:1/x.png).\n\n\
    <iframe src=\"file:///C:/Windows/win.ini\"></iframe>\n\n<img src=\"\\\\127.0.0.1\\x\\y.png\">\n\nThe end.\n";

#[test]
#[ignore = "needs pandoc"]
fn a_document_becomes_each_other_kind_and_fetches_nothing() {
    use_tools();
    let dir = Scratch::new();
    DynamicImage::ImageRgb8(image::RgbImage::from_pixel(8, 8, image::Rgb([200, 0, 0])))
        .save(dir.0.join("red.png"))
        .expect("it is written");
    let letter = dir.put("letter.md", LETTER);
    for target in Target::ALL.into_iter().filter(|target| target.fits(Family::Text)) {
        made(&letter, target, Options::default());
    }
    let page = fs::read_to_string(dir.0.join("letter.html")).expect("it");
    assert!(
        page.contains("Größe") && page.contains("data:image/png;base64,"),
        "{page}"
    );
    for gone in ["127.0.0.1", "iframe", "win.ini"] {
        assert!(!page.contains(gone), "{gone}: {page}");
    }
    // And back, with the picture that is in it.
    let again = made(&dir.0.join("letter.docx"), Target::Html, Options::default());
    let page = fs::read_to_string(again).expect("it");
    assert!(
        page.contains("Größe") && page.contains("data:image/png;base64,"),
        "{page}"
    );
    // As Markdown its picture is a file of its own, which the text names by where it is.
    let marked = made(&dir.0.join("letter.docx"), Target::Markdown, Options::default());
    let folder = dir.0.join("letter.docx media");
    assert!(folder.is_dir(), "{:?}", dir.names());
    let text = fs::read_to_string(marked).expect("it");
    assert!(
        text.contains("letter.docx media/") || text.contains("letter.docx%20media/"),
        "{text}"
    );
    // None of these takes another file in, however it asks for it.
    dir.put("secret.txt", "SECRET");
    for (name, text) in [
        ("a.rst", ".. include:: secret.txt\n\nThe end.\n"),
        ("a.org", "#+INCLUDE: \"secret.txt\"\n\nThe end.\n"),
        ("a.tex", "\\input{secret.txt}\n\nThe end.\n"),
        (
            "a.html",
            "<iframe src=\"secret.txt\"></iframe><object data=\"secret.txt\"></object><p>The end.",
        ),
    ] {
        let page = made(&dir.put(name, text), Target::Html, Options::default());
        let page = fs::read_to_string(page).expect("it");
        assert!(page.contains("The end.") && !page.contains("SECRET"), "{name}: {page}");
        assert!(!page.contains("U0VDUkVU"), "{name}: {page}");
    }
    let text = dir.put("plain.txt", "one <b>\ntwo\n\nthree");
    let page = fs::read_to_string(made(&text, Target::Html, Options::default())).expect("it");
    assert!(page.contains("one &lt;b&gt;") && page.contains("three"), "{page}");
}

#[test]
#[ignore = "needs Office"]
fn office_makes_a_pdf_of_its_documents() {
    use_tools();
    let dir = Scratch::new();
    let letter = dir.put("letter.rtf", r"{\rtf1\ansi A letter\par With words.\par}");
    let pdf = fs::read(made(&letter, Target::Pdf, Options::default())).expect("it");
    assert!(pdf.starts_with(b"%PDF-"));
    let table = dir.put("table.ods", b"this is no table");
    let report = run(vec![table], Target::Pdf, Options::default());
    assert_eq!((report.made.len(), report.failed.len()), (0, 1), "{:?}", report.failed);
}

#[test]
#[ignore = "needs Edge"]
fn a_page_is_printed_without_a_way_to_the_network() {
    use_tools();
    let dir = Scratch::new();
    let page = dir.put(
        "page.html",
        "<meta charset=utf-8><h1>Größe</h1><img src=\"http://127.0.0.1:1/x.png\"><p>The end.",
    );
    let pdf = fs::read(made(&page, Target::Pdf, Options::default())).expect("it");
    assert!(pdf.starts_with(b"%PDF-"));
    assert_eq!(dir.names(), ["page.html", "page.pdf"]);
}

#[test]
fn a_drawing_larger_than_the_memory_is_refused() {
    let dir = Scratch::new();
    let drawing = dir.put(
        "huge.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="500000" height="500000"><rect width="9" height="9"/></svg>"#,
    );
    let report = run(vec![drawing], Target::Png, Options::default());
    assert_eq!((report.made.len(), report.failed.len()), (0, 1));
}

#[test]
fn a_run_leaves_the_work_of_another_in_the_same_folder_alone() {
    let dir = Scratch::new();
    let photos = ["a.png", "b.png"].map(|name| {
        let path = dir.0.join(name);
        two_colors(80, 40).save(&path).expect("it is written");
        path
    });
    // The second one runs from its beginning to its end while the first is between its files.
    let second = std::sync::Once::new();
    let progress = |_: Progress| {
        second.call_once(|| {
            made(&photos[1], Target::Jpeg, Options::default());
        });
    };
    let stop = AtomicBool::new(false);
    let report = convert(
        photos.to_vec(),
        Target::Bmp,
        Options::default(),
        &beside(),
        &stop,
        &progress,
    );
    assert_eq!(report.expect("it runs").made.len(), 2);
    assert_eq!(dir.names(), ["a.bmp", "a.png", "b.bmp", "b.jpg", "b.png"]);
}

#[test]
fn every_page_of_a_scan_gets_into_the_pdf() {
    use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapEncoder, BitmapPixelFormat};
    use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
    let write = || -> windows::core::Result<Vec<u8>> {
        glint_win::com::mta();
        let stream = InMemoryRandomAccessStream::new()?;
        let encoder = BitmapEncoder::CreateAsync(BitmapEncoder::TiffEncoderId()?, &stream)?.join()?;
        for page in 0..3 {
            if page > 0 {
                encoder.GoToNextFrameAsync()?.join()?;
            }
            let (format, alpha) = (BitmapPixelFormat::Rgba8, BitmapAlphaMode::Ignore);
            encoder.SetPixelData(format, alpha, 4, 4, 96., 96., &[80 * page; 64])?;
        }
        encoder.FlushAsync()?.join()?;
        let size = u32::try_from(stream.Size()?).expect("small");
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
        reader.LoadAsync(size)?.join()?;
        let mut bytes = vec![0; size as usize];
        reader.ReadBytes(&mut bytes)?;
        Ok(bytes)
    };
    let scan = std::thread::scope(|scope| scope.spawn(write).join());
    let dir = Scratch::new();
    let scan = dir.put("scan.tif", scan.expect("no crash").expect("it is written"));
    let pdf = fs::read(made(&scan, Target::Pdf, Options::default())).expect("the pdf");
    let count = |needle: &[u8]| pdf.windows(needle.len()).filter(|part| *part == needle).count();
    assert_eq!(count(b"/Type/Page/"), 3);
}

/// A GIF whose picture changes once.
fn moving_gif(dir: &Scratch) -> PathBuf {
    let path = dir.0.join("moving.gif");
    let file = fs::File::create(&path).expect("a file");
    let mut encoder = image::codecs::gif::GifEncoder::new(file);
    for shade in [0, 250] {
        let pixels = image::RgbaImage::from_pixel(60, 30, Rgba([shade, 0, 0, 255]));
        encoder.encode_frame(image::Frame::new(pixels)).expect("a frame");
    }
    drop(encoder);
    path
}

#[test]
fn a_picture_that_moves_still_does_when_it_is_smaller() {
    use image::AnimationDecoder;
    let dir = Scratch::new();
    let options = Options {
        most: Some(20),
        ..Options::default()
    };
    let small = fs::File::open(made(&moving_gif(&dir), Target::Gif, options)).expect("it");
    let small = image::codecs::gif::GifDecoder::new(io::BufReader::new(small)).expect("a GIF");
    let frames = small.into_frames().collect_frames().expect("its frames");
    assert_eq!(frames.len(), 2);
    assert_eq!(frames[0].buffer().dimensions(), (20, 10));
}

#[test]
#[ignore = "needs FFmpeg"]
fn a_picture_that_moves_does_so_as_a_webp_too() {
    use_tools();
    let dir = Scratch::new();
    let webp = fs::read(made(&moving_gif(&dir), Target::WebP, Options::default())).expect("it");
    assert!(webp.windows(4).filter(|part| part == b"ANMF").count() >= 2);
}

/// Runs FFmpeg with `args`, for files to try things with.
fn ffmpeg(args: &[&str], made: &Path) {
    let mut command = tools::command("ffmpeg").expect("FFmpeg");
    command
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(args)
        .arg(made);
    assert!(command.status().expect("it runs").success());
}

#[test]
#[ignore = "needs FFmpeg"]
fn a_list_of_other_files_is_no_video_whatever_it_is_called() {
    use_tools();
    let dir = Scratch::new();
    clip(&dir, "secret.mp4");
    let list = dir.put("list.mp4", "ffconcat version 1.0\nfile secret.mp4\n");
    let manifest = dir.put(
        "dash.mp4",
        "<?xml version=\"1.0\"?><MPD xmlns=\"urn:mpeg:dash:schema:mpd:2011\" type=\"static\" \
         mediaPresentationDuration=\"PT1S\" profiles=\"urn:mpeg:dash:profile:isoff-on-demand:2011\"><Period>\
         <AdaptationSet mimeType=\"video/mp4\"><Representation id=\"1\" bandwidth=\"1\"><BaseURL>secret.mp4</BaseURL>\
         </Representation></AdaptationSet></Period></MPD>",
    );
    let report = run(vec![list, manifest], Target::Mkv, Options::default());
    assert_eq!((report.made.len(), report.failed.len()), (0, 2), "{report:?}");
}

#[test]
#[ignore = "needs FFmpeg"]
fn videos_of_any_shape_sound_and_with_subtitles_are_converted() {
    use_tools();
    let dir = Scratch::new();
    let odd = dir.0.join("odd.mkv");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc=s=641x361:d=1:r=10",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=channel_layout=5.1(side):sample_rate=48000:d=1",
            "-c:v",
            "ffv1",
            "-c:a",
            "ac3",
            "-shortest",
        ],
        &odd,
    );
    for target in [Target::Mp4, Target::Hevc, Target::WebM, Target::Opus, Target::Gif] {
        made(&odd, target, Options::default());
    }
    let small = Options {
        most: Some(480),
        ..Options::default()
    };
    assert_eq!(
        media_tools::probe(&made(&odd, Target::Hevc, small))
            .expect("it is read")
            .height,
        360
    );
    let words = dir.put("words.srt", "1\n00:00:00,000 --> 00:00:01,000\nHello\n");
    let said = dir.0.join("said.mp4");
    let (odd, words) = (into_text(&odd), into_text(&words));
    ffmpeg(
        &[
            "-i", &odd, "-i", &words, "-map", "0", "-map", "1", "-c:a", "aac", "-c:s", "mov_text",
        ],
        &said,
    );
    made(&said, Target::Mkv, Options::default());
}

#[test]
#[ignore = "needs FFmpeg"]
fn a_song_keeps_its_title() {
    use_tools();
    let dir = Scratch::new();
    let song = dir.0.join("song.ogg");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "sine=d=1",
            "-metadata",
            "title=A tune",
            "-c:a",
            "libvorbis",
        ],
        &song,
    );
    let mp3 = made(&song, Target::Mp3, Options::default());
    for (from, target) in [(&song, Target::Flac), (&mp3, Target::M4a), (&song, Target::Opus)] {
        let bytes = fs::read(made(from, target, Options::default())).expect("it");
        assert!(bytes.windows(6).any(|part| part == b"A tune"), "{target:?}");
    }
}

#[test]
#[ignore = "needs pandoc"]
fn a_document_takes_in_nothing_but_the_pictures_beside_it() {
    use_tools();
    let around = Scratch::new();
    let secret = around.put("secret.txt", "TOPSECRET");
    around.put("secret.css", "/* TOPSECRET */");
    fs::create_dir(around.0.join("own")).expect("a folder");
    let whole = into_text(&secret).replace('\\', "/");
    let text = format!(
        "---\ncss: ../secret.css\nheader-includes: '<style>@import \"../secret.css\";</style>'\ncover-image: ../secret.txt\n---\n\n\
         ![a]({whole})\n\n![b](../secret.txt)\n\n![c](x.png){{data-src=\"{whole}\"}}\n\n\
         [d]{{data-src=\"{whole}\" poster=\"../secret.txt\"}}\n\n::: {{data-background-image=\"{whole}\"}}\ne\n:::\n\nThe end.\n"
    );
    let document = around.0.join("own").join("evil.md");
    fs::write(&document, text).expect("it is written");
    for target in [Target::Html, Target::Docx, Target::Epub, Target::Odt] {
        let bytes = fs::read(made(&document, target, Options::default())).expect("it");
        let (bytes, zipped) = (bytes.as_slice(), target != Target::Html);
        let has = |needle: &[u8]| bytes.windows(needle.len()).any(|part| part == needle);
        // As it is, in Base64 and in an address. In a ZIP a file is found by its checksum.
        assert!(!has(b"TOPSECRET") && !has(b"VE9QU0VDUkVU"), "{target:?}");
        for sum in [0x0747_B3E2_u32, 0x52E6_923F] {
            assert!(!zipped || !has(&sum.to_le_bytes()), "{target:?}");
        }
        assert!(!has(b"rId15.txt") && !has(b".txt"), "{target:?}");
    }
}

#[test]
#[ignore = "needs pandoc"]
fn everyday_markdown_is_read_as_it_is_meant() {
    use_tools();
    let dir = Scratch::new();
    let text = dir.put(
        "readme.md",
        "Needs:\n- one\n- two\n\nSee https://example.org/x for more.\n",
    );
    let page = fs::read_to_string(made(&text, Target::Html, Options::default())).expect("it");
    assert!(
        page.contains("<li>one</li>") && page.contains("href=\"https://example.org/x\""),
        "{page}"
    );
    assert!(page.contains("<title>readme</title>"), "{page}");
    let titled = dir.put("named.md", "---\ntitle: Its own name\n---\n\nText.\n");
    let page = fs::read_to_string(made(&titled, Target::Html, Options::default())).expect("it");
    assert!(page.contains("<title>Its own name</title>"), "{page}");
}

#[test]
#[ignore = "needs Edge"]
fn a_page_shows_its_pictures_and_no_other_files_and_runs_nothing() {
    use_tools();
    let around = Scratch::new();
    let red = image::RgbImage::from_pixel(300, 300, image::Rgb([200, 0, 0]));
    fs::create_dir(around.0.join("own")).expect("a folder");
    let own = around.0.join("own");
    DynamicImage::ImageRgb8(red.clone())
        .save(own.join("in.png"))
        .expect("it is written");
    DynamicImage::ImageRgb8(red)
        .save(around.0.join("out.png"))
        .expect("it is written");
    let outside = into_text(around.0.join("out.png")).replace('\\', "/");
    let count = |body: &str| {
        let page = own.join("page.html");
        fs::write(&page, format!("<meta charset=utf-8><p>The end.</p>{body}")).expect("it is written");
        let pdf = fs::read(made(&page, Target::Pdf, Options::default())).expect("it");
        fs::remove_file(own.join("page.pdf")).expect("it goes");
        pdf.windows(14).filter(|part| part == b"/Subtype /Imag").count()
    };
    assert_eq!(count("<img src=in.png>"), 1);
    assert_eq!(
        count(&format!(
            "<img alt='' src='file:///{outside}'><img alt='' src='../out.png'>"
        )),
        0
    );
    let script = "document.body.append(Object.assign(new Image(),{src:'in.png'}));while(true){}";
    assert_eq!(
        count(&format!(
            "<script>{script}</script><iframe src='file:///{outside}'></iframe>"
        )),
        0
    );
}
