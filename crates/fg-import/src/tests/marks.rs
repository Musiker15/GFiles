use super::Dir;
use crate::follow::{Followed, follow, root_of};
use crate::marks::{plan, plan_with, to_export};
use crate::{Source, Tag, Tagged};
use glint_core::host::async_runtime::block_on as wait;
use glint_core::host::ipc::Channel;
use glint_core::marks::{At, import_apply};
use glint_model::marks::{Label, Marks};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

fn tag(uid: &str, name: &str, color: u32) -> Tag {
    Tag {
        uid: uid.into(),
        name: name.into(),
        color,
    }
}

fn tagged(path: &Path, uids: &[&str]) -> Tagged {
    Tagged {
        path: path.into(),
        id: None,
        uids: uids.iter().map(ToString::to_string).collect(),
    }
}

fn marks(label: &str, tags: &[&str]) -> Marks {
    Marks {
        label: Some(label.into()),
        tags: tags.iter().map(ToString::to_string).collect(),
        comment: None,
    }
}

#[test]
fn the_first_tag_is_the_label_and_the_others_are_tags() {
    let tags = [tag("g", "Garden", 1), tag("b", "Bills", 2), tag("t", "Trips", 3)];
    let made = to_export(&tags, &[tagged(Path::new(r"C:\a"), &["b", "t", "g"])]);
    // Each of Files' tags is a label, used or not, in Files' order.
    let labels: Vec<_> = made
        .export
        .labels
        .iter()
        .map(|label| (label.name.as_str(), label.color))
        .collect();
    assert_eq!(labels, [("Garden", 1), ("Bills", 2), ("Trips", 3)]);
    assert_eq!(made.export.lines.len(), 1);
    assert_eq!(made.export.lines[0].name, r"C:\a");
    assert_eq!(made.export.lines[0].marks, marks("Bills", &["Trips", "Garden"]));
    assert_eq!(made.unknown, 0);
}

#[test]
fn a_tag_nobody_defined_is_counted_and_left_out() {
    let tags = [tag("g", "Garden", 1), tag("blank", "  ", 2)];
    let items = [
        tagged(Path::new(r"C:\a"), &["x", "g"]),
        tagged(Path::new(r"C:\b"), &["x", "blank"]),
    ];
    let made = to_export(&tags, &items);
    assert_eq!(made.export.labels.len(), 1);
    assert_eq!(made.export.lines.len(), 1);
    assert_eq!(made.export.lines[0].marks, marks("Garden", &[]));
    assert_eq!(made.unknown, 2, "items, not tags");
}

#[test]
fn tags_of_the_same_name_become_one_label() {
    let tags = [tag("1", "Garden", 1), tag("2", " garden", 2), tag("3", "Bills", 3)];
    let made = to_export(&tags, &[tagged(Path::new(r"C:\a"), &["2", "1", "3", "3"])]);
    let labels: Vec<_> = made
        .export
        .labels
        .iter()
        .map(|label| (label.name.as_str(), label.color))
        .collect();
    assert_eq!(labels, [("Garden", 1), ("Bills", 3)]);
    assert_eq!(made.export.lines[0].marks, marks("Garden", &["Bills"]));
}

fn source(dir: &Dir, tagged: Vec<Tagged>) -> Source {
    Source {
        from: dir.join("filetags.json"),
        tags: vec![tag("g", "Garden", 0x0000_72BD), tag("b", "Bills", 0x00D9_5319)],
        tagged: Ok(tagged),
        layouts: Ok(Vec::new()),
        settings: None,
    }
}

fn stream(path: &Path, name: &str) -> std::path::PathBuf {
    let mut stream = path.as_os_str().to_owned();
    stream.push(name);
    stream.into()
}

