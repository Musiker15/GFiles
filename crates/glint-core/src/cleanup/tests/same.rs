//! Tests of the search for files with the same content.

use super::super::same::{Closed, compare};
use super::*;
use std::io::Write as _;
use std::os::windows::fs::OpenOptionsExt;

impl Scratch {
    fn write(&self, path: &str, bytes: &[u8]) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn at(&self, path: &str) -> PathBuf {
        self.0.join(path.replace('/', "\\"))
    }

    /// The groups of identical files here, each by its paths.
    fn same_with(&self, options: &ScanOptions) -> (Report, Vec<Vec<String>>) {
        let run = Run::default();
        let report = find_same(&self.root(), options, &run, false, &Reporter::none()).unwrap();
        let mut groups: Vec<Vec<String>> = Vec::new();
        let mut last = "";
        for (path, item) in self.listed(&report).into_iter().zip(&report.items) {
            if item.kind != last {
                groups.push(Vec::new());
                last = &item.kind;
            }
            groups.last_mut().unwrap().push(path);
        }
        (report, groups)
    }

    fn same(&self) -> Vec<Vec<String>> {
        self.same_with(&ScanOptions::default()).1
    }
}

/// `len` bytes that begin and end alike whatever `middle` is.
fn long(len: usize, middle: u8) -> Vec<u8> {
    let mut bytes = vec![b'x'; len];
    bytes[len / 2] = middle;
    bytes
}

#[test]
fn files_with_the_same_content_are_a_group_whatever_their_names() {
    if !have_fd() {
        return;
    }
    let dir = Scratch::new("same-content");
    dir.write("a/photo.jpg", &long(90_000, 1));
    dir.write("b/copy of it.jpg", &long(90_000, 1));
    dir.write("b/c/third.bin", &long(90_000, 1));
    // The same length and the same ends, but not the same file.
    dir.write("a/other.jpg", &long(90_000, 2));
    // Two big ones free less than three of the others, and more than two small ones.
    dir.write("big 1.iso", &long(150_000, 3));
    dir.write("big 2.iso", &long(150_000, 3));
    dir.write("note.txt", b"hello");
    dir.write("a/note (2).txt", b"hello");
    dir.write("a/jello.txt", b"jello");
    let (report, groups) = dir.same_with(&ScanOptions::default());
    assert_eq!(
        groups,
        [
            vec!["a/photo.jpg", "b/c/third.bin", "b/copy of it.jpg"],
            vec!["big 1.iso", "big 2.iso"],
            vec!["a/note (2).txt", "note.txt"],
        ]
    );
    assert_eq!(report.total, 3 * 90_000 + 2 * 150_000 + 10);
    assert_eq!((report.more, report.held), (0, 0));
    assert!(report.items.iter().all(|item| item.date > 0 && item.made > 0));
}

#[test]
fn what_frees_nothing_or_is_needed_where_it_is_is_no_duplicate() {
    if !have_fd() {
        return;
    }
    let dir = Scratch::new("same-not");
    let twice = |a: &str, b: &str, bytes: &[u8]| {
        dir.write(a, bytes);
        dir.write(b, bytes);
    };
    twice("empty 1.txt", "empty 2.txt", b"");
    // One file with two names.
    dir.write("linked.txt", b"one file");
    fs::hard_link(dir.at("linked.txt"), dir.at("its other name.txt")).unwrap();
    dir.write("a copy of it.txt", b"one file");
    // Windows' own files and what is in the Recycle Bin.
    twice("system 1.dat", "system 2.dat", b"Windows needs it");
    for name in ["system 1.dat", "system 2.dat"] {
        glint_win::files::set_attributes(&dir.at(name), 0x4).unwrap();
    }
    twice("$Recycle.Bin/a.txt", "$Recycle.Bin/b.txt", b"thrown away");
    twice("AppData/Roaming/a.dat", "AppData/Roaming/b.dat", b"a program's");
    twice("Program Files/a.dll", "Program Files/b.dll", b"a program's too");
    dir.put("web/package.json", 1);
    twice(
        "web/node_modules/a/LICENSE",
        "web/node_modules/b/LICENSE",
        b"free to use",
    );
    // A folder with a password, and the encrypted files in it.
    let [header, copy] = LOCKED_FOLDERS_HOLD;
    twice(&format!("secret/{header}"), &format!("secret/{copy}"), b"the key");
    twice("secret/files/a", "secret/files/b", b"encrypted");
    // Files that aren't on this disk.
    twice("cloud/a.mp4", "cloud/b.mp4", b"online only");
    for name in ["cloud/a.mp4", "cloud/b.mp4"] {
        glint_win::files::set_attributes(&dir.at(name), 0x1000).unwrap();
    }
    assert_eq!(dir.same(), Vec::<Vec<String>>::new());
    // Looking in such a folder itself was asked for.
    twice("Program Files/tool/x.txt", "Program Files/tool/y.txt", b"mine");
    let inside = Scratch(dir.at("Program Files"));
    assert_eq!(inside.same(), [["a.dll", "b.dll"], ["tool/x.txt", "tool/y.txt"]]);
}

