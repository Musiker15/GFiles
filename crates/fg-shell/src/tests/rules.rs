//! Rules for a folder: the dialog with its form and its preview, and those that run by themselves. The files are real, as
//! `fg-rules` looks at the disk, and what becomes of them is done on the made up one that the window shows.

use super::*;
use crate::rules::{self, Does, LOOKS, Page, Range, open as open_rules};
use fg_rules::{Action, Conditions, Folder, Rule, Saved};
use glint_explorer::explorer::UndoWhat;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

struct Rig {
    root: PathBuf,
    disk: FakeDisk,
    visual: VisualTestContext,
}

impl Drop for Rig {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).ok();
    }
}

impl Rig {
    /// A window at a folder `Down` with these files.
    fn new(cx: &mut TestAppContext, name: &str, names: &[&str]) -> Self {
        cx.executor().allow_parking();
        let root = std::env::temp_dir().join(format!("fg-shell-rules-{}-{name}", std::process::id()));
        fs::remove_dir_all(&root).ok();
        for folder in ["Down", "Docs", "data"] {
            fs::create_dir_all(root.join(folder)).expect("a folder");
        }
        let disk = FakeDisk::new();
        let text = |path: &PathBuf| path.to_str().expect("text").to_string();
        let (at, down) = (text(&root), text(&root.join("Down")));
        disk.folder(&at, vec![folder(&at, "Down"), folder(&at, "Docs")]);
        disk.folder(&text(&root.join("Docs")), Vec::new());
        disk.folder(&down, names.iter().map(|name| file(&down, name, 1, 0)).collect());
        for name in names {
            fs::write(root.join("Down").join(name), "x").expect("a file");
        }
        let mut visual = open(cx, &disk, &down);
        visual.update(|_, cx| rules::begin(root.join("data"), cx));
        Self { root, disk, visual }
    }

    fn down(&self) -> PathBuf {
        self.root.join("Down")
    }

    /// Whether `Folder\name` is on the made up disk.
    fn has(&self, name: &str) -> bool {
        self.disk.exists(self.root.join(name).to_str().expect("text"))
    }

    fn save(&mut self, rules: Vec<Rule>, by_itself: bool) {
        let mut saved = Saved::default();
        saved.set(Folder {
            folder: self.down(),
            rules,
            subfolders: false,
            by_itself,
        });
        let place = self.root.join("data");
        saved.save(&place).expect("they are kept");
        self.visual.update(|_, cx| rules::begin(place, cx));
    }

    fn kept(&self) -> Folder {
        Saved::load(&self.root.join("data"))
            .expect("they are read")
            .of(&self.down())
    }

    fn dialog(&mut self) -> Entity<rules::RulesDialog> {
        let down = self.down();
        self.visual.update(|window, cx| open_rules(down, window, cx));
        self.visual.run_until_parked();
        frame(&mut self.visual);
        self.visual
            .update(|_, cx| rules::shown(cx))
            .expect("the dialog is open")
    }

    /// Lets the rules look `times` times, `LOOKS` apart.
    fn rounds(&mut self, times: usize) {
        for _ in 0..times {
            self.visual.executor().advance_clock(LOOKS);
            let round = self
                .visual
                .update(|_, cx| cx.spawn(async move |cx| rules::round(cx).await));
            self.visual.foreground_executor().block_test(round);
            frame(&mut self.visual);
        }
    }

    /// Waits for `done`, which other threads work on.
    fn until(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        let begin = std::time::Instant::now();
        while !done(self) {
            assert!(begin.elapsed() < Duration::from_secs(20), "{what}");
            frame(&mut self.visual);
        }
    }

    fn undo(&mut self) {
        let undo = self
            .visual
            .update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| e.undo(None, cx)));
        self.visual.foreground_executor().block_test(undo);
        frame(&mut self.visual);
    }

    fn next_undo(&mut self) -> Option<UndoWhat> {
        self.visual.update(|_, cx| {
            let explorer = explorer::explorer(cx).read(cx);
            explorer.next_undo().map(|(_, what)| what.clone())
        })
    }
}

