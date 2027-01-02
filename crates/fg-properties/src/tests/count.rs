use super::Dir;
use crate::{Totals, count};
use std::cell::Cell;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

fn counted(paths: &[PathBuf]) -> Totals {
    count(paths, &AtomicBool::new(false), &|_| {}).unwrap()
}

#[test]
fn a_folder_is_counted_with_everything_in_it() {
    let dir = Dir::new("counted");
    dir.file("a.txt", [0; 10]);
    dir.file(r"one\b.txt", [0; 20]);
    dir.file(r"one\two\c.txt", vec![1; 5000]);
    let totals = counted(&[dir.to_path_buf()]);
    assert_eq!((totals.files, totals.folders, totals.size), (3, 2, 5030));
    assert_eq!(totals.unread, 0);
    // Of several items each one counts, the folders too.
    let apart = counted(&[dir.join("a.txt"), dir.join("one")]);
    assert_eq!((apart.files, apart.folders, apart.size), (3, 2, 5030));
}

#[test]
fn a_junction_back_to_its_folder_is_not_followed() {
    let dir = Dir::new("circle");
    dir.file("a.txt", [0; 10]);
    let back = dir.join("back");
    glint_win::files::make_junction(&back, &dir).unwrap();
    let totals = counted(&[dir.to_path_buf()]);
    assert_eq!((totals.files, totals.folders, totals.size), (1, 0, 10));
    // Asked about itself, it is what it leads to.
    assert_eq!(counted(&[back]).files, 1);
}

#[test]
fn long_paths_are_counted() {
    let dir = Dir::new("long");
    let deep = [&*"n".repeat(100); 4].join(r"\");
    dir.file(&format!(r"{deep}\a.txt"), [0; 7]);
    let totals = counted(&[dir.to_path_buf()]);
    assert_eq!((totals.files, totals.folders, totals.size), (1, 4, 7));
}

#[test]
fn a_folder_that_cannot_be_read_is_counted_as_unread() {
    let dir = Dir::new("unread");
    dir.file("a.txt", [0; 10]);
    let closed = dir.folder("closed");
    let user = std::env::var("USERNAME").unwrap();
    let icacls = |right: &str| {
        let done = std::process::Command::new("icacls")
            .arg(&closed)
            .args(
                [right, &format!("{user}:(RD)")]
                    .iter()
                    .take(if right == "/deny" { 2 } else { 1 }),
            )
            .args((right != "/deny").then_some(user.as_str()))
            .output()
            .unwrap();
        assert!(done.status.success(), "{done:?}");
    };
    icacls("/deny");
    let totals = counted(&[dir.to_path_buf()]);
    icacls("/remove:d");
    assert_eq!((totals.files, totals.folders, totals.unread), (1, 1, 1));
    assert_eq!(counted(&[dir.join("gone")]).unread, 1);
}

#[test]
fn a_count_that_is_stopped_gives_nothing() {
    let dir = Dir::new("stopped");
    dir.file("a.txt", [0; 10]);
    let said = Cell::new(false);
    let stopped = count(&[dir.to_path_buf()], &AtomicBool::new(true), &|_| said.set(true));
    assert_eq!((stopped, said.get()), (None, false));
    assert_eq!(count(&[dir.join("a.txt")], &AtomicBool::new(true), &|_| {}), None);
}

#[test]
#[ignore = "makes 100,000 files"]
fn counting_a_big_folder_keeps_up() {
    let dir = Dir::new("big");
    for folder in 0..1000 {
        let folder = dir.folder(&folder.to_string());
        for file in 0..100 {
            std::fs::File::create(folder.join(file.to_string())).unwrap();
        }
    }
    counted(&[dir.to_path_buf()]);
    let started = std::time::Instant::now();
    let totals = counted(&[dir.to_path_buf()]);
    let took = started.elapsed();
    assert_eq!((totals.files, totals.folders), (100_000, 1000));
    assert!(took < std::time::Duration::from_secs(2), "{took:?}");
    println!("{took:?}");
}

#[test]
fn a_file_in_a_chosen_folder_counts_once() {
    let dir = Dir::new("nested");
    let folder = dir.folder("one");
    let file = dir.file(r"one\two\a.txt", [0; 10]);
    let totals = counted(&[file, folder.clone(), dir.join(r"one\two"), dir.file("one.txt", [0; 5])]);
    assert_eq!((totals.files, totals.folders, totals.size), (2, 2, 15));
}

#[test]
fn a_file_with_two_names_takes_its_room_once() {
    let dir = Dir::new("names");
    dir.file("a.bin", vec![1; 50_000]);
    dir.folder("sub");
    let alone = counted(&[dir.to_path_buf()]);
    assert!(alone.on_disk >= 50_000, "{alone:?}");
    if std::fs::hard_link(dir.join("a.bin"), dir.join(r"sub\b.bin")).is_err() {
        // Not every drive has them.
        return;
    }
    let both = counted(&[dir.to_path_buf()]);
    assert_eq!((both.files, both.size, both.on_disk), (2, 100_000, alone.on_disk));
}

#[test]
fn a_folder_takes_what_its_files_say_of_themselves() {
    let dir = Dir::new("taken");
    // The smallest ones are in the drive's table of files, and take nothing beside it.
    for (name, size) in [("none", 0), ("tiny", 20), ("small", 3000), ("big", 70_001)] {
        dir.file(name, vec![1; size]);
    }
    let of = |name: &str| crate::about(&dir.join(name)).unwrap().on_disk.unwrap();
    let sum: u64 = ["none", "tiny", "small", "big"].map(of).iter().sum();
    assert_eq!(counted(&[dir.to_path_buf()]).on_disk, sum);
    assert_eq!(of("none"), 0);
    assert!(of("big") >= 70_001);
}
