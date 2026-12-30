//! What quick search finds beside files, by a PC that is made up.

use super::*;
use crate::quick::finds::{self, NotStarted, Pc, What};
use fg_quick::bookmarks::{Bookmark, Source};
use fg_quick::started::Started;
use fg_views::choices::{self, Choices};
use glint_model::i18n::{Language, speaking};
use glint_views::components::quick_search::offers::{Offer, OfferEnter, Offered};
use glint_win::shell::{StartList, Startable};
use gpui_kit::RenderImage;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
struct FakePc {
    /// What was asked of it, in order.
    asked: Mutex<Vec<String>>,
    before: Mutex<Started>,
    kept: Mutex<Option<Started>>,
    /// Why nothing starts, if it doesn't.
    fails: Mutex<Option<NotStarted>>,
    /// Its browser is writing its file, which can't be read.
    is_writing: AtomicBool,
}

/// Where its one browser is.
fn browser() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("fg-finds-{}", std::process::id()))
}

impl Drop for FakePc {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(browser());
    }
}

impl FakePc {
    fn note(&self, what: impl Into<String>) {
        self.asked.lock().unwrap().push(what.into());
    }

    /// What was asked that begins with `start`.
    fn asked(&self, start: &str) -> Vec<String> {
        let asked = self.asked.lock().unwrap();
        asked.iter().filter(|one| one.starts_with(start)).cloned().collect()
    }
}

fn listed(id: &str, name: &str, target: Option<&str>) -> Startable {
    Startable {
        id: id.into(),
        name: name.into(),
        target: target.map(String::from),
        part: None,
        words: None,
    }
}

impl Pc for FakePc {
    fn list(&self, list: StartList) -> Vec<Startable> {
        self.note(format!("list {list:?}"));
        if list == StartList::Tasks {
            let task = |id: &str, name: &str| Startable {
                part: Some("Power Options".into()),
                words: Some("lid;close".into()),
                ..listed(id, name, None)
            };
            return vec![
                task("{1}", "Change what closing the lid does"),
                task("{2}", "bluetooth and devices"),
            ];
        }
        vec![
            listed("a", "Paint", Some("C:\\Windows\\mspaint.exe")),
            listed("b", "Paint", Some("C:\\Windows\\mspaint.exe")),
            listed("c", "Paint Shop", Some("C:\\Shop\\shop.exe")),
            listed("d", "Paint Help", Some("C:\\Shop\\help.chm")),
            listed("e", "Paint Web Site", Some("https://example.org/")),
            listed("Maker.PhotoPainter_1!App", "Fotos", None),
            listed("Other.Fox_1!App", "Fotofox", None),
            listed("Microsoft.Explorer", "Fotoplace", None),
        ]
    }

    fn elevates(&self, id: &str) -> bool {
        self.note(format!("elevates {id}"));
        id.starts_with("Maker")
    }

    fn icon(&self, id: &str) -> Option<Arc<RenderImage>> {
        self.note(format!("icon {id}"));
        None
    }

    fn sources(&self) -> Vec<Source> {
        self.note("sources");
        // One file, whatever is in it.
        let root = browser();
        let profile = root.join(r"Google\Chrome\User Data\Default");
        std::fs::create_dir_all(&profile).unwrap();
        if !profile.join("Bookmarks").exists() {
            std::fs::write(profile.join("Bookmarks"), "{}").unwrap();
        }
        fg_quick::bookmarks::sources(&root, &root)
    }

    fn bookmarks(&self, sources: &[Source]) -> (Vec<Bookmark>, Vec<Source>) {
        self.note("bookmarks");
        if self.is_writing.load(Ordering::Relaxed) {
            return (Vec::new(), Vec::new());
        }
        let one = Bookmark {
            name: "Paint colors".into(),
            address: "https://www.colors.example/paint?a=b".into(),
            browser: "Google Chrome",
        };
        (vec![one], sources.to_vec())
    }

    fn started(&self) -> Started {
        self.before.lock().unwrap().clone()
    }

    fn keep(&self, key: &str, now: i64) -> Option<Started> {
        // Another GFiles has written to it too.
        let mut started = self.before.lock().unwrap();
        started.add(key, now);
        *self.kept.lock().unwrap() = Some(started.clone());
        Some(started.clone())
    }

    fn start(&self, what: &What, elevated: bool) -> Result<(), NotStarted> {
        self.note(format!("start {what:?}, {elevated}"));
        self.fails.lock().unwrap().clone().map_or(Ok(()), Err)
    }
}

/// A window whose quick search asks `pc`, and has come up.
fn with(cx: &mut TestAppContext, pc: &Arc<FakePc>) -> VisualTestContext {
    let visual = open(cx, &disk(), "C:\\x");
    let pc = pc.clone();
    visual.update_app(|cx| finds::init_with(pc, cx));
    shown(&visual);
    visual
}

/// Quick search comes up.
fn shown(visual: &VisualTestContext) {
    visual.update_app(|cx| cx.global::<Offered>().0.clone().shown(cx));
    visual.run_until_parked();
}