fn rule(name: &str, then: Action) -> Rule {
    Rule {
        conditions: Conditions {
            name: name.into(),
            ..Conditions::default()
        },
        then,
    }
}

#[gpui_kit::test]
fn a_rule_is_typed_kept_and_changed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "typed", &["a.pdf"]);
    let dialog = rig.dialog();
    assert!(
        !testing::has_id(&mut rig.visual, "fg-rules-by-itself"),
        "there is none yet"
    );
    testing::click(&mut rig.visual, "fg-rules-add");
    let (name, extensions, days) = rig.visual.update(|_, cx| match &dialog.read(cx).page {
        Page::Form(form) => (form.name.clone(), form.extensions.clone(), form.days.clone()),
        _ => panic!("the form is open"),
    });
    assert!(testing::has_id(&mut rig.visual, "fg-rule-wrong"), "it is for no file");
    testing::type_into(&mut rig.visual, &extensions, ".pdf, docx");
    let docs = rig.root.join("Docs");
    let windows = std::env::var_os("SystemRoot").map(PathBuf::from).expect("Windows");
    dialog.update(&mut rig.visual, |dialog, cx| {
        dialog.with_form(cx, |form| form.age = Range::Above);
        dialog.choose(windows, Some(fg_rules::Refused::System), cx);
    });
    frame(&mut rig.visual);
    assert!(
        testing::has_id(&mut rig.visual, "fg-rule-wrong"),
        "nothing goes to Windows' folder"
    );
    dialog.update(&mut rig.visual, |dialog, cx| dialog.choose(docs.clone(), None, cx));
    testing::type_into(&mut rig.visual, &days, "x");
    assert!(testing::has_id(&mut rig.visual, "fg-rule-wrong"), "that is no number");
    testing::type_into(&mut rig.visual, &days, "7");
    assert!(!testing::has_id(&mut rig.visual, "fg-rule-wrong"));
    testing::type_into(&mut rig.visual, &name, "in*");
    testing::click(&mut rig.visual, "fg-rule-take");
    let kept = rig.kept();
    let asked = Conditions {
        name: "in*".into(),
        extensions: vec!["pdf".into(), "docx".into()],
        age: Some(fg_rules::Age::Above(7)),
        ..Conditions::default()
    };
    assert_eq!(
        kept.rules,
        [Rule {
            conditions: asked.clone(),
            then: Action::Move(docs)
        }]
    );
    assert!(!kept.by_itself && !kept.subfolders);
    testing::click(&mut rig.visual, "fg-rules-by-itself");
    assert!(rig.kept().by_itself);

    // Changed, it stays the same rule.
    dialog.update_in(&mut rig.visual, |dialog, window, cx| {
        dialog.edit(Some(0), window, cx);
        dialog.with_form(cx, |form| form.does = Does::Recycle);
    });
    frame(&mut rig.visual);
    testing::click(&mut rig.visual, "fg-rule-take");
    assert_eq!(
        rig.kept().rules,
        [Rule {
            conditions: asked,
            then: Action::Recycle
        }]
    );
    testing::click(&mut rig.visual, ("fg-rule-remove", 0usize));
    assert_eq!(rig.kept().rules, []);
    let on = rig.visual.update(|_, cx| dialog.read(cx).folder.by_itself);
    assert!(!on, "a rule made later doesn't run unasked");
}

