//! PDFs made in a real process of their own, which the example `pdf_worker` is here, and read by Windows.

#![expect(clippy::missing_panics_doc, reason = "tests panic when they fail")]

use fg_pdf::{Error, Level, Page, Source, Task, What, Work, look_with, make_with, plain_with};
use lopdf::{Document, Object, Stream, dictionary};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Data::Pdf::PdfDocument;
use windows::Storage::StorageFile;
use windows::core::HSTRING;
use zeroize::Zeroizing;

/// The worker, which is an example of this crate.
fn worker() -> PathBuf {
    let own = std::env::current_exe().expect("this program");
    let mut places = own.ancestors().map(|above| above.join(r"examples\pdf_worker.exe"));
    let exe = places.find(|place| place.exists());
    exe.expect("cargo builds the examples for the tests")
}

/// A new folder called `name`.
fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("fg-pdf-process-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a folder");
    folder
}

/// A PDF of so many pages, each a little wider than the one before.
fn paper(path: &Path, pages: i64) -> Source {
    let mut doc = Document::with_version("1.4");
    let root = doc.new_object_id();
    let kids: Vec<Object> = (0..pages)
        .map(|at| {
            let content = doc.add_object(Stream::new(dictionary! {}, b"0 0 100 100 re f".to_vec()));
            let size = vec![0.into(), 0.into(), (300 + at).into(), 400.into()];
            let page = dictionary! { "Type" => "Page", "Parent" => root, "Contents" => content, "MediaBox" => size };
            doc.add_object(page).into()
        })
        .collect();
    doc.objects.insert(
        root,
        dictionary! { "Type" => "Pages", "Count" => pages, "Kids" => kids }.into(),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
    doc.trailer.set("Root", catalog);
    doc.save(path).expect("a PDF");
    Source::new(path)
}

/// The widths of the pages in points, by Windows.
///
/// # Errors
///
/// When Windows doesn't open it.
fn widths(path: &Path) -> windows::core::Result<Vec<f32>> {
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
    let doc = PdfDocument::LoadFromFileAsync(&file)?.join()?;
    // Its unit is a 96th of an inch.
    (0..doc.PageCount()?)
        .map(|at| Ok((doc.GetPage(at)?.Size()?.Width * 0.75).round()))
        .collect()
}

fn done(sources: &[Source], work: Work, names: &[&str]) -> Vec<(String, String)> {
    let task = Task {
        sources: sources.to_vec(),
        work,
        names: names.iter().map(|&name| name.into()).collect(),
    };
    let report = make_with(&worker(), &[task], &AtomicBool::new(false), &|_| {}).expect("it has files");
    let made: Vec<_> = report
        .made
        .iter()
        .filter_map(|made| Path::new(made).file_name()?.to_str())
        .collect();
    if report.failed.is_empty() {
        assert_eq!(made, names);
    }
    report.failed
}

#[test]
fn windows_reads_what_was_made() {
    let folder = scratch("made");
    let sources = [paper(&folder.join("a.pdf"), 3), paper(&folder.join("b ü.pdf"), 1)];
    let before = std::fs::read(&sources[0].path).expect("it");
    assert_eq!(done(&sources, Work::Combine, &["all.pdf"]), []);
    assert_eq!(
        widths(&folder.join("all.pdf")).expect("a PDF"),
        [300., 301., 302., 300.]
    );

    let page = |at, turns| Page { at, turns };
    let parts = vec![vec![page(2, 0), page(0, 1)], vec![page(1, 0)]];
    assert_eq!(done(&sources[..1], Work::Pages(parts), &["a 1.pdf", "a 2.pdf"]), []);
    assert_eq!(widths(&folder.join("a 1.pdf")).expect("a PDF"), [302., 400.]);
    assert_eq!(widths(&folder.join("a 2.pdf")).expect("a PDF"), [301.]);
    assert_eq!(
        std::fs::read(&sources[0].path).expect("it"),
        before,
        "the file itself stays as it was"
    );

    let facts = look_with(&worker(), &sources[0], &AtomicBool::new(false)).expect("facts");
    assert_eq!((facts.pages, facts.is_locked, facts.is_signed), (3, false, false));
}

#[test]
fn a_password_is_set_and_taken_off_again() {
    let folder = scratch("password");
    let mut source = paper(&folder.join("a.pdf"), 2);
    let password = Zeroizing::new(format!("größer {}", std::process::id()));
    assert_eq!(
        done(
            std::slice::from_ref(&source),
            Work::Lock(password.clone()),
            &["locked.pdf"]
        ),
        []
    );
    let locked = folder.join("locked.pdf");
    // Windows itself reads no PDF with AES-256, not even with its password.
    assert!(widths(&locked).is_err());

    source.path = locked;
    let look = |source: &Source| look_with(&worker(), source, &AtomicBool::new(false));
    let what = |error: Error| error.what();
    assert_eq!(look(&source).map_err(what), Err(Some(What::Password { wrong: false })));
    assert_eq!(
        done(std::slice::from_ref(&source), Work::Unlock, &["open.pdf"]).len(),
        1
    );
    assert!(!folder.join("open.pdf").exists(), "nothing without the password");
    source.password = Some(password);
    // As the preview gets it, since Windows can't open it itself.
    std::fs::write(folder.join("seen.pdf"), plain_with(&worker(), &source).expect("it")).expect("a file");
    assert_eq!(widths(&folder.join("seen.pdf")).expect("a PDF"), [300., 301.]);
    assert!(look(&source).expect("facts").is_locked);
    assert_eq!(done(&[source], Work::Unlock, &["open.pdf"]), []);
    assert_eq!(widths(&folder.join("open.pdf")).expect("a PDF"), [300., 301.]);
}

#[test]
fn a_broken_file_and_a_stop_leave_nothing_behind() {
    let folder = scratch("broken");
    let broken = folder.join("broken.pdf");
    std::fs::write(&broken, b"%PDF-1.7\n1 0 obj\n<< /Type /Catalog").expect("a file");
    let failed = done(&[Source::new(&broken)], Work::Smaller(Level::Screen), &["small.pdf"]);
    assert_eq!(failed[0].1, "The PDF is damaged and can't be read");

    let source = paper(&folder.join("a.pdf"), 2);
    let stop = AtomicBool::new(false);
    stop.store(true, Ordering::SeqCst);
    assert!(matches!(look_with(&worker(), &source, &stop), Err(Error::Cancelled)));
    let mut left: Vec<_> = std::fs::read_dir(&folder)
        .expect("it")
        .map(|entry| entry.expect("one").file_name())
        .collect();
    left.sort();
    assert_eq!(left, ["a.pdf", "broken.pdf"]);
}

#[test]
fn a_file_that_a_program_has_for_a_moment_is_waited_for() {
    let folder = scratch("busy");
    let source = paper(&folder.join("a.pdf"), 2);
    // Nobody else may read it meanwhile.
    let alone = std::fs::OpenOptions::new().read(true).share_mode(0).open(&source.path);
    let alone = alone.expect("the file");
    let holder = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(500));
        drop(alone);
    });
    let facts = look_with(&worker(), &source, &AtomicBool::new(false)).expect("a PDF");
    assert_eq!(facts.pages, 2);
    holder.join().expect("it lets go");
    std::fs::remove_dir_all(folder).expect("it goes");
}