#[test]
fn doubles_in_a_programs_own_folder_arent_offered() {
    if !have_fd() {
        return;
    }
    let dir = Scratch::new("same-programs");
    // It is told by its uninstaller, wherever it was installed.
    dir.write("games/chess/unins000.exe", b"takes it away");
    dir.write("games/chess/en/board.png", b"a board");
    dir.write("games/chess/de/board.png", b"a board");
    assert_eq!(dir.same(), Vec::<Vec<String>>::new());
    // One's own copy of it is beside none.
    dir.write("pictures/board.png", b"a board");
    assert_eq!(dir.same(), Vec::<Vec<String>>::new());
    dir.write("pictures/the same.png", b"a board");
    assert_eq!(dir.same(), [["pictures/board.png", "pictures/the same.png"]]);
    // Looking in the program's folder itself was asked for.
    let inside = Scratch(dir.at("games/chess"));
    assert_eq!(inside.same(), [["de/board.png", "en/board.png"]]);
    // What the program was built into stays as a whole there too.
    inside.write("web/package.json", b"{}");
    inside.write("web/dist/board.png", b"a board");
    assert_eq!(inside.same(), [["de/board.png", "en/board.png"]]);
}

#[test]
fn what_is_kept_out_isnt_compared() {
    if !have_fd() {
        return;
    }
    let dir = Scratch::new("same-kept");
    dir.write("a.txt", b"hello");
    dir.write("sub/b.txt", b"hello");
    let options = ScanOptions {
        keep: vec![dir.at("sub").to_string_lossy().into_owned()],
        ..ScanOptions::default()
    };
    assert_eq!(dir.same().len(), 1);
    assert_eq!(dir.same_with(&options).1, Vec::<Vec<String>>::new());
    let untouched = ScanOptions {
        untouched_for: Some(60_000),
        ..ScanOptions::default()
    };
    assert_eq!(dir.same_with(&untouched).1, Vec::<Vec<String>>::new());
}

#[test]
fn a_long_list_ends_after_a_whole_group() {
    if !have_fd() {
        return;
    }
    let dir = Scratch::new("same-limit");
    for (name, bytes) in [("a", 400), ("b", 300), ("c", 200)] {
        for n in 1..=3 {
            dir.put(&format!("{name}{n}"), bytes);
        }
    }
    let listed = |limit| {
        let (report, groups) = dir.same_with(&ScanOptions {
            limit,
            ..ScanOptions::default()
        });
        (groups.iter().map(Vec::len).collect::<Vec<_>>(), report.more)
    };
    assert_eq!(listed(9), (vec![3, 3, 3], 0));
    assert_eq!(listed(8), (vec![3, 3], 3));
    assert_eq!(listed(3), (vec![3], 6));
    // One group that is too long by itself is cut.
    assert_eq!(listed(2), (vec![2], 7));
}