#[gpui_kit::test]
fn the_preview_does_nothing_until_it_is_told_and_leaves_out_what_is_unticked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "preview", &["a.pdf", "b.pdf", "c.txt", "d.zip", "e.jpg"]);
    let docs = rig.root.join("Docs");
    rig.save(
        vec![
            rule("*.pdf", Action::Move(docs)),
            rule("*.txt", Action::Rename("Note {n}".into())),
            rule("*.zip", Action::Recycle),
        ],
        false,
    );
    let dialog = rig.dialog();
    dialog.update(&mut rig.visual, rules::RulesDialog::look);
    let begin = std::time::Instant::now();
    while rig.visual.update(|_, cx| dialog.read(cx).wanted().is_empty()) {
        assert!(begin.elapsed() < Duration::from_secs(20), "the preview comes");
        rig.visual.run_until_parked();
    }
    frame(&mut rig.visual);
    assert_eq!(rig.visual.update(|_, cx| dialog.read(cx).wanted().len()), 4);
    assert!(rig.has(r"Down\a.pdf") && rig.has(r"Down\d.zip"), "nothing has happened");
    // The second is b.pdf.
    dialog.update(&mut rig.visual, |dialog, cx| dialog.tick(1, false, cx));
    dialog.update_in(&mut rig.visual, rules::RulesDialog::go);
    let begin = std::time::Instant::now();
    while rig.next_undo().is_none() {
        assert!(begin.elapsed() < Duration::from_secs(20), "it is done");
        frame(&mut rig.visual);
    }
    assert_eq!(rig.next_undo(), Some(UndoWhat::Rules(3)));
    assert!(rig.has(r"Docs\a.pdf") && rig.has(r"Down\b.pdf") && rig.has(r"Down\Note 1.txt"));
    assert!(!rig.has(r"Down\d.zip") && rig.has(r"Down\e.jpg"));
    rig.undo();
    for name in ["a.pdf", "b.pdf", "c.txt", "d.zip", "e.jpg"] {
        assert!(rig.has(&format!(r"Down\{name}")), "{name} is back");
    }
}

#[gpui_kit::test]
fn rules_run_by_themselves_once_a_file_is_at_rest_and_never_undo_an_undo(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "itself", &["a.pdf", "b.pdf"]);
    let docs = rig.root.join("Docs");
    let to_docs = vec![rule("*.pdf", Action::Move(docs))];
    rig.save(to_docs.clone(), false);
    rig.rounds(4);
    assert!(rig.has(r"Down\a.pdf"), "nobody has switched it on");
    rig.save(to_docs, true);
    let held = fs::File::open(rig.down().join("b.pdf")).expect("it opens");
    rig.rounds(2);
    assert!(rig.has(r"Down\a.pdf"), "20 seconds aren't enough");
    rig.rounds(1);
    assert!(rig.has(r"Docs\a.pdf"), "it is at rest");
    assert!(rig.has(r"Down\b.pdf"), "a program has it open");
    assert_eq!(rig.next_undo(), Some(UndoWhat::Rules(1)));
    drop(held);
    // Only the made up disk moved it: as the real one has it still, it is as if someone had put it back.
    rig.undo();
    // Also after the next start.
    let place = rig.root.join("data");
    rig.visual.update(|_, cx| rules::begin(place, cx));
    rig.rounds(3);
    assert!(rig.has(r"Down\a.pdf"), "what someone took back stays");
    assert!(rig.has(r"Docs\b.pdf"), "the other one is free now");

    // While someone is at the rules, none runs.
    fs::write(rig.down().join("c.pdf"), "x").expect("a file");
    let down = rig.down().to_str().expect("text").to_string();
    rig.disk.folder(&down, vec![file(&down, "c.pdf", 1, 0)]);
    let dialog = rig.dialog();
    rig.rounds(4);
    assert!(rig.has(r"Down\c.pdf"));
    drop(dialog);
    rig.visual.update(WindowExt::close_dialog);
    frame(&mut rig.visual);
    rig.rounds(3);
    assert!(rig.has(r"Docs\c.pdf"));
}