fn found(visual: &VisualTestContext, typed: &str) -> Vec<Offer> {
    let offers = visual.update_app(|cx| cx.global::<Offered>().0.clone().at_once(typed, cx));
    visual.run_until_parked();
    offers
}

fn names(offers: &[Offer]) -> Vec<&str> {
    offers.iter().map(|offer| offer.name.as_ref()).collect()
}

fn start(visual: &VisualTestContext, key: &str, elevated: bool) {
    visual.update_app(|cx| cx.global::<Offered>().0.clone().start(key, elevated, cx));
    visual.run_until_parked();
}

fn choose(visual: &VisualTestContext, change: fn(&mut Choices)) {
    visual.update_app(|cx| choices::change(cx, change));
    visual.run_until_parked();
}

/// The app, from a test that has a window.
trait UpdateApp {
    fn update_app<R>(&self, update: impl FnOnce(&mut App) -> R) -> R;
}

impl UpdateApp for VisualTestContext {
    fn update_app<R>(&self, update: impl FnOnce(&mut App) -> R) -> R {
        TestAppContext::update(self, update)
    }
}

#[gpui_kit::test]
fn programs_come_before_settings_each_once_and_three_at_most(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let pc = Arc::new(FakePc::default());
    let visual = with(cx, &pc);
    let paint = found(&visual, "paint");
    assert_eq!(names(&paint), ["Paint", "Paint Help", "Paint Shop"]);
    let elevates: Vec<bool> = paint.iter().map(|offer| offer.elevates).collect();
    assert_eq!(elevates, [true, false, true], "a help file is no program");
    assert_eq!(paint[0].copy.as_deref(), Some("C:\\Windows\\mspaint.exe"));
    // By the name of its file, and by the one that its maker gives it.
    assert_eq!(names(&found(&visual, "mspaint")), ["Paint"]);
    assert_eq!(names(&found(&visual, "photo")), ["Fotos"]);
    // Of those without a file, only one of the Store is asked whether it can be run as administrator.
    let of_the_store = || {
        found(&visual, "foto")
            .into_iter()
            .map(|offer| (offer.name.to_string(), offer.elevates))
    };
    let _ = of_the_store();
    let is = |name: &str, elevates| (name.to_owned(), elevates);
    let all: Vec<_> = of_the_store().collect();
    assert_eq!(all, [is("Fotos", true), is("Fotofox", false), is("Fotoplace", false)]);
    assert_eq!(pc.asked("elevates").len(), 2);
    // A task that is called like a page is that page.
    assert_eq!(names(&found(&visual, "bluetooth")), ["Bluetooth and devices"]);
    let lid = found(&visual, "lid close");
    assert_eq!(
        (names(&lid), lid[0].about.as_ref()),
        (vec!["Change what closing the lid does"], "Power Options")
    );
    assert!(found(&visual, "ext:exe").is_empty());
    // Coming up again soon, it asks nothing again. Nor for an icon that there isn't.
    shown(&visual);
    found(&visual, "paint");
    assert_eq!(pc.asked("list").len(), 2);
    assert_eq!(pc.asked("icon a").len(), 1);
    // In another language it does, as Windows' settings are called otherwise there, and once however often it comes up.
    speaking(Language::De, || {
        visual.update_app(|cx| {
            let offered = cx.global::<Offered>().0.clone();
            offered.shown(cx);
            offered.shown(cx);
        });
        visual.run_until_parked();
        assert_eq!(
            names(&found(&visual, "bluetooth")),
            ["Bluetooth und Geräte", "bluetooth and devices"]
        );
    });
    assert_eq!(pc.asked("list").len(), 4);
}

#[gpui_kit::test]
fn what_is_started_often_comes_first_and_is_kept(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let pc = Arc::new(FakePc::default());
    pc.before
        .lock()
        .unwrap()
        .add("program:d", glint_model::format::now_ms());
    let visual = with(cx, &pc);
    // One with the very name stays the first.
    assert_eq!(names(&found(&visual, "pain")), ["Paint Help", "Paint", "Paint Shop"]);
    assert_eq!(names(&found(&visual, "paint")), ["Paint", "Paint Help", "Paint Shop"]);
    for _ in 0..3 {
        start(&visual, "program:c", false);
    }
    start(&visual, "program:Maker.PhotoPainter_1!App", true);
    assert_eq!(names(&found(&visual, "pain")), ["Paint Shop", "Paint Help", "Fotos"]);
    // What another GFiles started counts from the next start on.
    let now = glint_model::format::now_ms();
    for _ in 0..9 {
        pc.before.lock().unwrap().add("program:a", now);
    }
    start(&visual, "program:c", false);
    assert_eq!(names(&found(&visual, "pain"))[0], "Paint");
    let elevated = r#"start Listed(Programs, "Maker.PhotoPainter_1!App"), true"#;
    assert_eq!(pc.asked("start")[3], elevated);
    let kept = pc.kept.lock().unwrap().clone().expect("it is kept");
    let now = glint_model::format::now_ms();
    assert!(kept.use_of("program:c", now) > kept.use_of("program:d", now));
}