#[test]
fn a_file_that_cannot_be_read_is_counted_and_no_duplicate() {
    if !have_fd() {
        return;
    }
    let dir = Scratch::new("same-held");
    for name in ["a", "b", "c"] {
        dir.put(name, 500);
    }
    let _held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(dir.at("b"))
        .unwrap();
    let (report, groups) = dir.same_with(&ScanOptions::default());
    assert_eq!(groups, [["a", "c"]]);
    assert_eq!(report.held_paths, [dir.at("b").to_string_lossy()]);
}

#[test]
fn comparing_stops_when_it_is_told_to() {
    if !have_fd() {
        return;
    }
    let dir = Scratch::new("same-stop");
    dir.put("a", 500);
    dir.put("b", 500);
    let (sender, updates) = std::sync::mpsc::channel();
    let run = Run::default();
    let progress = Reporter::new(sender);
    find_same(&dir.root(), &ScanOptions::default(), &run, false, &progress).unwrap();
    let mut phases: Vec<Phase> = updates.try_iter().map(|update| update.phase).collect();
    // A slow PC hears of a phase more than once.
    phases.dedup();
    assert_eq!(phases, [Phase::Searching, Phase::Comparing, Phase::Done]);
    run.stop.store(true, Ordering::SeqCst);
    let stopped = find_same(&dir.root(), &ScanOptions::default(), &run, false, &progress);
    assert!(matches!(stopped, Err(Error::Cancelled)));
}

#[test]
fn a_folder_that_is_only_shown_here_isnt_read() {
    let _set = crate::fsx::SET_BY_TESTS.lock().unwrap_or_else(PoisonError::into_inner);
    let dir = Scratch::new("same-shown");
    dir.put("open/a", 500);
    dir.put("open/b", 500);
    let shown = [dir.at("open").to_string_lossy().into_owned()];
    crate::fsx::set_locked_folders(&shown);
    let run = Run::default();
    let asked = find_same(&shown[0], &ScanOptions::default(), &run, false, &Reporter::none());
    let above = have_fd().then(|| dir.same());
    crate::fsx::set_locked_folders(&[]);
    assert!(matches!(asked, Err(Error::OnlyShown)));
    assert_eq!(above.unwrap_or_default(), Vec::<Vec<String>>::new());
}

/// The index spells a path as the disk does, whatever was asked for.
#[test]
fn build_output_is_left_out_however_the_folder_is_spelled() {
    let dir = Scratch::new("same-case");
    dir.put("web/package.json", 1);
    dir.put("web/node_modules/a/LICENSE", 1);
    let packages = dir.at("web/node_modules/a");
    for root in [dir.root(), dir.root().to_uppercase(), format!("{}\\", dir.root())] {
        let mut closed = Closed::below(&root);
        assert!(closed.has(&packages), "{root}");
        assert!(!closed.has(&dir.at("web")), "{root}");
    }
    // Looked in itself, it isn't left out.
    let root = dir.at("web/node_modules").to_string_lossy().to_uppercase();
    assert!(!Closed::below(&root).has(&packages));
}

#[test]
fn a_file_with_two_ways_to_it_is_one_file() {
    let dir = Scratch::new("same-ways");
    dir.write("real/a.txt", b"only once");
    junction(&dir.at("link"), &dir.at("real"));
    let paths = ["real/a.txt", "link/a.txt"].map(|path| dir.at(path).to_string_lossy().into_owned());
    let groups = |paths: &[String]| {
        let run = Run::default();
        let (groups, held) = compare(paths.to_vec(), &ScanOptions::default(), &run, &Reporter::none()).unwrap();
        assert_eq!(held, Vec::<String>::new());
        groups.len()
    };
    assert_eq!(groups(&paths), 0);
    dir.write("b.txt", b"only once");
    let another = dir.at("b.txt").to_string_lossy().into_owned();
    assert_eq!(groups(&[&paths[..], &[another]].concat()), 1);
}