#[gpui_kit::test]
fn a_folder_that_can_have_none_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "refused", &[]);
    let windows = std::env::var_os("SystemRoot").map(PathBuf::from).expect("Windows");
    rig.visual.update(|window, cx| open_rules(windows, window, cx));
    rig.visual.run_until_parked();
    frame(&mut rig.visual);
    assert!(rig.visual.update(|_, cx| rules::shown(cx)).is_none());
    // Rules that can't be read aren't written over.
    let place = rig.root.join("data");
    fs::write(place.join("rules.json"), "no").expect("a file");
    rig.visual.update(|_, cx| rules::begin(place.clone(), cx));
    let down = rig.down();
    rig.visual.update(|window, cx| open_rules(down, window, cx));
    rig.visual.run_until_parked();
    assert!(rig.visual.update(|_, cx| rules::shown(cx)).is_none());
    assert_eq!(fs::read(place.join("rules.json")).expect("it is there"), b"no");
}

/// What someone took back or left out in the preview is theirs, also where the rules run by themselves.
#[gpui_kit::test]
fn what_someone_decided_in_the_preview_holds_for_rules_that_run_by_themselves(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "decided", &["a.pdf", "b.pdf"]);
    let docs = rig.root.join("Docs");
    rig.save(vec![rule("*.pdf", Action::Move(docs))], true);
    let dialog = rig.dialog();
    dialog.update(&mut rig.visual, rules::RulesDialog::look);
    rig.until("the preview comes", |rig| {
        rig.visual.update(|_, cx| dialog.read(cx).wanted().len()) == 2
    });
    dialog.update(&mut rig.visual, |dialog, cx| dialog.tick(1, false, cx));
    let place = rig.root.join("data");
    dialog.update_in(&mut rig.visual, rules::RulesDialog::go);
    drop(dialog);
    rig.visual.update(|_, _| {});
    // The window is gone, the work isn't.
    assert!(
        fg_rules::AtThem::is_any(&place),
        "none runs by itself before it is done"
    );
    rig.until("the rules may run again", |_| !fg_rules::AtThem::is_any(&place));
    assert!(rig.next_undo().is_some(), "all is done by then");
    let known = fs::read_to_string(place.join("rules-done.json")).expect("it is remembered");
    assert!(known.contains("a.pdf") && known.contains("b.pdf"), "{known}");
    assert!(rig.has(r"Docs\a.pdf") && rig.has(r"Down\b.pdf"));
    rig.undo();
    rig.rounds(4);
    assert!(rig.has(r"Down\a.pdf"), "it was taken back");
    assert!(rig.has(r"Down\b.pdf"), "it was unticked");
}

/// Every window is a process of its own, with one file of rules for all.
#[gpui_kit::test]
fn what_another_window_changed_holds_here(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "another", &["a.pdf"]);
    let (docs, place) = (rig.root.join("Docs"), rig.root.join("data"));
    rig.save(vec![rule("*.pdf", Action::Move(docs))], true);
    rig.rounds(2);
    let own = rig.kept();
    let off = Folder {
        by_itself: false,
        ..own.clone()
    };
    Saved::change(&place, &own, off).expect("it is kept");
    rig.rounds(3);
    assert!(rig.has(r"Down\a.pdf"), "it was switched off elsewhere");
    // What is changed here leaves the rules of another folder alone.
    rig.dialog();
    let other = Folder {
        folder: rig.root.join("Docs"),
        ..own
    };
    let none = Folder {
        folder: other.folder.clone(),
        ..Folder::default()
    };
    Saved::change(&place, &none, other.clone()).expect("it is kept");
    testing::click(&mut rig.visual, "fg-rules-by-itself");
    assert!(rig.kept().by_itself);
    // The same folder in two windows: the later one shows what the first did instead of writing over it.
    let now = rig.kept();
    let recycles = Folder {
        rules: vec![rule("*.tmp", Action::Recycle)],
        ..now.clone()
    };
    Saved::change(&place, &now, recycles.clone()).expect("it is kept");
    testing::click(&mut rig.visual, "fg-rules-by-itself");
    assert_eq!(rig.kept(), recycles);
    let shown = rig.visual.update(|_, cx| rules::shown(cx)).expect("it is open");
    assert_eq!(rig.visual.update(|_, cx| shown.read(cx).folder.clone()), recycles);
    drop(shown);
    Saved::change(&place, &recycles, now).expect("it is kept");
    assert_eq!(Saved::load(&place).expect("they are read").of(&other.folder), other);
    // While that window has the rules open, none runs here either.
    rig.visual.update(WindowExt::close_dialog);
    frame(&mut rig.visual);
    let elsewhere = fg_rules::AtThem::begin(&place).expect("it begins");
    rig.rounds(4);
    assert!(rig.has(r"Down\a.pdf"));
    drop(elsewhere);
    rig.rounds(3);
    assert!(rig.has(r"Docs\a.pdf"));
}

