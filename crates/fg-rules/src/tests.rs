use super::*;
use crate::limits::refused_among;
use std::fs;
use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// A folder that goes with the test.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let own = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("fg-rules ä {}-{own}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok();
    }
}

const DAY: i64 = 86_400_000;
const NOW: i64 = 1000 * DAY;

fn file(name: &str) -> File {
    File {
        path: Path::new(r"C:\Down").join(name),
        name: name.into(),
        size: 100,
        modified: NOW,
        since: NOW,
    }
}

fn named(name: &str) -> Conditions {
    Conditions {
        name: name.into(),
        ..Conditions::default()
    }
}

fn rule(name: &str, then: Action) -> Rule {
    Rule {
        conditions: named(name),
        then,
    }
}

fn folder_with(folder: &Path, rules: Vec<Rule>) -> Folder {
    Folder {
        folder: folder.to_path_buf(),
        rules,
        ..Folder::default()
    }
}

/// `{name}` and `{n}` alone, as Batch rename fills them in.
///
/// # Errors
///
/// For a file without an extension, and a pattern with a question mark.
fn names(file: &File, pattern: &str, number: i64) -> Result<String, Why> {
    let (stem, extension) = file.name.rsplit_once('.').ok_or(Why::NoName)?;
    let name = pattern.replace("{name}", stem).replace("{n}", &number.to_string());
    if name.contains('?') {
        return Err(Why::NoName);
    }
    Ok(format!("{name}.{extension}"))
}

fn becomes(folder: &Folder, files: Vec<File>) -> Vec<Becomes> {
    let steps = plan(folder, folder.chosen(files, NOW), &names);
    steps.into_iter().map(|step| step.becomes).collect()
}

#[test]
fn a_name_is_a_part_or_a_whole_with_wildcards() {
    let fits = |asked: &str, name: &str| named(asked).fit(&file(name), NOW);
    assert!(fits("invoice", "My INVOICE 7.pdf"));
    assert!(fits("a; invoice*", "Invoice.pdf") && fits("a; invoice*", "bar.pdf"));
    assert!(!fits("invoice*", "My invoice.pdf"));
    assert!(fits("*.pdf", "a.b.PDF") && !fits("*.pdf", "a.pdf.txt"));
    assert!(fits("img_????.jpg", "IMG_0042.jpg") && !fits("img_????.jpg", "IMG_42.jpg"));
    assert!(fits("*ä*?", "Ärger.txt") && fits("*", "x") && fits("a**b*", "aXb"));
    // What isn't a wildcard is taken as it is.
    assert!(!fits("a.c*", "abc") && fits("[a]*", "[a] b"));
    // One that has to go back often still ends.
    assert!(!fits(&"*a".repeat(40), &"a".repeat(39)));
}

#[test]
fn all_that_is_set_has_to_hold_and_nothing_set_is_no_file() {
    let with = |set: &dyn Fn(&mut Conditions)| {
        let mut conditions = Conditions::default();
        set(&mut conditions);
        conditions
    };
    let photo = file("a.JPG");
    assert!(!Conditions::default().fit(&photo, NOW) && !named(" ; ").fit(&photo, NOW));
    assert!(with(&|c| c.extensions = vec!["png".into(), "jpg".into()]).fit(&photo, NOW));
    assert!(!with(&|c| c.extensions = vec!["jp".into()]).fit(&photo, NOW));
    let packed = with(&|c| c.extensions = vec!["tar.gz".into()]);
    assert!(packed.fit(&file("a.tar.GZ"), NOW) && !packed.fit(&file("a.gz"), NOW) && !packed.fit(&file("tar.gz"), NOW));
    for (kind, name) in [
        (Kind::Pictures, "a.jpg"),
        (Kind::Videos, "a.mp4"),
        (Kind::Music, "a.mp3"),
        (Kind::Documents, "a.pdf"),
        (Kind::Archives, "a.zip"),
        (Kind::Programs, "a.exe"),
    ] {
        for other in Kind::ALL {
            let fits = with(&|c| c.kind = Some(other)).fit(&file(name), NOW);
            assert_eq!(fits, other == kind, "{name} {other:?}");
        }
    }
    // 100 bytes are neither above nor below 100.
    let size = |size| with(&|c| c.size = Some(size)).fit(&photo, NOW);
    assert!(size(Size::Above(99)) && !size(Size::Above(100)) && size(Size::Below(101)) && !size(Size::Below(100)));
    let mut old = file("a.jpg");
    old.since = NOW - 30 * DAY;
    let age = |file: &File, age| with(&|c| c.age = Some(age)).fit(file, NOW);
    assert!(!age(&old, Age::Above(30)) && age(&old, Age::Below(30)));
    old.since -= 1;
    assert!(age(&old, Age::Above(30)) && !age(&old, Age::Below(30)));
    // A clock that was wrong makes nothing old.
    old.since = NOW + DAY;
    assert!(!age(&old, Age::Above(0)));
    let both = with(&|c| {
        c.extensions = vec!["jpg".into()];
        c.name = "b".into();
    });
    assert!(!both.fit(&photo, NOW));
}

