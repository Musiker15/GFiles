//! When a PDF has its file open: only while there is something to draw, and not while core works on it.

use super::super::worker::IDLE;
use super::*;
use async_channel::Receiver;
use glint_core::host::previews;
use glint_model::paths::into_text;
use std::time::Instant;

/// Has page `page` drawn, and gives it once it is.
fn drawn(session: &Session, replies: &Receiver<Reply>, page: usize) -> Arc<RenderImage> {
    session.want(vec![small(page)]);
    loop {
        match replies.recv_blocking().expect("the thread runs") {
            Reply::Page { want, image } if want.page == page => return image.expect("the page is drawn"),
            Reply::Failed(error) => panic!("{error:?}"),
            _ => {}
        }
    }
}

fn small(page: usize) -> Want {
    Want {
        page,
        width: 200,
        height: 100,
    }
}

/// Waits until `done` is true.
fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let since = Instant::now();
    while !done() {
        assert!(since.elapsed() < Duration::from_secs(30), "{what}");
        std::thread::sleep(IDLE / 10);
    }
}

/// Windows neither recycled a PDF nor let it be written anew for as long as it was previewed (#161).
#[test]
fn the_file_of_a_pdf_is_free_for_glint_at_once_and_for_others_when_nothing_is_drawn() {
    let dir = Scratch::new("pdf-let-go");
    let path = dir.join("تقرير.pdf");
    let pdf = written_pdf(3, 200, 100);
    std::fs::write(&path, &pdf).expect("a temp file");
    let (session, replies) = Session::start(Arc::new(WindowsPdf), path.clone(), None);
    drawn(&session, &replies, 0);

    // In a folder that Glint works on.
    let freed = previews::release(&[dir.to_string_lossy().into_owned()]);
    std::fs::write(&path, "another").expect("the PDF let go of the file");
    std::fs::write(&path, &pdf).expect("the PDF let go of the file");
    session.want(vec![small(1)]);
    std::thread::sleep(IDLE * 2);
    let mut heard = std::iter::from_fn(|| replies.try_recv().ok());
    let is_read = heard.any(|reply| matches!(reply, Reply::Page { .. }));
    assert!(!is_read, "the page waits until Glint is done");
    std::fs::write(&path, &pdf).expect("the PDF let go of the file");
    drop(freed);
    let page = drawn(&session, &replies, 1);
    let middle = (50 * 200 + 100) * 4;
    let bytes = page.as_bytes(0).expect("pixels");
    assert_eq!(bytes[middle..middle + 4], [255, 0, 0, 255], "blue in the middle");

    wait_until("the PDF lets go of the file", || std::fs::write(&path, &pdf).is_ok());
    drawn(&session, &replies, 2);
}

/// Core works on a file only once nothing reads it, though the page being drawn takes long or its view is gone.
#[test]
fn core_waits_for_the_page_that_is_drawn() {
    for is_left in [false, true] {
        let fake = Fake::letter(2);
        let path = PathBuf::from(format!("C:\\docs\\drawn-{is_left}.pdf"));
        let (session, replies) = Session::start(Arc::new(fake.clone()), path.clone(), None);
        drawn(&session, &replies, 0);
        wait_until("the PDF lets go of the file", || !fake.has_file());
        let gate = lock(&fake.screen);
        session.want(vec![small(1)]);
        wait_until("the page is begun", || fake.has_file());
        let session = (!is_left).then_some(session);
        let asked = std::thread::spawn(move || previews::release(&[into_text(path)]));
        std::thread::sleep(IDLE);
        assert!(!asked.is_finished(), "the page is still being drawn");
        assert!(fake.has_file());
        drop(gate);
        let freed = asked.join().expect("no panic");
        assert!(!fake.has_file());
        drop((freed, session));
    }
}