/// No Recycle Bin takes a file with a path this long without a question.
#[gpui_kit::test]
fn nothing_is_recycled_by_itself_where_windows_would_ask(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let long = format!("{}.zip", "x".repeat(230));
    let mut rig = Rig::new(cx, "asks", &[&long, "a.txt"]);
    rig.save(
        vec![
            rule("*.zip", Action::Recycle),
            rule("*.txt", Action::Rename("Note {n}".into())),
        ],
        true,
    );
    rig.rounds(4);
    assert!(rig.has(r"Down\Note 1.txt"), "the rules ran");
    assert!(rig.has(&format!(r"Down\{long}")));
}

#[gpui_kit::test]
fn the_dialog_can_be_closed_while_it_looks(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "closed", &["a.pdf"]);
    let docs = rig.root.join("Docs");
    rig.save(vec![rule("*.pdf", Action::Move(docs))], false);
    let dialog = rig.dialog();
    dialog.update(&mut rig.visual, rules::RulesDialog::look);
    drop(dialog);
    rig.visual.update(WindowExt::close_dialog);
    frame(&mut rig.visual);
    rig.rounds(1);
    assert!(rig.visual.update(|_, cx| rules::shown(cx)).is_none());
    assert!(rig.has(r"Down\a.pdf"));
}

#[gpui_kit::test]
fn what_was_unticked_stays_though_nothing_was_tidied(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "unticked", &["a.pdf", "b.pdf"]);
    let docs = rig.root.join("Docs");
    rig.save(vec![rule("*.pdf", Action::Move(docs))], true);
    let dialog = rig.dialog();
    for (at, closes) in [(0, false), (1, true)] {
        dialog.update(&mut rig.visual, rules::RulesDialog::look);
        rig.until("the preview comes", |rig| {
            rig.visual.update(|_, cx| dialog.read(cx).wanted().len()) == 2
        });
        dialog.update(&mut rig.visual, |dialog, cx| dialog.tick(at, false, cx));
        frame(&mut rig.visual);
        if closes {
            rig.visual.update(WindowExt::close_dialog);
        } else {
            testing::click(&mut rig.visual, "fg-rules-back");
        }
        frame(&mut rig.visual);
    }
    drop(dialog);
    let place = rig.root.join("data");
    rig.until("the window is gone", |_| !fg_rules::AtThem::is_any(&place));
    rig.rounds(4);
    assert!(rig.has(r"Down\a.pdf") && rig.has(r"Down\b.pdf"));
}

/// Nobody wants three songs called `.mp3`.
#[gpui_kit::test]
fn a_song_that_does_not_say_its_title_keeps_its_name(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "untitled", &["one.mp3", "two.mp3", "a.txt"]);
    rig.save(
        vec![
            rule("*.mp3", Action::Rename("{title}".into())),
            rule("*.txt", Action::Rename("Note {n}".into())),
        ],
        true,
    );
    rig.rounds(4);
    assert!(rig.has(r"Down\Note 1.txt"), "the rules ran");
    assert!(rig.has(r"Down\one.mp3") && rig.has(r"Down\two.mp3"));
}