#[test]
fn a_file_goes_by_the_first_rule_that_fits() {
    let rules = vec![
        rule("keep*", Action::Move(r"C:\Down\Kept".into())),
        rule("*", Action::Recycle),
    ];
    let folder = folder_with(Path::new(r"C:\Down"), rules);
    let mut kept = file("keep.txt");
    kept.path = r"C:\down\kept\deep\keep.txt".into();
    let chosen = folder.chosen(vec![file("a.txt"), file("keep.txt"), kept], NOW);
    let went: Vec<_> = chosen.iter().map(|one| (one.file.name.as_str(), one.rule)).collect();
    // The one that is there already doesn't go by the next rule, which would recycle it.
    assert_eq!(went, [("a.txt", 1), ("keep.txt", 0)]);
}

#[test]
fn a_pattern_leaves_alone_what_it_made() {
    let left = |pattern: &str, name: &str| {
        let folder = folder_with(Path::new(r"C:\Down"), vec![rule("*", Action::Rename(pattern.into()))]);
        folder.chosen(vec![file(name)], NOW).is_empty()
    };
    assert!(left("{date} {name}", "2026-12-29 Invoice.pdf") && !left("{date} {name}", "Invoice 7.pdf"));
    assert!(left("Trip {n}", "trip 12.jpg") && !left("Trip {n}", "Trip home.jpg"));
    assert!(left("{name}_{date:yyyyMMdd_HHmm}", "a_20261229_1755.jpg"));
    assert!(!left("{name}_{date:yyyyMMdd_HHmm}", "a_b_c.jpg"));
    // One whose name was taken got a number.
    assert!(left("Trip", "Trip (2).jpg") && left("{name} old.{ext}", "a old (3).txt") && !left("Trip", "Trip (a).jpg"));
    assert!(left("{name} (old).{ext}", "a (old).txt") && !left("{name} (old)", "a old.txt"));
    // One without text of its own could have made any name.
    assert!(!left("{name}", "a.txt") && !left("{name} {parent}", "a b.txt"));
}

#[test]
fn nothing_goes_where_something_is() {
    let scratch = Scratch::new();
    let from = scratch.0.join("Down");
    let to = scratch.0.join("Docs");
    for folder in [&from, &to, &from.join("Sub")] {
        fs::create_dir_all(folder).unwrap();
    }
    for name in [
        "Down/a.txt",
        "Down/Sub/A.txt",
        "Down/b",
        "Docs/a.txt",
        "Docs/a (2).txt",
        "Docs/b",
    ] {
        fs::write(scratch.0.join(name), name).unwrap();
    }
    let folder = folder_with(&from, vec![rule("*", Action::Move(to.clone()))]);
    let all = files(&from, true, &AtomicBool::new(false)).unwrap();
    let at = |name: &str| Becomes::At(to.join(name));
    // The two are called alike, for Windows.
    assert_eq!(becomes(&folder, all), [at("A (3).txt"), at("a (4).txt"), at("b (2)")]);
}

