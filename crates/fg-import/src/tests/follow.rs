use super::Dir;
use crate::Tagged;
use crate::follow::{follow, number_of};
use std::path::{Path, PathBuf};

const GARDEN: &str = "11111111-aaaa-4aaa-8aaa-111111111111";
const BILLS: &str = "22222222-bbbb-4bbb-8bbb-222222222222";

/// Tags `path` as Files does.
fn tag(path: &Path, uids: &str) {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":files");
    std::fs::write(stream, uids).unwrap();
}

fn listed(path: &Path, id: Option<u64>, uids: &[&str]) -> Tagged {
    Tagged {
        path: path.into(),
        id,
        uids: uids.iter().map(ToString::to_string).collect(),
    }
}

fn paths(tagged: &[Tagged]) -> Vec<PathBuf> {
    tagged.iter().map(|item| item.path.clone()).collect()
}

#[test]
fn the_stream_at_the_file_wins_over_the_list() {
    let dir = Dir::new("stream");
    let file = dir.file("a.txt", "x");
    tag(&file, &format!("{BILLS}, {GARDEN},"));
    let followed = follow(vec![listed(&file, None, &[GARDEN])]);
    assert_eq!(followed.tagged, [listed(&file, None, &[BILLS, GARDEN])]);
    assert_eq!(followed.no_longer, 0);
}

#[test]
fn a_file_without_the_stream_is_no_longer_tagged() {
    let dir = Dir::new("without");
    let never = dir.file("never.txt", "x");
    let empty = dir.file("empty.txt", "x");
    tag(&empty, "");
    let followed = follow(vec![listed(&never, None, &[GARDEN]), listed(&empty, None, &[GARDEN])]);
    assert_eq!(followed.tagged, []);
    assert_eq!(followed.no_longer, 2);
}

#[test]
fn a_tagged_folder_is_read_like_a_file() {
    let dir = Dir::new("folder");
    let folder = dir.join("Bücher [2]");
    std::fs::create_dir(&folder).unwrap();
    tag(&folder, GARDEN);
    let followed = follow(vec![listed(&folder, None, &[BILLS])]);
    assert_eq!(followed.tagged, [listed(&folder, None, &[GARDEN])]);
}

#[test]
fn a_file_moved_elsewhere_on_its_drive_is_found_by_its_number() {
    let dir = Dir::new("moved");
    let (old, new) = (dir.join("old.txt"), dir.join(r"sub\Größe.txt"));
    dir.file("old.txt", "x");
    tag(&old, GARDEN);
    let id = number_of(&old);
    assert!(id.is_some());
    std::fs::create_dir(dir.join("sub")).unwrap();
    std::fs::rename(&old, &new).unwrap();
    let followed = follow(vec![listed(&old, id, &[GARDEN])]);
    assert_eq!(followed.tagged.len(), 1);
    // Windows may spell the folders above in another way (short names in %TEMP%), so the file itself is compared.
    let found = &followed.tagged[0].path;
    assert_eq!(found.file_name(), new.file_name());
    assert_eq!(number_of(found), id);
}

#[test]
fn another_file_with_the_old_number_is_not_marked() {
    let dir = Dir::new("other");
    let gone = dir.join("gone.txt");
    // What has the number now: one file without a tag, and one with a tag Files doesn't list for the old one.
    let plain = dir.file("plain.txt", "x");
    let tagged = dir.file("tagged.txt", "x");
    tag(&tagged, BILLS);
    let items = vec![
        listed(&gone, number_of(&plain), &[GARDEN]),
        listed(&dir.join("gone too.txt"), number_of(&tagged), &[GARDEN]),
        listed(&dir.join("no number.txt"), None, &[GARDEN]),
        listed(&dir.join("odd number.txt"), Some(u64::MAX), &[GARDEN]),
    ];
    let followed = follow(items);
    assert_eq!(followed.tagged, [], "a file saved there later would get the tag");
    assert_eq!((followed.not_found, followed.no_longer), (4, 0));
}

#[test]
fn what_is_on_a_drive_that_is_not_there_stays_as_listed() {
    let letter = ('D'..='Z')
        .rev()
        .find(|letter| std::fs::metadata(format!(r"{letter}:\")).is_err())
        .unwrap();
    let items = vec![
        listed(Path::new(&format!(r"{letter}:\Photos\a.jpg")), Some(5), &[GARDEN]),
        listed(Path::new(&format!(r"{letter}:\Photos\b.jpg")), None, &[BILLS]),
    ];
    let followed = follow(items.clone());
    assert_eq!(paths(&followed.tagged), paths(&items));
    assert_eq!(followed.silent.len(), 1);
}

#[test]
fn a_moved_file_is_found_though_another_has_its_old_path() {
    let dir = Dir::new("replaced");
    for (at, with) in [("none", None), ("empty", Some(""))] {
        let (old, new) = (dir.file(&format!("{at}.txt"), "x"), dir.join(format!("{at} moved.txt")));
        tag(&old, GARDEN);
        let id = number_of(&old);
        std::fs::rename(&old, &new).unwrap();
        std::fs::write(&old, "another").unwrap();
        if let Some(uids) = with {
            tag(&old, uids);
        }
        let followed = follow(vec![listed(&old, id, &[GARDEN])]);
        assert_eq!((followed.moved, followed.no_longer), (1, 0), "{at}");
        assert_eq!(followed.tagged[0].path.file_name(), new.file_name(), "{at}");
    }
}

/// Files has it under its old path and, by its number, under the new one.
#[test]
fn a_moved_file_that_is_listed_twice_counts_once() {
    let dir = Dir::new("twice");
    let (old, new) = (dir.file("old.txt", "x"), dir.join("new.txt"));
    tag(&old, GARDEN);
    let id = number_of(&old);
    std::fs::rename(&old, &new).unwrap();
    // As Windows spells it, which `%TEMP%` may not.
    let new = follow(vec![listed(&old, id, &[GARDEN])]).tagged.remove(0).path;
    let followed = follow(vec![listed(&old, id, &[GARDEN]), listed(&new, id, &[GARDEN])]);
    assert_eq!(paths(&followed.tagged), [new]);
}

#[test]
fn following_changes_no_file() {
    let dir = Dir::new("unchanged");
    let file = dir.file("a.txt", "x");
    tag(&file, GARDEN);
    let before = std::fs::metadata(&file).unwrap();
    let _ = follow(vec![listed(&file, number_of(&file), &[GARDEN])]);
    let after = std::fs::metadata(&file).unwrap();
    assert_eq!(before.modified().unwrap(), after.modified().unwrap());
    assert_eq!(before.len(), after.len());
    assert_eq!(std::fs::read_dir(&*dir).unwrap().count(), 1);
}
