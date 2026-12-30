//! What the app offers before the files.

use super::super::offers::{Offer, OfferEnter, OfferPicture, Offered, Offering};
use super::*;
use std::cell::Cell;

/// Offers programs by a part of their names, and the result of one sum, which takes a moment.
#[derive(Default)]
struct Fake {
    programs: RefCell<Vec<&'static str>>,
    shown: Cell<usize>,
    started: RefCell<Vec<(String, bool)>>,
}

fn program(name: &'static str) -> Offer {
    Offer {
        key: name.to_lowercase().into(),
        name: name.into(),
        about: "C:\\Programs".into(),
        kind: "Program".into(),
        picture: OfferPicture::Sign(IconName::AppWindow),
        enter: OfferEnter::Start,
        elevates: true,
        copy: Some("C:\\Programs\\a.exe".into()),
        file: Some("C:\\Programs\\a.exe".into()),
    }
}

impl Offering for Fake {
    fn shown(&self, _: &mut App) {
        self.shown.set(self.shown.get() + 1);
    }

    fn at_once(&self, typed: &str, _: &mut App) -> Vec<Offer> {
        let fits = |name: &&&str| name.to_lowercase().contains(typed);
        self.programs
            .borrow()
            .iter()
            .filter(fits)
            .map(|name| program(name))
            .collect()
    }

    fn worked_out(&self, typed: &str, cx: &mut App) -> Task<Option<Offer>> {
        let sum = typed.contains('+').then(|| Offer {
            name: format!("{typed} is 2").into(),
            enter: OfferEnter::Copy,
            elevates: false,
            copy: Some("2".into()),
            file: None,
            ..program("")
        });
        let timer = cx.background_executor().timer(Duration::from_millis(50));
        cx.background_spawn(async move {
            timer.await;
            sum
        })
    }

    fn start(&self, key: &str, elevated: bool, _: &mut App) {
        self.started.borrow_mut().push((key.into(), elevated));
    }
}

fn with_offers(cx: &mut TestAppContext, source: FakeSource) -> (Rig, Rc<Fake>) {
    let fake = Rc::new(Fake::default());
    fake.programs.replace(vec!["Report Writer", "Paint"]);
    let mut rig = rig(cx, false, source);
    set(&mut rig, &fake);
    (rig, fake)
}

fn set(rig: &mut Rig, fake: &Rc<Fake>) {
    let offered = Offered(fake.clone());
    rig.visual.update(|_, cx| cx.set_global(offered));
    rig.settle();
}

/// The highlighted row's name.
fn active(rig: &mut Rig) -> String {
    rig.view.read_with(&rig.visual, |quick, _| {
        let row = quick.active_row();
        match quick.offers.get(row) {
            Some(offer) => offer.name.to_string(),
            None => quick.entry_at(row).map(|entry| entry.name.clone()).unwrap_or_default(),
        }
    })
}

#[gpui_kit::test]
fn what_the_app_offers_is_there_with_the_key_and_before_the_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut rig, _) = with_offers(cx, FakeSource::new());
    assert_eq!(rig.rows(), [""; 0], "nothing is typed");
    rig.type_text("report");
    assert_eq!(rig.rows(), ["Report Writer"], "the search for files still waits");
    assert!(!rig.has("Searching…"));
    rig.wait(150);
    assert_eq!(
        rig.rows(),
        ["Report Writer", "report.pdf", "Reports", "annual report.docx"]
    );
    assert_eq!(
        rig.description("Report Writer").as_deref(),
        Some("Program: C:\\Programs")
    );
    assert_eq!(rig.role("Ctrl+Shift+Enter: as administrator"), Some(Role::Group));
    rig.press("down");
    assert_eq!(active(&mut rig), "report.pdf");
    assert_eq!(rig.role("Alt+Enter: show in Glint"), Some(Role::Group), "a file's keys");
    rig.press("enter");
    assert_eq!(
        rig.log.borrow().opened,
        [PathBuf::from(r"C:\Users\me\Documents\report.pdf")]
    );
}

#[gpui_kit::test]
fn a_program_starts_plainly_or_as_administrator_and_shows_its_file(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut rig, fake) = with_offers(cx, FakeSource::new());
    rig.search("paint");
    rig.press("enter");
    rig.press("ctrl-shift-enter");
    rig.visual.update(|window, cx| {
        window.render_frame(cx);
        window.click(("quick-search-row", 0_usize), cx);
    });
    rig.settle();
    let is = |elevated| ("paint".to_string(), elevated);
    assert_eq!(*fake.started.borrow(), [is(false), is(true), is(false)]);
    assert_eq!(
        rig.events(),
        [QuickSearchEvent::Hide, QuickSearchEvent::Hide, QuickSearchEvent::Hide]
    );
    rig.press("alt-enter");
    let shown = QuickSearchEvent::Reveal {
        path: "C:\\Programs\\a.exe".into(),
        dir: false,
    };
    assert_eq!(rig.events().last(), Some(&shown));
    rig.press("ctrl-c");
    assert_eq!(rig.clipboard().as_deref(), Some("C:\\Programs\\a.exe"));
    assert_eq!(rig.log.borrow().opened, [] as [PathBuf; 0]);
}