#[test]
fn numbers_of_a_pattern_go_on_from_what_is_there() {
    let scratch = Scratch::new();
    for name in ["x.jpg", "y.jpg", "trip 2.jpg"] {
        fs::write(scratch.0.join(name), name).unwrap();
    }
    let folder = folder_with(&scratch.0, vec![rule("*", Action::Rename("Trip {n}".into()))]);
    let all = files(&scratch.0, false, &AtomicBool::new(false)).unwrap();
    let at = |name: &str| Becomes::At(scratch.0.join(name));
    assert_eq!(becomes(&folder, all.clone()), [at("Trip 1.jpg"), at("Trip 3.jpg")]);
    // Without a number of its own it gets one as a file that is moved does.
    let folder = folder_with(&scratch.0, vec![rule("x*;y*", Action::Rename("Trip".into()))]);
    assert_eq!(becomes(&folder, all.clone()), [at("Trip.jpg"), at("Trip (2).jpg")]);
    let folder = folder_with(&scratch.0, vec![rule("x*", Action::Rename("a?".into()))]);
    assert_eq!(becomes(&folder, all), [Becomes::Stays(Why::NoName)]);
}

#[test]
fn a_folder_that_is_away_or_closed_to_rules_takes_nothing() {
    let scratch = Scratch::new();
    let to = |to: PathBuf| {
        let folder = folder_with(Path::new(r"C:\Down"), vec![rule("*", Action::Move(to))]);
        becomes(&folder, vec![file("a.txt")]).remove(0)
    };
    let gone = ('D'..='Z').map(|letter| PathBuf::from(format!(r"{letter}:\")));
    let gone = gone.into_iter().find(|root| !root.exists()).unwrap();
    // None is made in its place.
    for away in [gone.join("Docs"), scratch.0.join("Docs")] {
        assert_eq!(to(away), Becomes::Stays(Why::NoFolder));
    }
    let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap();
    let up = scratch.0.join("..").join("x");
    // A file with the rules can say anything.
    for closed in ["Docs".into(), up, root.join("Temp"), root] {
        assert_eq!(to(closed.clone()), Becomes::Stays(Why::Refused), "{}", closed.display());
    }
    let safe = scratch.0.join("Safe");
    fs::create_dir_all(safe.join("In it")).unwrap();
    assert_eq!(to(safe.clone()), Becomes::At(safe.join("a.txt")));
    fs::write(safe.join("Locked by GFiles.json"), "{}").unwrap();
    for own in [safe.clone(), safe.join("In it")] {
        assert_eq!(refused(&own), Some(Refused::Locked));
        assert_eq!(to(own), Becomes::Stays(Why::Refused));
    }
    assert_eq!(refused(Path::new("Down")), Some(Refused::Drive));
    // One that is open now.
    let open = scratch.0.join("Open");
    fs::create_dir(&open).unwrap();
    glint_core::fsx::set_locked_folders(&[open.to_str().unwrap().to_owned()]);
    let becomes = to(open);
    glint_core::fsx::set_locked_folders(&[]);
    assert_eq!(becomes, Becomes::Stays(Why::Refused));
}

#[test]
fn a_name_that_gets_no_place_ends_the_search() {
    let scratch = Scratch::new();
    let long = format!("{}.txt", "ä".repeat(249));
    fs::write(scratch.0.join(&long), "x").unwrap();
    let folder = folder_with(Path::new(r"C:\Down"), vec![rule("*", Action::Move(scratch.0.clone()))]);
    let place = |name: &str| becomes(&folder, vec![file(name)]).remove(0);
    let Becomes::At(shorter) = place(&long) else {
        panic!("it has a place")
    };
    let name = shorter.file_name().unwrap().to_str().unwrap();
    assert!(
        name.ends_with("ä (2).txt") && name.encode_utf16().count() == 255,
        "{name}"
    );
    fs::write(&shorter, "x").unwrap();
    assert_eq!(place(&"a".repeat(300)), Becomes::Stays(Why::NoPlace));
    let folder = folder_with(&scratch.0, vec![rule("*", Action::Rename("a|{n}".into()))]);
    let mut here = file("a.txt");
    here.path = scratch.0.join("a.txt");
    assert_eq!(becomes(&folder, vec![here]), [Becomes::Stays(Why::NoPlace)]);
}

/// Links `link` to `folder`.
fn join(link: &Path, folder: &Path) {
    let made = Command::new("cmd")
        .raw_arg(format!(r#"/c mklink /j "{}" "{}""#, link.display(), folder.display()))
        .output()
        .unwrap();
    assert!(made.status.success());
}

/// Lets rules run by themselves `times` times, as GFiles does, and gives what is there then.
fn runs(folder: &Folder, handled: &mut Handled, times: usize) -> Vec<String> {
    let all = || files(&folder.folder, folder.subfolders, &AtomicBool::new(false)).unwrap();
    for _ in 0..times {
        let mut chosen = folder.chosen(all(), NOW);
        let found: Vec<File> = chosen.iter().map(|chosen| chosen.file.clone()).collect();
        let known = handled.known(&found, &folder.folder);
        handled.were_put_back(&known.back);
        chosen.retain(|chosen| !known.stay.contains(&chosen.file.path));
        let steps = still_there(plan(folder, chosen, &names));
        for step in &steps {
            if let Becomes::At(place) = &step.becomes {
                fs::rename(&step.file.path, place).unwrap();
            }
        }
        handled.add(&steps);
    }
    all().into_iter().map(|file| file.name).collect()
}

#[test]
fn a_name_from_a_rule_stays_whatever_the_pattern() {
    let ends = |rules: &[(&str, &str)], start: &str, end: &str| {
        let scratch = Scratch::new();
        fs::write(scratch.0.join(start), "x").unwrap();
        let rules = rules
            .iter()
            .map(|(name, pattern)| rule(name, Action::Rename((*pattern).into())));
        let folder = folder_with(&scratch.0, rules.collect());
        let mut handled = Handled::default();
        assert_eq!(runs(&folder, &mut handled, 5), [end]);
        // Not either once it is changed.
        fs::write(scratch.0.join(end), "xyz").unwrap();
        assert_eq!(runs(&folder, &mut handled, 2), [end]);
        // Other rules take it once more.
        handled.rules_changed(&scratch.0);
        assert_ne!(runs(&folder, &mut handled, 1), [end]);
    };
    ends(&[("*", "{name}{name}")], "ab.txt", "abab.txt");
    ends(&[("*", "{name} {parent}")], "a.txt", "a {parent}.txt");
    ends(&[("a*", "b {name}"), ("b*", "a {name}")], "a1.txt", "b a1.txt");
}

#[test]
fn a_name_from_a_rule_stays_when_another_file_comes_by_the_first_name() {
    let scratch = Scratch::new();
    let folder = folder_with(&scratch.0, vec![rule("*", Action::Rename("{name} {parent}".into()))]);
    let mut handled = Handled::default();
    for day in 1..4 {
        fs::write(scratch.0.join("report.txt"), "x".repeat(day)).unwrap();
        runs(&folder, &mut handled, 3);
    }
    let now = runs(&folder, &mut handled, 1);
    assert_eq!(
        now,
        [
            "report {parent} (2).txt",
            "report {parent} (3).txt",
            "report {parent}.txt"
        ]
    );
}

/// For Windows both names are one.
#[test]
fn a_name_in_other_letters_can_be_taken_back() {
    let scratch = Scratch::new();
    let (small, large) = (scratch.0.join("song.mp3"), scratch.0.join("Song.mp3"));
    fs::write(&small, "x").unwrap();
    let folder = folder_with(&scratch.0, vec![rule("*", Action::Rename("{title}".into()))]);
    let called = |_: &File, _: &str, _: i64| Ok("Song.mp3".to_owned());
    let all = || files(&scratch.0, false, &AtomicBool::new(false)).unwrap();
    let steps = plan(&folder, folder.chosen(all(), NOW), &called);
    assert_eq!(steps[0].becomes, Becomes::At(large.clone()));
    fs::rename(&small, &large).unwrap();
    let mut handled = Handled::default();
    handled.add(&steps);
    assert_eq!(
        handled.known(&all(), &scratch.0).stay.len(),
        1,
        "it has its name from the rule"
    );
    fs::rename(&large, &small).unwrap();
    let known = handled.known(&all(), &scratch.0);
    assert_eq!((known.stay.len(), known.back.len()), (1, 1), "it was taken back");
}

#[test]
fn a_folder_reached_by_a_link_is_the_same_folder() {
    let scratch = Scratch::new();
    let (real, link) = (scratch.0.join("Real"), scratch.0.join("Link"));
    fs::create_dir_all(real.join("PDF")).unwrap();
    join(&link, &real);
    fs::write(real.join("a.pdf"), "x").unwrap();
    let into = |to: &Path, subfolders| Folder {
        subfolders,
        ..folder_with(&link, vec![rule("*.pdf", Action::Move(to.to_path_buf()))])
    };
    assert_eq!(runs(&into(&real, false), &mut Handled::default(), 3), ["a.pdf"]);
    let folder = into(&real.join("PDF"), true);
    assert_eq!(runs(&folder, &mut Handled::default(), 3), ["a.pdf"]);
    assert!(real.join(r"PDF\a.pdf").exists());
    fs::remove_dir(&link).unwrap();
}

#[test]
fn two_folders_that_send_to_each_other_come_to_rest() {
    let scratch = Scratch::new();
    let (one, other) = (scratch.0.join("One"), scratch.0.join("Other"));
    for folder in [&one, &other] {
        fs::create_dir(folder).unwrap();
        fs::write(folder.join("a.txt"), "x").unwrap();
    }
    let sends = |from: &Path, to: &Path| folder_with(from, vec![rule("*", Action::Move(to.to_path_buf()))]);
    let (there, back) = (sends(&one, &other), sends(&other, &one));
    let mut handled = Handled::default();
    let mut last = Vec::new();
    for _ in 0..6 {
        let now = [runs(&there, &mut handled, 1), runs(&back, &mut handled, 1)];
        last.push(now);
    }
    assert_eq!(last[4], last[5]);
    assert_eq!(last[5].iter().flatten().count(), 2, "none is lost: {last:?}");
}

#[test]
fn files_that_are_not_for_rules_are_left_out() {
    let scratch = Scratch::new();
    for folder in ["Sub", "Hidden", "Safe", "page_files", "seite-Dateien", "other_x"] {
        fs::create_dir(scratch.0.join(folder)).unwrap();
    }
    for name in [
        "a.txt",
        "b.zip",
        "b.zip.part",
        "g.exe",
        "g.Ab3dE9xQ.exe.part",
        "h.iso.aria2",
        "c.crdownload",
        "hidden.txt",
        "page.html",
        "plain.html",
        "seite.htm",
        "Sub/d.txt",
        "Hidden/e.txt",
        "Safe/Locked by GFiles.json",
        "Safe/f.txt",
    ] {
        fs::write(scratch.0.join(name), "x").unwrap();
    }
    // The place that Firefox keeps for a download isn't called like that.
    fs::write(scratch.0.join("g.exe"), "").unwrap();
    for name in ["hidden.txt", "Hidden"] {
        let hide = Command::new("attrib")
            .arg("+h")
            .arg(scratch.0.join(name))
            .status()
            .unwrap();
        assert!(hide.success());
    }
    join(&scratch.0.join("Link"), &scratch.0.join("Sub"));
    let found = |subfolders| {
        let all = files(&scratch.0, subfolders, &AtomicBool::new(false)).unwrap();
        let mut names: Vec<_> = all.into_iter().map(|file| file.name).collect();
        names.sort();
        names
    };
    assert_eq!(found(false), ["a.txt", "plain.html"]);
    assert_eq!(found(true), ["a.txt", "d.txt", "plain.html"]);
    assert!(files(&scratch.0.join("no"), true, &AtomicBool::new(false)).is_err());
}

#[test]
fn some_folders_have_no_rules() {
    let among = |folder: &str| {
        refused_among(
            Path::new(folder),
            &[r"C:\Windows".into(), r"C:\Program Files".into()],
            &[r"C:\Users\Me".into()],
        )
    };
    assert_eq!(among(r"D:\"), Some(Refused::Drive));
    assert_eq!(among(r"\\nas\share\"), Some(Refused::Drive));
    assert_eq!(among(r"c:\windows"), Some(Refused::System));
    assert_eq!(among(r"C:\Program Files\App"), Some(Refused::System));
    assert_eq!(among(r"C:\Users\me"), Some(Refused::Profile));
    assert_eq!(among(r"C:\Users"), Some(Refused::Profile));
    for fine in [
        r"C:\Users\Me\Downloads",
        r"C:\Windows.old",
        r"D:\Windows",
        r"\\nas\share\a",
    ] {
        assert_eq!(among(fine), None, "{fine}");
    }
    // As this PC has them.
    let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap();
    assert_eq!(refused(&root.join("System32")), Some(Refused::System));
    assert_eq!(refused_target(&root), Some(Refused::System));
    let own = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap();
    assert_eq!((refused(&own), refused_target(&own)), (Some(Refused::Profile), None));
    let scratch = Scratch::new();
    assert_eq!(refused(&scratch.0), None);
    let link = scratch.0.join("Link");
    join(&link, &root);
    assert_eq!(
        (refused(&link), refused_target(&link)),
        (Some(Refused::System), Some(Refused::System))
    );
    fs::remove_dir(&link).unwrap();
    fs::write(scratch.0.join("Locked by GFiles.json"), "{}").unwrap();
    assert_eq!(refused(&scratch.0), Some(Refused::Locked));
}

#[test]
fn a_file_that_changed_since_is_left_alone() {
    let scratch = Scratch::new();
    for name in ["same.txt", "changed.txt", "gone.txt"] {
        fs::write(scratch.0.join(name), "x").unwrap();
    }
    let folder = folder_with(&scratch.0, vec![rule("*", Action::Recycle)]);
    let all = files(&scratch.0, false, &AtomicBool::new(false)).unwrap();
    let steps = plan(&folder, folder.chosen(all, NOW), &names);
    fs::write(scratch.0.join("changed.txt"), "xy").unwrap();
    fs::remove_file(scratch.0.join("gone.txt")).unwrap();
    let left: Vec<_> = still_there(steps).into_iter().map(|step| step.file.name).collect();
    assert_eq!(left, ["same.txt"]);
    // As is one whose place was taken, or whose folder went away. Its own name in other letters is no other file's.
    let docs = scratch.0.join("Docs");
    fs::create_dir(&docs).unwrap();
    let same = files(&scratch.0, false, &AtomicBool::new(false)).unwrap().remove(1);
    let still = |place: PathBuf| {
        let step = Step {
            file: same.clone(),
            rule: 0,
            becomes: Becomes::At(place),
        };
        !still_there(vec![step]).is_empty()
    };
    assert!(still(docs.join("same.txt")) && still(scratch.0.join("SAME.txt")));
    fs::write(docs.join("same.txt"), "another").unwrap();
    assert!(!still(docs.join("same.txt")) && !still(scratch.0.join(r"Gone\same.txt")));
}

#[test]
fn a_file_is_taken_once_it_stayed_the_same_for_a_while() {
    let start = Instant::now();
    let after = |seconds| start + Duration::from_secs(seconds);
    let mut settling = Settling::default();
    let mut growing = file("a.zip");
    let done = file("b.zip");
    assert_eq!(settling.quiet(&[growing.clone(), done.clone()], start), []);
    growing.size += 1;
    let seen = settling.quiet(&[growing.clone(), done.clone()], after(29));
    assert_eq!(seen, []);
    let seen = settling.quiet(&[growing.clone(), done.clone()], after(30));
    assert_eq!(seen, std::slice::from_ref(&done));
    assert_eq!(settling.quiet(std::slice::from_ref(&growing), after(58)), []);
    // One that was away in between starts anew.
    assert_eq!(settling.quiet(&[growing.clone(), done], after(59)), [growing]);
}

#[test]
fn a_file_in_use_is_not_free() {
    let scratch = Scratch::new();
    let path = scratch.0.join("a.txt");
    fs::write(&path, "x").unwrap();
    assert!(is_free(&path));
    let open = fs::File::open(&path).unwrap();
    assert!(!is_free(&path));
    drop(open);
    assert!(is_free(&path) && !is_free(&scratch.0.join("no")));
    // Windows lets others read a program that runs.
    let program = scratch.0.join("Waits.exe");
    let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap();
    fs::copy(root.join(r"System32\cmd.exe"), &program).unwrap();
    assert!(is_free(&program));
    let mut running = Command::new(&program)
        .args(["/q", "/k"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let free = is_free(&program);
    running.kill().unwrap();
    running.wait().unwrap();
    assert!(!free);
    let mut only_read = fs::metadata(&path).unwrap().permissions();
    only_read.set_readonly(true);
    let setup = scratch.0.join("setup.exe");
    fs::copy(&path, &setup).unwrap();
    fs::set_permissions(&setup, only_read).unwrap();
    assert!(is_free(&setup), "that nobody may write to it is no reason");
    let mut again = fs::metadata(&setup).unwrap().permissions();
    #[expect(clippy::permissions_set_readonly_false, reason = "so that it goes with the test")]
    again.set_readonly(false);
    fs::set_permissions(&setup, again).unwrap();
}

#[test]
fn what_was_put_back_is_not_taken_again() {
    let scratch = Scratch::new();
    let there = scratch.0.join("a.txt");
    let step = |becomes| Step {
        file: file("a.txt"),
        rule: 0,
        becomes,
    };
    let own = Path::new(r"C:\Down");
    let stays = |handled: &Handled, file: File| handled.known(&[file], own).stay.len() == 1;
    let mut handled = Handled::default();
    assert!(!stays(&handled, file("a.txt")));
    handled.add(&[step(Becomes::At(there.clone()))]);
    fs::write(&there, "x").unwrap();
    // Where it went, it still is: this is another file of that name.
    assert!(!stays(&handled, file("a.txt")));
    fs::remove_file(&there).unwrap();
    assert!(stays(&handled, file("a.txt")) && !stays(&handled, file("b.txt")));
    let mut other = file("a.txt");
    // A stick knows the time to two seconds.
    other.modified += 1900;
    assert!(stays(&handled, other.clone()));
    other.modified += 200;
    assert!(!stays(&handled, other));
    // From then on it stays, whatever comes to the place it had, and by other rules, too.
    let known = handled.known(&[file("a.txt")], own);
    assert_eq!(known.back, [file("a.txt")]);
    handled.were_put_back(&known.back);
    fs::write(&there, "y").unwrap();
    handled.rules_changed(own);
    let known = handled.known(&[file("a.txt")], own);
    assert_eq!((known.stay.len(), known.back.len()), (1, 0));

    Handled::change(&scratch.0, |kept| *kept = handled.clone()).unwrap();
    assert_eq!(Handled::load(&scratch.0).unwrap(), handled);
    assert_eq!(Handled::load(&scratch.0.join("no")).unwrap(), Handled::default());
    // While another program holds the file, it is neither nothing nor written over.
    let done = scratch.0.join("rules-done.json");
    let held = fs::OpenOptions::new().read(true).share_mode(0).open(&done).unwrap();
    assert!(Handled::load(&scratch.0).is_err());
    assert!(Handled::change(&scratch.0, |kept| kept.leave(&[file("c.txt")])).is_err());
    drop(held);
    assert_eq!(Handled::load(&scratch.0).unwrap(), handled);
    // One that makes no sense is put aside.
    fs::write(&done, "no").unwrap();
    assert_eq!(Handled::load(&scratch.0).unwrap(), Handled::default());
    assert_eq!(fs::read(scratch.0.join("rules-done.broken.json")).unwrap(), b"no");
    for recycled in [true, false] {
        let mut handled = Handled::default();
        if recycled {
            handled.add(&[step(Becomes::Recycled)]);
        } else {
            handled.leave(&[file("a.txt")]);
        }
        assert!(stays(&handled, file("a.txt")));
    }
}

#[test]
fn all_of_the_last_run_is_remembered() {
    let own = Path::new(r"C:\Down");
    let steps = |from: usize, to: usize| {
        let steps = (from..to).map(|number| Step {
            file: file(&format!("{number}.txt")),
            rule: 0,
            becomes: Becomes::Recycled,
        });
        steps.collect::<Vec<_>>()
    };
    let count = |handled: &Handled| {
        let all: Vec<File> = (0..13_000).map(|number| file(&format!("{number}.txt"))).collect();
        handled.known(&all, own).stay.len()
    };
    let mut handled = Handled::default();
    handled.add(&steps(0, 12_000));
    assert_eq!(count(&handled), 12_000);
    handled.add(&steps(0, 100));
    assert_eq!(count(&handled), 10_000, "a file is known once, and the oldest go");
    handled.add(&steps(12_000, 12_010));
    assert_eq!(count(&handled), 10_000);
}

/// Each window of GFiles is a process of its own.
#[test]
fn one_window_keeps_what_another_changed() {
    let scratch = Scratch::new();
    let one = folder_with(Path::new(r"C:\One"), vec![rule("*", Action::Recycle)]);
    let other = folder_with(Path::new(r"C:\Other"), vec![rule("*", Action::Recycle)]);
    std::thread::scope(|scope| {
        for folder in [&one, &other] {
            let none = folder_with(&folder.folder, Vec::new());
            let place = &scratch.0;
            scope.spawn(move || assert_eq!(Saved::change(place, &none, folder.clone()).unwrap(), None));
        }
    });
    let saved = Saved::load(&scratch.0).unwrap();
    assert!(saved.of(&one.folder) == one && saved.of(&other.folder) == other);
    // Two at the same folder: the second learns of what the first did, and doesn't bring back what went.
    let moves = folder_with(&one.folder, vec![rule("*", Action::Move("D:\\Docs".into()))]);
    assert_eq!(Saved::change(&scratch.0, &one, moves.clone()).unwrap(), None);
    let on = Folder {
        by_itself: true,
        ..one.clone()
    };
    assert_eq!(
        Saved::change(&scratch.0, &one, on.clone()).unwrap(),
        Some(moves.clone())
    );
    assert_eq!(Saved::load(&scratch.0).unwrap().of(&one.folder), moves);
    let none = folder_with(&one.folder, Vec::new());
    assert_eq!(Saved::change(&scratch.0, &moves, none.clone()).unwrap(), None);
    assert_eq!(Saved::change(&scratch.0, &moves, on).unwrap(), Some(none));
    fs::write(scratch.0.join("rules.json"), "no").unwrap();
    assert!(Saved::change(&scratch.0, &moves, one).is_err());
    assert_eq!(fs::read(scratch.0.join("rules.json")).unwrap(), b"no");

    assert!(!AtThem::is_any(&scratch.0) && !AtThem::is_any(&scratch.0.join("no")));
    let (first, second) = (AtThem::begin(&scratch.0).unwrap(), AtThem::begin(&scratch.0).unwrap());
    drop(first);
    assert!(AtThem::is_any(&scratch.0));
    drop(second);
    assert!(!AtThem::is_any(&scratch.0));
}

#[test]
fn rules_are_kept_with_what_is_not_understood() {
    let scratch = Scratch::new();
    let mut saved = Saved::load(&scratch.0).unwrap();
    let own = Path::new(r"C:\Down");
    let rules = vec![
        Rule {
            conditions: Conditions {
                name: "a*".into(),
                extensions: vec!["pdf".into()],
                kind: Some(Kind::Documents),
                size: Some(Size::Below(5)),
                age: Some(Age::Above(3)),
            },
            then: Action::Move(r"D:\Docs".into()),
        },
        rule("*", Action::Rename("{date} {name}".into())),
        rule("*", Action::Recycle),
    ];
    let mut folder = folder_with(own, rules);
    folder.by_itself = true;
    saved.set(folder.clone());
    saved.save(&scratch.0).unwrap();
    let path = scratch.0.join("rules.json");
    let mut all: Vec<serde_json::Value> = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    // A condition that a newer GFiles knows may not just be dropped: the rule would be for more files.
    let mut newer = all[0].clone();
    newer["folder"] = r"C:\Newer".into();
    newer["rules"][0]["if"]["color"] = "red".into();
    all.push(newer.clone());
    // Nor may a rule run that a newer one switched off.
    for (at, field) in [(r"C:\Off", "off"), (r"C:\Paused", "paused")] {
        let mut newer = all[0].clone();
        newer["folder"] = at.into();
        if field == "off" {
            newer["rules"][0][field] = true.into();
        } else {
            newer[field] = true.into();
        }
        all.push(newer);
    }
    let strange = all.split_off(1);
    all.extend(strange.iter().cloned());
    fs::write(&path, serde_json::to_vec(&all).unwrap()).unwrap();
    let mut saved = Saved::load(&scratch.0).unwrap();
    assert_eq!(saved.of(Path::new(r"c:\down\")), folder);
    assert_eq!(saved.by_themselves().count(), 1);
    assert_eq!(saved.of(Path::new(r"C:\Newer")).rules, []);
    folder.rules.clear();
    saved.set(folder);
    saved.save(&scratch.0).unwrap();
    let kept: Vec<serde_json::Value> = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(kept, strange);
    fs::write(&path, "no").unwrap();
    assert!(Saved::load(&scratch.0).is_err());
}
