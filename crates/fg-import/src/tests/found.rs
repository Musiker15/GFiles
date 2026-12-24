use super::{ALL, Dir, TAGS};
use crate::WindowLook;
use crate::found::read_with;
use crate::registry::Listed;
use crate::{Files, Tag, find};
use glint_model::store::Settings;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

const SETTINGS: &str = r"LocalState\settings\user_settings.json";

fn aged(path: &PathBuf, hours: u64) {
    std::fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(hours * 3600))
        .unwrap();
}

#[test]
fn the_newest_of_two_editions_is_taken() {
    let dir = Dir::new("editions");
    aged(&dir.file(&format!(r"FilesStable_1y0xx7n9077q4\{SETTINGS}"), "{}"), 5);
    aged(&dir.file(&format!(r"FilesPreview_1y0xx7n9077q4\{SETTINGS}"), "{}"), 2);
    aged(
        &dir.file(&format!(r"49306atecsolution.FilesUWP_et10x9a9vyk8t\{SETTINGS}"), "{}"),
        9,
    );
    let found = find(&dir).unwrap();
    assert_eq!(found.family, "FilesPreview_1y0xx7n9077q4");
    assert_eq!(
        found.settings,
        dir.join(r"FilesPreview_1y0xx7n9077q4\LocalState\settings")
    );
}

#[test]
fn a_folder_with_an_odd_name_is_no_package() {
    let dir = Dir::new("odd");
    for name in [
        "Files'; calc_1y0xx7n9077q4",
        "Files_1y0xx7n9077q4; calc",
        "Files_short",
        "Other_1y0xx7n9077q4",
        "Files",
    ] {
        dir.file(&format!(r"{name}\{SETTINGS}"), "{}");
    }
    assert_eq!(find(&dir), None);
}

#[test]
fn what_is_left_of_an_uninstalled_files_is_not_found() {
    let dir = Dir::new("left");
    std::fs::create_dir_all(dir.join(r"Files_1y0xx7n9077q4\LocalState")).unwrap();
    assert_eq!(find(&dir), None);
    assert_eq!(find(&dir.join("nowhere")), None);
}

/// A Files whose settings folder is `dir`.
fn files(dir: &Dir) -> Files {
    Files {
        family: "Files_1y0xx7n9077q4".into(),
        settings: dir.to_path_buf(),
    }
}

#[test]
fn colors_come_with_and_without_alpha() {
    let dir = Dir::new("colors");
    // Files writes a mark in front of some of its files.
    dir.file("filetags.json", format!("\u{feff}{TAGS}"));
    dir.file("user_settings.json", "\u{feff}{\"ShowHiddenItems\":true}");
    let source = read_with(&files(&dir), || Ok(Listed::default()));
    let tag = |uid: &str, name: &str, color| Tag {
        uid: uid.into(),
        name: name.into(),
        color,
    };
    assert_eq!(
        source.tags,
        [
            tag("11111111-aaaa-4aaa-8aaa-111111111111", "Garden", 0x0000_72BD),
            tag("22222222-bbbb-4bbb-8bbb-222222222222", "Bills", 0x00D9_5319),
        ]
    );
    assert_eq!(source.settings.unwrap()["ShowHiddenItems"], true);
}

#[test]
fn tags_nobody_changed_are_the_four_files_begins_with() {
    let dir = Dir::new("defaults");
    dir.file("user_settings.json", "{}");
    let names = |dir: &Dir| -> Vec<String> {
        let read = read_with(&files(dir), || Ok(Listed::default()));
        read.tags.into_iter().map(|tag| tag.name).collect()
    };
    assert_eq!(names(&dir), ["Home", "Work", "Photos", "Important"]);
    // Files does the same with a list where one has no id.
    dir.file(
        "filetags.json",
        r##"{"FileTagList":[{"TagName":"X","ColorString":"#000000","Uid":null}]}"##,
    );
    assert_eq!(names(&dir), ["Home", "Work", "Photos", "Important"]);
}

#[test]
fn a_broken_tag_list_falls_back_to_the_settings_alone() {
    let dir = Dir::new("broken");
    dir.file("filetags.json", r#"{"FileTagList":[{"TagNa"#);
    dir.file("user_settings.json", r#"{"ShowHiddenItems":true}"#);
    let source = read_with(&files(&dir), || Ok(Listed::default()));
    assert_eq!(source.tags, []);
    assert!(source.tagged.is_err());
    assert_eq!(source.settings.unwrap()["ShowHiddenItems"], true);
}

#[test]
fn broken_settings_leave_the_tags_and_are_not_taken_for_defaults() {
    let dir = Dir::new("settings");
    dir.file("filetags.json", TAGS);
    dir.file("user_settings.json", "[1, 2");
    let source = read_with(&files(&dir), || Ok(Listed::default()));
    assert_eq!(source.tags.len(), 2);
    assert_eq!(source.tagged, Ok(Vec::new()));
    assert_eq!(source.settings, None);
}

#[test]
fn a_list_windows_does_not_give_leaves_the_rest() {
    let dir = Dir::new("nolist");
    dir.file("filetags.json", TAGS);
    dir.file("user_settings.json", "{}");
    let source = read_with(&files(&dir), || Err("no".into()));
    assert_eq!(source.tags.len(), 2);
    assert_eq!(source.tagged, Err("no".into()));
    assert!(source.settings.is_some());
}

/// Needs Files installed. Prints numbers and the names of settings only: run it with `--ignored --nocapture`.
#[test]
#[ignore = "reads the Files of this PC"]
fn reads_the_files_of_this_pc() {
    let dir = Dir::new("real");
    let files = find(&crate::packages().unwrap()).expect("Files is installed");
    let read = crate::read(&files, &dir);
    println!("tags: {}", read.tags.len());
    println!("tagged: {:?}", read.tagged.as_ref().map(Vec::len));
    println!("settings: {:?}", read.settings.as_ref().map(serde_json::Map::len));
    let mapped = crate::map(
        &read.settings.unwrap_or_default(),
        &Settings::default(),
        &WindowLook::default(),
        ALL,
    );
    let groups: Vec<_> = mapped.changes.iter().map(|change| change.group).collect();
    let without: Vec<_> = mapped.without.iter().map(|without| &without.key).collect();
    println!("changes: {groups:?}\nwithout: {without:?}");
    assert!(read.tagged.is_ok());
    assert_eq!(std::fs::read_dir(&*dir).unwrap().count(), 0, "the export is gone again");
}