#[gpui_kit::test]
fn a_sum_comes_first_once_it_is_worked_out_and_enter_copies_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut rig, fake) = with_offers(cx, FakeSource::new());
    fake.programs.replace(vec!["1+1 Tutor"]);
    rig.search("1+1");
    assert_eq!(rig.rows(), ["1+1 is 2", "1+1 Tutor"]);
    // More to offer leaves it where it is.
    fake.programs.borrow_mut().push("1+1 Trainer");
    set(&mut rig, &fake);
    assert_eq!(rig.rows(), ["1+1 is 2", "1+1 Tutor", "1+1 Trainer"]);
    rig.press("ctrl-shift-enter");
    assert!(rig.events().is_empty(), "it is nothing to start");
    rig.press("enter");
    assert_eq!(rig.clipboard().as_deref(), Some("2"));
    assert_eq!(rig.events(), [QuickSearchEvent::Hide]);
    assert!(fake.started.borrow().is_empty());
    // With the next key the old result is gone, before the new one is there.
    rig.type_text(" t");
    assert_eq!(rig.rows(), ["1+1 Tutor", "1+1 Trainer"]);
    rig.wait(60);
    assert_eq!(rig.rows(), ["1+1 t is 2", "1+1 Tutor", "1+1 Trainer"]);
}

#[gpui_kit::test]
fn a_highlighted_file_stays_so_when_there_is_more_to_offer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut rig, fake) = with_offers(cx, FakeSource::new());
    rig.search("report");
    rig.press("down");
    rig.press("down");
    let file = active(&mut rig);
    assert_eq!(file, "Reports");
    fake.programs
        .replace(vec!["Report Writer", "Report Reader", "Reporter"]);
    set(&mut rig, &fake);
    assert_eq!(rig.rows().len(), 6);
    assert_eq!(active(&mut rig), file);
    fake.programs.replace(Vec::new());
    set(&mut rig, &fake);
    assert_eq!(active(&mut rig), file);
    // The first file too: what comes late isn't started in its place.
    rig.press("up");
    rig.press("up");
    assert_eq!(active(&mut rig), "report.pdf");
    fake.programs.replace(vec!["Report Writer"]);
    set(&mut rig, &fake);
    assert_eq!(active(&mut rig), "report.pdf");
    rig.press("enter");
    assert_eq!(fake.started.borrow().len(), 0);
}

#[gpui_kit::test]
fn what_is_offered_before_the_files_are_there_is_highlighted_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut rig, fake) = with_offers(cx, FakeSource::new());
    fake.programs.replace(Vec::new());
    rig.search("report");
    // Those of the last text are still listed.
    rig.type_text(".");
    fake.programs.replace(vec!["Report. Writer"]);
    set(&mut rig, &fake);
    rig.wait(150);
    assert_eq!(active(&mut rig), "Report. Writer");
}

#[gpui_kit::test]
fn a_highlighted_program_stays_so_when_others_come_or_a_sum_does(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut rig, fake) = with_offers(cx, FakeSource::new());
    fake.programs.replace(vec!["1+1 A", "1+1 B"]);
    rig.type_text("1+1");
    rig.press("down");
    assert_eq!(active(&mut rig), "1+1 B");
    rig.wait(60);
    assert_eq!(rig.rows(), ["1+1 is 2", "1+1 A", "1+1 B"]);
    assert_eq!(active(&mut rig), "1+1 B");
    fake.programs.replace(vec!["1+1 A", "1+1 New", "1+1 B"]);
    set(&mut rig, &fake);
    assert_eq!(active(&mut rig), "1+1 B");
    // Coming up again, the result stays while it is worked out again.
    for _ in 0..2 {
        rig.visual
            .update(|window, cx| rig.view.update(cx, |quick, cx| quick.shown(window, cx)));
        assert_eq!(rig.rows()[0], "1+1 is 2");
        rig.wait(60);
        assert_eq!((rig.rows().len(), active(&mut rig).as_str()), (4, "1+1 B"));
    }
}

#[gpui_kit::test]
fn a_program_among_the_files_runs_as_administrator_and_nothing_else_does(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut source = FakeSource::new();
    source.corpus.push(file("C:\\Tools\\setup.exe", 10));
    let (mut rig, _) = with_offers(cx, source);
    rig.search("notes");
    rig.press("ctrl-shift-enter");
    assert_eq!(rig.events(), []);
    rig.press("ctrl-a");
    rig.search("setup");
    assert_eq!(rig.role("Ctrl+Shift+Enter: as administrator"), Some(Role::Group));
    rig.press("ctrl-shift-enter");
    assert_eq!(rig.log.borrow().elevated, [PathBuf::from("C:\\Tools\\setup.exe")]);
    assert_eq!(
        (rig.log.borrow().opened.len(), rig.events()),
        (0, vec![QuickSearchEvent::Hide])
    );
}

#[gpui_kit::test]
fn over_a_file_dialog_only_files_are_found(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let source = FakeSource {
        dialog: true,
        ..FakeSource::new()
    };
    let (mut rig, fake) = with_offers(cx, source);
    fake.programs.replace(vec!["1+1 report"]);
    rig.search("report");
    assert_eq!(rig.rows().first().map(String::as_str), Some("report.pdf"));
    rig.press("ctrl-a");
    rig.search("1+1");
    assert_eq!((rig.value().as_str(), rig.rows()), ("1+1", Vec::new()));
}

#[gpui_kit::test]
fn the_app_hears_that_the_window_is_up(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut rig, fake) = with_offers(cx, FakeSource::new());
    assert_eq!(fake.shown.get(), 0);
    rig.visual
        .update(|window, cx| rig.view.update(cx, |quick, cx| quick.shown(window, cx)));
    assert_eq!(fake.shown.get(), 1);
}