#[test]
fn a_label_the_item_has_already_stays() {
    let dir = Dir::new("stays");
    let (own, new) = (dir.file("own.txt", "x"), dir.file("new.txt", "x"));
    for file in [&own, &new] {
        std::fs::write(stream(file, ":files"), "g,b").unwrap();
    }
    std::fs::write(stream(&own, ":glint.label"), "Red").unwrap();
    let have = glint_model::marks::default_labels();
    let source = source(&dir, vec![tagged(&own, &["g"]), tagged(&new, &["g"])]);

    let planned = wait(plan(&source, have.clone())).unwrap();
    assert_eq!(planned.plan.source, dir.join("filetags.json").to_str().unwrap());
    assert!(planned.plan.items.iter().all(|item| item.at == At::Here));
    // Planning wrote nothing.
    assert!(std::fs::read(stream(&new, ":glint.label")).is_err());

    let report = wait(import_apply(planned.plan, Channel::new(|_| Ok(())))).unwrap();
    assert_eq!(report.marked, 2, "{report:?}");
    let label = |file: &Path| {
        std::fs::read_to_string(stream(file, ":glint.label"))
            .unwrap()
            .trim_end()
            .to_owned()
    };
    assert_eq!(label(&own), "Red");
    assert_eq!(label(&new), "Garden");
    // What Files wrote is as it was.
    assert_eq!(std::fs::read_to_string(stream(&new, ":files")).unwrap(), "g,b");

    // A second import finds nothing left to do.
    let again = wait(plan(&source, have)).unwrap();
    let report = wait(import_apply(again.plan, Channel::new(|_| Ok(())))).unwrap();
    assert_eq!(report.touched().count(), 0, "{report:?}");
}

#[test]
fn what_is_on_a_missing_drive_waits() {
    let dir = Dir::new("away");
    let letter = ('D'..='Z')
        .rev()
        .find(|letter| std::fs::metadata(format!(r"{letter}:\")).is_err())
        .unwrap();
    let path = format!(r"{letter}:\Photos\a.jpg");
    let planned = wait(plan(&source(&dir, vec![tagged(Path::new(&path), &["g"])]), Vec::new())).unwrap();
    assert_eq!(planned.plan.items[0].at, At::Away);
    assert_eq!(planned.plan.items[0].path, path);
}

#[test]
fn without_the_list_the_labels_still_come() {
    let dir = Dir::new("labels");
    let mut source = source(&dir, Vec::new());
    source.tagged = Err("no".into());
    let have = vec![Label {
        name: "Garden".into(),
        color: 7,
        was: Vec::new(),
    }];
    let planned = wait(plan(&source, have)).unwrap();
    assert_eq!(planned.plan.items, []);
    let labels: Vec<_> = planned
        .plan
        .labels
        .iter()
        .map(|label| (label.to.as_str(), label.new))
        .collect();
    assert_eq!(
        labels,
        [("Garden", false), ("Bills", true)],
        "one that is there keeps its color"
    );
}

/// A disk that spins up, or a share that wakes: silent when the items are looked at, there when Glint looks.
#[test]
fn a_drive_that_answers_late_is_asked_again() {
    let dir = Dir::new("late");
    let (still, no_more) = (dir.file("still.txt", "x"), dir.file("no more.txt", "x"));
    std::fs::write(stream(&still, ":files"), "g").unwrap();
    let source = source(&dir, vec![tagged(&still, &["g"]), tagged(&no_more, &["g"])]);
    let silent = |tagged: Vec<Tagged>| Followed {
        silent: tagged.iter().filter_map(|item| root_of(&item.path)).collect(),
        tagged,
        moved: 0,
        no_longer: 0,
        not_found: 0,
    };

    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    let late = move |tagged| match count.fetch_add(1, Ordering::Relaxed) {
        0 => silent(tagged),
        _ => follow(tagged),
    };
    let planned = wait(plan_with(&source, Vec::new(), late)).unwrap();
    let paths: Vec<_> = planned.plan.items.iter().map(|item| item.path.clone()).collect();
    assert_eq!(paths, [still.to_str().unwrap()]);
    assert_eq!((planned.no_longer, asked.load(Ordering::Relaxed)), (1, 2));

    // Silent for us and there for Glint, again and again: nothing is marked that nobody looked at.
    let planned = wait(plan_with(&source, Vec::new(), silent)).unwrap();
    assert_eq!(planned.plan.items, []);
    assert_eq!(planned.not_found, 2);
}
