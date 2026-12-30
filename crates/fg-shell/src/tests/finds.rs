//! What quick search finds beside files, by a PC that is made up.

use super::*;
use crate::quick::finds::{self, NotStarted, Pc, What};
use fg_quick::bookmarks::{Bookmark, Source};
use fg_quick::started::Started;
use fg_views::choices::{self, Choices};
use glint_views::components::quick_search::offers::{Offer, OfferEnter, Offered};
use glint_win::shell::{StartList, Startable};
use gpui_kit::RenderImage;

#[derive(Default)]
struct FakePc {
    /// What was asked of it, in order.
    asked: Mutex<Vec<String>>,
    before: Mutex<Started>,
    kept: Mutex<Option<Started>>,
    /// Why nothing starts, if it doesn't.
    fails: Mutex<Option<NotStarted>>,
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
        ]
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

    fn bookmarks(&self, _: &[Source]) -> Vec<Bookmark> {
        self.note("bookmarks");
        vec![Bookmark {
            name: "Paint colors".into(),
            address: "https://www.colors.example/paint?a=b".into(),
            browser: "Google Chrome",
        }]
    }

    fn started(&self) -> Started {
        self.before.lock().unwrap().clone()
    }

    fn keep(&self, started: &Started) {
        *self.kept.lock().unwrap() = Some(started.clone());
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
    let last = r#"start Listed(Programs, "Maker.PhotoPainter_1!App"), true"#;
    assert_eq!(pc.asked("start").last().map(String::as_str), Some(last));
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
    choose(&visual, |choices| choices.quick_bookmarks = false);
    assert!(found(&visual, "colors.example").is_empty());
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
