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
        let own = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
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