/// One that only another reader opens is read from a copy in memory: that holds no file, and takes long to make.
#[test]
fn a_pdf_that_windows_cant_open_holds_no_file_and_is_read_once() {
    const NAME: &str = "only-otherwise.pdf";
    read_otherwise(|path, password| {
        assert_eq!(password, None);
        if path.ends_with(NAME) {
            Ok(written_pdf(2, 200, 100))
        } else {
            Err(OpenError::Damaged)
        }
    });
    let dir = Scratch::new("pdf-otherwise");
    let path = dir.join(NAME);
    std::fs::write(&path, "%PDF-1.7 and nothing Windows knows").expect("a temp file");
    let mut document = WindowsPdf.open(&path, None).expect("the other reader opens it");
    std::fs::remove_file(&path).expect("nothing holds it");
    document.let_go();
    assert_eq!(document.page_count(), 2);
    assert!(document.render(1, 200, 100).is_ok(), "the copy is still there");
}

#[test]
fn a_pdf_is_away_until_it_can_be_opened_again() {
    let dir = Scratch::new("pdf-away");
    let path = dir.join("a.pdf");
    std::fs::write(&path, written_pdf(3, 200, 100)).expect("a temp file");
    let mut document = WindowsPdf.open(&path, None).expect("a PDF");
    document.let_go();
    std::fs::rename(&path, dir.join("away.pdf")).expect("nothing holds it");
    assert!(document.page_size(1).is_none() && document.is_away());
    std::fs::rename(dir.join("away.pdf"), &path).expect("nothing holds it");
    assert!(document.page_size(1).is_some() && !document.is_away());
    assert!(
        document.page_size(9).is_none() && !document.is_away(),
        "it has no such page"
    );
}

/// A PDF on a share: whether it is away, and how often it was asked for a size meanwhile.
#[derive(Clone, Default)]
struct OnShare(Arc<Mutex<(bool, usize)>>);

impl PdfEngine for OnShare {
    fn open(&self, _: &Path, _: Option<Secret>) -> Result<Box<dyn Document>, OpenError> {
        Ok(Box::new(self.clone()))
    }
}

impl Document for OnShare {
    fn page_count(&self) -> usize {
        3
    }

    fn page_size(&mut self, page: usize) -> Option<PageSize> {
        let mut share = lock(&self.0);
        let [width, height] = if page == 0 { [200., 100.] } else { [100., 300.] };
        if page > 0 && share.0 {
            share.1 += 1;
            return None;
        }
        Some(PageSize { width, height })
    }

    fn render(&mut self, _: usize, width: u32, height: u32) -> Result<Bitmap, PageError> {
        if self.is_away() {
            return Err(PageError::Size);
        }
        let bgra = vec![255; (width * height * 4) as usize];
        Ok(Bitmap { width, height, bgra })
    }

    fn let_go(&mut self) {}

    fn is_away(&self) -> bool {
        lock(&self.0).0
    }
}

/// Each of a thousand sizes would wait for the share, and the pages would be laid out as large as the first for good.
#[test]
fn the_sizes_of_a_pdf_that_is_away_are_read_once_it_is_back() {
    let share = OnShare::default();
    lock(&share.0).0 = true;
    let (session, replies) = Session::start(Arc::new(share.clone()), PathBuf::from("a.pdf"), None);
    assert!(matches!(replies.recv_blocking(), Ok(Reply::Opened { pages: 3, .. })));
    session.want(vec![small(0)]);
    assert!(matches!(replies.recv_blocking(), Ok(Reply::Page { image: Err(_), .. })));
    std::thread::sleep(Duration::from_millis(50));
    assert!(lock(&share.0).1 <= 1, "it isn't asked again and again");
    lock(&share.0).0 = false;
    drawn(&session, &replies, 0);
    let Ok(Reply::Sizes { from: 1, sizes }) = replies.recv_blocking() else {
        panic!("the sizes come now");
    };
    assert_eq!(sizes.iter().map(|size| size.height).collect::<Vec<_>>(), [300., 300.]);
}