/// The one that stays has to be there, as it was found: otherwise the last one would go.
#[test]
fn only_what_is_still_spare_may_go() {
    if !have_fd() {
        return;
    }
    let dir = Scratch::new("same-spare");
    let spare = |change: &dyn Fn()| {
        for name in ["a", "b", "c"] {
            let _ = fs::remove_file(dir.at(name));
            dir.write(name, b"the same");
        }
        let (report, _) = dir.same_with(&ScanOptions::default());
        let [a, b, c] = &report.items[..] else {
            panic!("{report:?}")
        };
        change();
        let group = Spare {
            going: vec![a.clone(), b.clone()],
            staying: vec![c.clone()],
        };
        let may = crate::host::async_runtime::block_on(still_spare(vec![group, Spare::default()])).unwrap();
        may.iter().map(|path| path.chars().last().unwrap()).collect::<String>()
    };
    let touch = |name: &str| {
        let later = SystemTime::now() + std::time::Duration::from_secs(5);
        let file = fs::OpenOptions::new().write(true).open(dir.at(name)).unwrap();
        file.set_modified(later).unwrap();
    };
    assert_eq!(spare(&|| {}), "ab");
    assert_eq!(spare(&|| fs::remove_file(dir.at("c")).unwrap()), "");
    assert_eq!(spare(&|| touch("c")), "");
    assert_eq!(spare(&|| dir.write("c", b"another")), "");
    // Another content of the same length, and its date put back.
    let rewrite = |name: &str, bytes: &[u8]| {
        let date = fs::metadata(dir.at(name)).unwrap().modified().unwrap();
        // The clock that dates files ticks every few milliseconds.
        std::thread::sleep(std::time::Duration::from_millis(30));
        let mut file = fs::OpenOptions::new().write(true).open(dir.at(name)).unwrap();
        file.write_all(bytes).unwrap();
        file.set_modified(date).unwrap();
    };
    assert_eq!(spare(&|| rewrite("c", b"the lame")), "");
    assert_eq!(spare(&|| rewrite("a", b"the lame")), "b");
    assert_eq!(spare(&|| rewrite("c", b"the same and more")), "");
    // OneDrive took it off this disk.
    let online = |name: &str| glint_win::files::set_attributes(&dir.at(name), 0x1000).unwrap();
    assert_eq!(spare(&|| online("c")), "");
    // One that was changed since isn't spare any more.
    assert_eq!(spare(&|| touch("a")), "b");
}

/// A folder that became a link to the other one meanwhile: the file that stays would be the one that goes.
#[test]
fn a_file_isnt_its_own_double() {
    if !have_fd() {
        return;
    }
    let dir = Scratch::new("same-itself");
    dir.write("one/x.jpg", b"a picture");
    fs::create_dir_all(dir.at("two")).unwrap();
    fs::copy(dir.at("one/x.jpg"), dir.at("two/x.jpg")).unwrap();
    let (report, _) = dir.same_with(&ScanOptions::default());
    let [one, two] = &report.items[..] else {
        panic!("{report:?}")
    };
    let may = || {
        let group = Spare {
            going: vec![one.clone()],
            staying: vec![two.clone()],
        };
        crate::host::async_runtime::block_on(still_spare(vec![group])).unwrap()
    };
    assert_eq!(may(), std::slice::from_ref(&one.path));
    fs::remove_dir_all(dir.at("two")).unwrap();
    junction(&dir.at("two"), &dir.at("one"));
    assert_eq!(may(), Vec::<String>::new());
}

/// One that stays as it was is enough, and without one nothing goes.
#[test]
fn one_that_stays_is_enough() {
    if !have_fd() {
        return;
    }
    let dir = Scratch::new("same-enough");
    for name in ["a", "b", "c"] {
        dir.write(name, b"the same");
    }
    let (report, _) = dir.same_with(&ScanOptions::default());
    fs::remove_file(dir.at("c")).unwrap();
    let may = |staying: &[Found]| {
        let group = Spare {
            going: vec![report.items[0].clone()],
            staying: staying.to_vec(),
        };
        crate::host::async_runtime::block_on(still_spare(vec![group]))
            .unwrap()
            .len()
    };
    assert_eq!(may(&report.items[1..]), 1);
    assert_eq!(may(&report.items[2..]), 0);
    assert_eq!(may(&[]), 0);
}