#[gpui_kit::test]
fn bookmarks_are_read_only_once_someone_wants_them_and_not_written_down(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let pc = Arc::new(FakePc::default());
    let visual = with(cx, &pc);
    assert!(found(&visual, "colors").iter().all(|offer| offer.kind != "Bookmark"));
    assert!(pc.asked("sources").is_empty(), "no browser's files are looked for");
    choose(&visual, |choices| choices.quick_bookmarks = true);
    shown(&visual);
    let all = found(&visual, "colors.example");
    assert_eq!(names(&all), ["Paint colors"]);
    assert_eq!(all[0].about, "colors.example · Google Chrome");
    shown(&visual);
    assert_eq!(pc.asked("bookmarks").len(), 1, "the files are the same");
    start(&visual, &all[0].key, false);
    let opened = r#"start Web("https://www.colors.example/paint?a=b"), false"#;
    assert_eq!(pc.asked("start"), [opened]);
    assert_eq!(*pc.kept.lock().unwrap(), None);
    // Whatever a bookmark says, only an address of the web is opened.
    for key in [
        "web:javascript:alert(1)",
        "web:file:///C:/a.exe",
        "web:C:\\a.exe",
        "web:",
    ] {
        start(&visual, key, false);
    }
    assert_eq!(pc.asked("start").len(), 1);
    choose(&visual, |choices| choices.quick_bookmarks = false);
    assert!(found(&visual, "colors.example").is_empty());
    // They were let go of: switched on again, they are there only once they were read.
    choose(&visual, |choices| choices.quick_bookmarks = true);
    assert!(found(&visual, "colors.example").is_empty());
    // Switched off while they are read, they aren't there either.
    visual.update_app(|cx| {
        cx.global::<Offered>().0.clone().shown(cx);
        choices::change(cx, |choices| choices.quick_bookmarks = false);
    });
    visual.run_until_parked();
    choose(&visual, |choices| choices.quick_bookmarks = true);
    assert!(found(&visual, "colors.example").is_empty());
}

#[gpui_kit::test]
fn bookmarks_that_couldnt_be_read_are_read_the_next_time(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let pc = Arc::new(FakePc::default());
    pc.is_writing.store(true, Ordering::Relaxed);
    let visual = with(cx, &pc);
    choose(&visual, |choices| choices.quick_bookmarks = true);
    shown(&visual);
    assert!(found(&visual, "colors.example").is_empty());
    pc.is_writing.store(false, Ordering::Relaxed);
    shown(&visual);
    assert_eq!(found(&visual, "colors.example").len(), 1);
}

#[gpui_kit::test]
fn each_group_can_be_switched_off(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let pc = Arc::new(FakePc::default());
    let visual = with(cx, &pc);
    let sum = |visual: &VisualTestContext| {
        let working = visual.update_app(|cx| cx.global::<Offered>().0.clone().worked_out("12*4", cx));
        visual.foreground_executor().block_test(working)
    };
    let worked_out = sum(&visual).expect("a result");
    assert_eq!((worked_out.name.as_ref(), worked_out.enter), ("= 48", OfferEnter::Copy));
    assert_eq!(worked_out.copy.as_deref(), Some("48"));
    // Numbers are written here as in the rest of the app.
    let half = glint_model::format::decimal(0.5, 1);
    let visual_sum = |typed: String| {
        let working = visual.update_app(|cx| cx.global::<Offered>().0.clone().worked_out(&typed, cx));
        visual.foreground_executor().block_test(working)
    };
    let halved = visual_sum("1/2".into()).expect("a result");
    assert_eq!(halved.copy.as_deref(), Some(half.as_str()));
    choose(&visual, |choices| choices.quick_sums = false);
    assert!(sum(&visual).is_none());
    choose(&visual, |choices| choices.quick_programs = false);
    assert!(found(&visual, "paint").is_empty());
    assert_eq!(found(&visual, "bluetooth").len(), 1);
    choose(&visual, |choices| choices.quick_settings = false);
    assert!(found(&visual, "bluetooth").is_empty());
}

#[gpui_kit::test]
fn what_doesnt_start_says_why_unless_it_was_declined(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for (fails, notices) in [(NotStarted::Failed("it is gone".into()), 1), (NotStarted::Declined, 0)] {
        let pc = Arc::new(FakePc::default());
        *pc.fails.lock().unwrap() = Some(fails);
        let mut visual = with(cx, &pc);
        start(&visual, "program:a", false);
        assert_eq!(testing::notices(&mut visual), notices);
        visual.update(|window, _| window.remove_window());
    }
}

#[test]
fn a_declined_approval_is_told_from_a_failure() {
    let of = |code: u32| NotStarted::of(code.cast_signed(), "why".into());
    assert_eq!(of(0x8007_04C7), NotStarted::Declined);
    assert_eq!(of(0x8007_0002), NotStarted::Failed("why".into()));
}
