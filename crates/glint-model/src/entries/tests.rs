//! Tests of the entries module.

use super::sort::entry_itself;
use crate::marks::{Label, Marks};
use crate::natural::trim_zeros;
use chrono::{Local, TimeZone};
use std::cmp::Ordering;
use std::collections::HashMap;

use super::*;
use crate::props::{PropId, PropOrder, PropValue};
use std::path::PathBuf;

mod filters;
mod marks;
mod query;

fn entry_with(name: &str, size: u64, modified: i64) -> FileEntry {
    let mut e = entry(name);
    e.size = size;
    e.modified = modified;
    e
}

fn names(list: &[FileEntry]) -> String {
    list.iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join(",")
}

const BY_NAME: Sort = Sort {
    key: SortKey::Name,
    desc: false,
};

fn sorted(list: &[FileEntry], sort: Sort, folders_first: bool, presorted: bool) -> Vec<FileEntry> {
    let folders = if folders_first { Folders::First } else { Folders::Mixed };
    sort_entries(list.to_vec(), sort, folders, presorted, None, None, None)
}

/// The order of names in ASCII, a byte at a time, and a key for it, written apart from the module's own to check them
/// against.
fn bytewise_cmp(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let (si, sj) = (i, j);
            while i < a.len() && a[i].is_ascii_digit() {
                i += 1;
            }
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let (na, nb) = (trim_zeros(&a[si..i]), trim_zeros(&b[sj..j]));
            let ord = na.len().cmp(&nb.len()).then_with(|| na.cmp(nb));
            if ord != Ordering::Equal {
                return ord;
            }
        } else {
            if a[i] != b[j] {
                return a[i].cmp(&b[j]);
            }
            i += 1;
            j += 1;
        }
    }
    (a.len() - i).cmp(&(b.len() - j))
}

fn bytewise_key(lower: &str) -> Vec<u8> {
    let bytes = lower.as_bytes();
    let mut key = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let run = bytes[i..]
            .iter()
            .position(u8::is_ascii_digit)
            .map_or(bytes.len(), |p| i + p);
        key.extend(bytes[i..run].iter().map(u8::to_ascii_lowercase));
        i = run;
        if i < bytes.len() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            let digits = trim_zeros(&bytes[start..i]);
            key.push(b'0');
            key.push(u8::try_from(digits.len()).unwrap_or(u8::MAX));
            key.extend_from_slice(digits);
        }
    }
    key
}

#[test]
fn an_archive_is_changed_where_it_is_a_file_on_disk_of_a_kind_that_can_be() {
    let archive = |path: &str, outer: &str| InArchive {
        path: Location::parse(path),
        outer: PathBuf::from(outer),
        format: "zip",
        entries: 1,
        cached: true,
        read_ms: 0.0,
    };
    let zip = archive("C:\\a\\x.zip", "C:\\a\\x.zip");
    assert!(zip.changeable());
    assert!(
        !archive("C:\\a\\x.zip\\in.zip", "C:\\a\\x.zip").changeable(),
        "in another one"
    );
    assert!(!archive("C:\\a\\x.docx", "C:\\a\\x.docx").changeable());

    let inside = |path: &str| zip.inside(Path::new(path));
    assert_eq!(inside("C:\\a\\x.zip").as_deref(), Some(""));
    assert_eq!(inside("c:\\A\\X.zip\\Docs\\b.txt").as_deref(), Some("Docs\\b.txt"));
    assert_eq!(inside("C:\\a\\x.zip2\\b.txt"), None);
    assert_eq!(inside("C:\\a"), None);
}

#[test]
fn natural_order_reads_digit_runs_as_numbers() {
    assert_eq!(natural_compare("img9", "img10"), Ordering::Less);
    assert_eq!(natural_compare("v1.10", "v1.9"), Ordering::Greater);
    assert_eq!(natural_compare("file02", "file2"), Ordering::Equal);
}

#[test]
fn natural_order_agrees_with_a_byte_at_a_time_on_tricky_names() {
    let names = [
        "",
        "0",
        "00",
        "000",
        "1",
        "01",
        "001",
        "2",
        "10",
        "a",
        "a0",
        "a00",
        "a1",
        "a01",
        "a2",
        "a10",
        "a1b",
        "a01b",
        "a1c",
        "a10b",
        "a9999999999999999999999",
        "a10000000000000000000000",
        "file2",
        "file02",
        "file10",
        "file2x",
        "file2.txt",
        "file10.txt",
        "file 2",
        "file-2",
        "file_2",
        "v1.9",
        "v1.10",
        "v1.010",
        "e1",
        "z",
        "1a",
        "1.5",
        "1.05",
        "0x10",
        "00x9",
        "a/b",
        "a\\b",
        "a b",
        "a  b",
    ];
    for a in names {
        for b in names {
            let want = bytewise_cmp(a, b);
            assert_eq!(natural_compare(a, b), want, "{a:?} against {b:?}");
            assert_eq!(
                bytewise_key(a).cmp(&bytewise_key(b)),
                want,
                "key of {a:?} against {b:?}"
            );
        }
    }
}

#[test]
fn natural_order_has_every_letter_in_its_place_whatever_its_case() {
    assert_eq!(natural_compare("é", "z"), Ordering::Less);
    assert_eq!(natural_compare("É1", "e2"), Ordering::Less);
    assert_eq!(natural_compare("B", "a"), Ordering::Greater);
    assert_eq!(natural_compare("z", "ملف"), Ordering::Less);
    assert_eq!(natural_compare("ملف 2", "ملف 10"), Ordering::Less);
    assert_eq!(natural_compare("a\u{1F600}2", "a\u{1F600}10"), Ordering::Less);
}

#[test]
fn details_fill_path_lower_and_ext() {
    let listing = [entry("b/"), entry("a.txt"), entry("c.md"), entry("B.txt")];
    let paths: Vec<&OsStr> = listing.iter().map(|e| e.path.as_os_str()).collect();
    assert_eq!(paths, ["C:\\x\\b", "C:\\x\\a.txt", "C:\\x\\c.md", "C:\\x\\B.txt"]);
    assert_eq!(listing[1].ext(), "txt");
    assert_eq!(listing[0].ext(), "");
    assert_eq!(listing[3].lower, "b.txt");
    assert_eq!(entry(".gitignore").ext(), "");
    assert_eq!(entry("archive.TAR.GZ").ext(), "gz");
    assert_eq!(entry("sub.d/").ext(), "", "folders have no extension");
}

#[test]
fn only_what_is_in_the_recycle_bin_has_an_original_path() {
    let deleted = FileEntry {
        path: r"C:\$Recycle.Bin\S-1-5-21\$RAB12CD.txt".into(),
        origin: Some(r"C:\docs".into()),
        ..entry("notes.txt")
    };
    assert_eq!(deleted.original_path(), Some(PathBuf::from(r"C:\docs\notes.txt")));
    assert_eq!(entry("notes.txt").original_path(), None);
}

#[test]
fn a_name_with_an_unpaired_surrogate_keeps_every_unit_in_its_path() {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    let units: Vec<u16> = "a"
        .encode_utf16()
        .chain([0xD800])
        .chain("b.TXT".encode_utf16())
        .collect();
    let raw = RawEntry {
        name: OsString::from_wide(&units),
        ..RawEntry::default()
    };
    let entry = with_details(raw, "C:\\x");
    let wanted: Vec<u16> = "C:\\x\\".encode_utf16().chain(units).collect();
    assert_eq!(entry.path.as_os_str().encode_wide().collect::<Vec<_>>(), wanted);
    assert_eq!(
        (entry.name.as_str(), entry.lower.as_str()),
        ("a\u{FFFD}b.TXT", "a\u{FFFD}b.txt")
    );
    assert_eq!(entry.ext(), "txt");
}

#[test]
fn a_folder_with_an_unpaired_surrogate_keeps_every_unit_in_its_entries_paths() {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    let folder: Vec<u16> = "C:\\d".encode_utf16().chain([0xDC00]).collect();
    let raw = RawEntry {
        name: "a.txt".into(),
        ..RawEntry::default()
    };
    let entry = with_details(raw, PathBuf::from(OsString::from_wide(&folder)));
    let wanted: Vec<u16> = folder.iter().copied().chain("\\a.txt".encode_utf16()).collect();
    assert_eq!(entry.path.as_os_str().encode_wide().collect::<Vec<_>>(), wanted);
}

#[test]
fn a_name_joins_its_folder_as_join_path_does() {
    for (folder, name) in [
        ("C:\\x", "a"),
        ("C:\\", "a"),
        ("/home", "me"),
        ("C:/x/", "b"),
        ("", "c"),
    ] {
        let raw = RawEntry {
            name: name.into(),
            ..RawEntry::default()
        };
        assert_eq!(
            with_details(raw, folder).path.as_os_str(),
            crate::paths::join_path(folder, name).as_str(),
            "{folder} and {name}"
        );
    }
}

/// A 100,000-name listing's details cost: heap allocations (counted by construction: `path` and `lower`, and the
/// old extension `String`) and time to fill in `path`, `lower` and the extension, against the old way (the
/// extension a `String` of its own). Prints the numbers.
#[test]
fn listing_details_cost_little() {
    let raws = |n: usize| -> Vec<RawEntry> {
        (0..n)
            .map(|i| RawEntry {
                name: if i % 10 == 0 {
                    format!("Folder {i}")
                } else {
                    format!("Report_{i}.PDF")
                }
                .into(),
                dir: i % 10 == 0,
                ..Default::default()
            })
            .collect()
    };
    let (mut old_best, mut new_best) = (f64::MAX, f64::MAX);
    let (mut old_allocs, mut new_allocs) = (0, 0);
    for _ in 0..5 {
        let input = raws(100_000);
        let start = std::time::Instant::now();
        let old: Vec<(FileEntry, String)> = input
            .into_iter()
            .map(|raw| {
                // What `with_details` did when `ext` was a String.
                let dir = raw.dir;
                let entry = with_details(raw, "C:/x");
                let ext = match entry.lower.rfind('.') {
                    Some(dot) if !dir && dot > 0 => entry.lower.get(dot + 1..).unwrap_or("").to_string(),
                    _ => String::new(),
                };
                (entry, ext)
            })
            .collect();
        old_best = old_best.min(start.elapsed().as_secs_f64() * 1000.0);
        old_allocs = old
            .iter()
            .map(|(e, x)| 2 + usize::from(!x.is_empty()) + usize::from(e.origin.is_some()))
            .sum::<usize>();
        drop(old);
        let input = raws(100_000);
        let start = std::time::Instant::now();
        let new: Vec<FileEntry> = input.into_iter().map(|raw| with_details(raw, "C:/x")).collect();
        new_best = new_best.min(start.elapsed().as_secs_f64() * 1000.0);
        new_allocs = new.iter().map(|e| 2 + usize::from(e.origin.is_some())).sum::<usize>();
        assert_eq!(new[1].ext(), "pdf");
    }
    println!(
        "100,000 entries: old way {old_allocs} allocations, {old_best:.1} ms; ext as an offset {new_allocs} allocations, {new_best:.1} ms (FileEntry is {} bytes)",
        size_of::<FileEntry>()
    );
    assert!(new_allocs < old_allocs);
}

fn the_listing() -> Vec<FileEntry> {
    vec![
        entry("b/"),
        entry_with("a.txt", 30, 3),
        entry_with("c.md", 10, 1),
        entry_with("B.txt", 20, 2),
    ]
}

#[test]
fn sorting_by_every_sort_key() {
    let presorted = sorted(&the_listing(), BY_NAME, true, false);
    assert_eq!(names(&presorted), "b,a.txt,B.txt,c.md");
    let again = presorted.clone();
    let pointer = presorted.as_ptr();
    let kept = sort_entries(presorted, BY_NAME, Folders::First, true, None, None, None);
    assert_eq!(kept.as_ptr(), pointer, "default view must not copy");
    assert_eq!(kept, again);
    let sort = |key, desc, first| names(&sorted(&again, Sort { key, desc }, first, true));
    assert_eq!(sort(SortKey::Name, true, true), "b,c.md,B.txt,a.txt");
    assert_eq!(sort(SortKey::Size, true, true), "b,a.txt,B.txt,c.md");
    assert_eq!(sort(SortKey::Modified, false, false), "b,c.md,B.txt,a.txt");
    assert_eq!(sort(SortKey::Type, false, true), "b,c.md,a.txt,B.txt");
    let folder_size = |e: &FileEntry| if e.dir { 100 } else { e.size };
    let by_size = sort_entries(
        again,
        Sort {
            key: SortKey::Size,
            desc: true,
        },
        Folders::First,
        true,
        Some(&folder_size),
        None,
        None,
    );
    assert_eq!(names(&by_size), "b,a.txt,B.txt,c.md");
}

#[test]
fn date_taken_is_when_a_photo_says_else_the_date_modified() {
    let shots = [
        entry_with("a.jpg", 0, 50),
        entry_with("b.jpg", 0, 10),
        entry_with("c.txt", 0, 30),
    ];
    let taken = Sort {
        key: SortKey::Taken,
        desc: false,
    };
    let five = |e: &FileEntry| (e.name == "a.jpg").then_some(5);
    let by = sort_entries(shots.to_vec(), taken, Folders::First, false, None, Some(&five), None);
    assert_eq!(names(&by), "a.jpg,b.jpg,c.txt");
    let desc = Sort {
        key: SortKey::Taken,
        desc: true,
    };
    let by = sort_entries(shots.to_vec(), desc, Folders::First, false, None, Some(&five), None);
    assert_eq!(names(&by), "c.txt,b.jpg,a.jpg");
}

#[test]
fn sorting_by_what_songs_and_photos_say() {
    let named = |names: &[&str]| -> Vec<FileEntry> {
        names
            .iter()
            .map(|n| {
                with_details(
                    RawEntry {
                        name: (*n).into(),
                        size: 1,
                        ..RawEntry::default()
                    },
                    "D:/music",
                )
            })
            .collect()
    };
    let facts = |width, height, duration, artist: &str| MediaFacts {
        width: Some(width),
        height: Some(height),
        duration: Some(duration),
        artist: Some(artist.into()),
        ..MediaFacts::default()
    };
    let songs = named(&["a.mp3", "b.mp3", "c.mp3"]);
    let said: HashMap<PathBuf, MediaFacts> = [
        (songs[0].path.clone(), facts(0, 0, 200.0, "Zed")),
        (songs[1].path.clone(), facts(0, 0, 90.0, "abba")),
        (songs[2].path.clone(), facts(0, 0, 300.0, "Muse")),
    ]
    .into_iter()
    .collect();
    let of = |e: &FileEntry| said.get(&e.path);
    let by = |key, desc| {
        let sorted = sort_entries(
            songs.clone(),
            Sort { key, desc },
            Folders::First,
            false,
            None,
            None,
            Some(&of),
        );
        sorted.iter().map(|e| e.name.clone()).collect::<Vec<_>>()
    };
    assert_eq!(by(SortKey::Duration, false), ["b.mp3", "a.mp3", "c.mp3"]);
    assert_eq!(
        by(SortKey::Artist, false),
        ["b.mp3", "c.mp3", "a.mp3"],
        "artists in any case"
    );
    assert_eq!(by(SortKey::Artist, true), ["a.mp3", "c.mp3", "b.mp3"]);
}

#[test]
fn sorting_by_dimensions_and_missing_facts() {
    let pictures = named_files(&["big.png", "small.png", "unread.png"]);
    let said: HashMap<String, MediaFacts> = [
        (
            "big.png".to_string(),
            MediaFacts {
                width: Some(4000),
                height: Some(3000),
                ..MediaFacts::default()
            },
        ),
        (
            "small.png".to_string(),
            MediaFacts {
                width: Some(800),
                height: Some(600),
                ..MediaFacts::default()
            },
        ),
    ]
    .into_iter()
    .collect();
    let of = |e: &FileEntry| said.get(&e.name);
    let by = |key, desc| {
        let sort = Sort { key, desc };
        names(&sort_entries(
            pictures.clone(),
            sort,
            Folders::First,
            false,
            None,
            None,
            Some(&of),
        ))
    };
    assert_eq!(by(SortKey::Dimensions, false), "unread.png,small.png,big.png");
    assert_eq!(by(SortKey::Dimensions, true), "big.png,small.png,unread.png");
    // Duration: nothing read sorts before everything (-1), and ties fall back to the name.
    assert_eq!(by(SortKey::Duration, false), "big.png,small.png,unread.png");
}

/// Every sort key. (The match makes a key added to `SortKey` fail to build here until it is listed, so that the test
/// of which sorts go by what files say asks it too.)
fn every_sort_key() -> Vec<SortKey> {
    use SortKey as K;
    let listed = |key: K| match key {
        K::Name
        | K::Modified
        | K::Taken
        | K::Type
        | K::Size
        | K::Dimensions
        | K::Duration
        | K::Artist
        | K::Album
        | K::Label
        | K::Tags
        | K::Comment
        | K::Created
        | K::Path
        | K::Origin
        | K::Sync
        | K::Property(_) => key,
    };
    vec![
        K::Name,
        K::Modified,
        K::Taken,
        K::Type,
        K::Size,
        K::Dimensions,
        K::Duration,
        K::Artist,
        K::Album,
        K::Label,
        K::Tags,
        K::Comment,
        K::Created,
        K::Path,
        K::Origin,
        K::Sync,
        K::Property(PropId::new("System.Author").expect("a property")),
    ]
    .into_iter()
    .map(listed)
    .collect()
}

/// Three photos whose dates taken, pixels, lengths, artists and albums each put them in another order than their
/// names and dates modified do, and what each says (by name).
fn three_said() -> (Vec<FileEntry>, HashMap<String, MediaFacts>) {
    let said = |taken, side, duration, artist: &str, album: &str| MediaFacts {
        taken: Some(taken),
        width: Some(side),
        height: Some(side),
        duration: Some(duration),
        artist: Some(artist.into()),
        album: Some(album.into()),
        ..MediaFacts::default()
    };
    let list = vec![
        entry_with("a.jpg", 1, 30),
        entry_with("b.jpg", 2, 20),
        entry_with("c.jpg", 3, 10),
    ];
    let facts = [
        ("a.jpg", said(300, 100, 30.0, "Zed", "Zulu")),
        ("b.jpg", said(100, 400, 10.0, "Muse", "alpha")),
        ("c.jpg", said(200, 200, 20.0, "abba", "Mid")),
    ]
    .into_iter()
    .map(|(name, facts)| (name.to_string(), facts))
    .collect();
    (list, facts)
}

/// The names of `list` in the order of `sort`, reading what each file says out of `said` the way the rows do.
fn order_reading(list: &[FileEntry], sort: Sort, said: Option<&HashMap<String, MediaFacts>>) -> String {
    let facts_of = said.map(|said| move |e: &FileEntry| said.get(&e.name));
    let taken_of = said.map(|said| move |e: &FileEntry| said.get(&e.name).and_then(|f| f.taken));
    let reads = Reads {
        size_of: None,
        taken_of: taken_of.as_ref().map(|f| -> &TakenOf { f }),
        facts_of: facts_of.as_ref().map(|f| -> &FactsOf { f }),
        marks: None,
        props: None,
    };
    let mut sorted = list.to_vec();
    sorted.sort_by(entry_order_by(
        sort,
        Folders::First,
        false,
        reads,
        entry_itself,
        by_name,
    ));
    names(&sorted)
}

#[test]
fn the_media_sorts_go_by_what_files_say_and_no_other_sort_does() {
    let (list, said) = three_said();
    // When each was taken (not modified), then the pixels, the length, the artist and the album (case ignored).
    let wanted = |key| match key {
        SortKey::Taken | SortKey::Duration | SortKey::Album => Some("b.jpg,c.jpg,a.jpg"),
        SortKey::Dimensions => Some("a.jpg,c.jpg,b.jpg"),
        SortKey::Artist => Some("c.jpg,b.jpg,a.jpg"),
        _ => None,
    };
    for key in every_sort_key() {
        let up = Sort { key, desc: false };
        let (read, unread) = (order_reading(&list, up, Some(&said)), order_reading(&list, up, None));
        assert_eq!(
            read != unread,
            crate::columns::MEDIA_SORTS.contains(&key),
            "{key:?}: {read} with what the files say, {unread} without"
        );
        if let Some(order) = wanted(key) {
            assert_eq!(read, order, "{key:?}");
            let down = order_reading(&list, Sort { key, desc: true }, Some(&said));
            assert_eq!(
                down,
                order.rsplit(',').collect::<Vec<_>>().join(","),
                "{key:?} descending"
            );
        }
    }
}

/// `n` songs whose artists and albums mix case, accents and numbers (every fifth names none), and what each says.
fn song() -> MediaFacts {
    MediaFacts {
        duration: Some(187.4),
        artist: Some("the beatles".into()),
        album: Some("abbey road".into()),
        ..MediaFacts::default()
    }
}

fn many_songs(n: usize) -> (Vec<FileEntry>, HashMap<String, MediaFacts>) {
    let artists = ["Zed", "abba", "Muse", "Élan", "muse", "Track 7", "Track 13", "elan"];
    let list: Vec<FileEntry> = (0..n).map(|i| entry(&format!("s{:05}.mp3", (i * 7919) % n))).collect();
    let said = list
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let facts = MediaFacts {
                artist: (i % 5 != 0).then(|| artists[i % artists.len()].to_string()),
                album: (i % 5 != 0).then(|| format!("Album {}", i % 17)),
                ..song()
            };
            (e.name.clone(), facts)
        })
        .collect();
    (list, said)
}

#[test]
fn a_sort_by_artist_or_album_reads_a_rows_facts_once_a_row_not_once_a_comparison() {
    let (list, said) = many_songs(1_000);
    for key in [SortKey::Artist, SortKey::Album] {
        let asked = std::cell::Cell::new(0usize);
        let of = |e: &FileEntry| {
            asked.set(asked.get() + 1);
            said.get(&e.name)
        };
        let reads = Reads {
            size_of: None,
            taken_of: None,
            facts_of: Some(&of),
            marks: None,
            props: None,
        };
        let mut sorted = list.clone();
        sorted.sort_by(entry_order_by(
            Sort { key, desc: false },
            Folders::Mixed,
            false,
            reads,
            entry_itself,
            by_name,
        ));
        assert_eq!(asked.get(), 1_000, "{key:?}: once a row");
        // In the order Windows compares the texts in, a song that names none first.
        let text = |e: &FileEntry| {
            let facts = said.get(&e.name);
            let named = facts.and_then(|f| match key {
                SortKey::Artist => f.artist.clone(),
                _ => f.album.clone(),
            });
            named.unwrap_or_default()
        };
        assert!(
            sorted.windows(2).all(
                |pair| crate::collate::compare_base_numeric(&text(&pair[0]), &text(&pair[1])) != Ordering::Greater
            ),
            "{key:?}"
        );
        assert_eq!(text(&sorted[0]), "", "{key:?}");
    }
}

#[test]
fn a_sort_by_size_or_date_taken_reads_a_rows_value_once_a_row_not_once_a_comparison() {
    let list: Vec<FileEntry> = (0..1_000)
        .map(|i| {
            let n = u64::try_from(i).unwrap_or(u64::MAX);
            entry_with(&format!("f{i:05}.jpg"), n * 37 % 500, i64::from(i))
        })
        .collect();
    let taken: HashMap<String, i64> = list.iter().map(|e| (e.name.clone(), -e.modified)).collect();

    let asked = std::cell::Cell::new(0usize);
    let size_of = |e: &FileEntry| {
        asked.set(asked.get() + 1);
        e.size
    };
    let reads = Reads {
        size_of: Some(&size_of),
        taken_of: None,
        facts_of: None,
        marks: None,
        props: None,
    };
    let mut sorted = list.clone();
    sorted.sort_by(entry_order_by(
        Sort {
            key: SortKey::Size,
            desc: false,
        },
        Folders::Mixed,
        false,
        reads,
        entry_itself,
        by_name,
    ));
    assert_eq!(asked.get(), 1_000, "size: once a row");
    assert!(sorted.windows(2).all(|pair| pair[0].size <= pair[1].size));

    asked.set(0);
    let taken_of = |e: &FileEntry| {
        asked.set(asked.get() + 1);
        taken.get(&e.name).copied()
    };
    let reads = Reads {
        size_of: None,
        taken_of: Some(&taken_of),
        facts_of: None,
        marks: None,
        props: None,
    };
    let mut sorted = list.clone();
    sorted.sort_by(entry_order_by(
        Sort {
            key: SortKey::Taken,
            desc: false,
        },
        Folders::Mixed,
        false,
        reads,
        entry_itself,
        by_name,
    ));
    assert_eq!(asked.get(), 1_000, "taken: once a row");
    assert!(
        sorted
            .windows(2)
            .all(|pair| taken[&pair[0].name] <= taken[&pair[1].name])
    );
}

#[test]
fn rows_that_share_an_empty_path_do_not_share_a_cached_value() {
    // Two rows with no path have no buffer to tell them apart, so the memo must not take them for one row.
    let mut big = entry_with("big.jpg", 20, 1);
    let mut small = entry_with("small.jpg", 10, 1);
    big.path = PathBuf::new();
    small.path = PathBuf::new();
    let size_of = |e: &FileEntry| e.size;
    let reads = Reads {
        size_of: Some(&size_of),
        taken_of: None,
        facts_of: None,
        marks: None,
        props: None,
    };
    let mut list = vec![big, small];
    list.sort_by(entry_order_by(
        Sort {
            key: SortKey::Size,
            desc: false,
        },
        Folders::Mixed,
        false,
        reads,
        entry_itself,
        by_name,
    ));
    assert_eq!(names(&list), "small.jpg,big.jpg");
}

/// Prints the milliseconds of 10,000 songs sorted by artist.
#[test]
#[ignore = "a measurement"]
fn how_long_ten_thousand_songs_take_to_sort_by_artist() {
    let (mut list, said) = many_songs(10_000);
    let of = |e: &FileEntry| said.get(&e.name);
    let reads = Reads {
        size_of: None,
        taken_of: None,
        facts_of: Some(&of),
        marks: None,
        props: None,
    };
    let cmp = entry_order_by(
        Sort {
            key: SortKey::Artist,
            desc: false,
        },
        Folders::Mixed,
        false,
        reads,
        entry_itself,
        by_name,
    );
    let start = std::time::Instant::now();
    list.sort_by(&cmp);
    println!("10,000 songs by artist: {} ms", start.elapsed().as_millis());
}

fn named_files(list: &[&str]) -> Vec<FileEntry> {
    list.iter().map(|n| entry_with(n, 1, 0)).collect()
}

#[test]
fn dual_pane_comparison() {
    let own = |size, modified| entry_with("a.txt", size, modified);
    assert_eq!(compare_entries(&own(10, 5000), None, None, None), DiffStatus::Unique);
    assert_eq!(
        compare_entries(&own(10, 8000), Some(&own(10, 5000)), None, None),
        DiffStatus::Newer
    );
    assert_eq!(
        compare_entries(&own(10, 5000), Some(&own(10, 8000)), None, None),
        DiffStatus::Older
    );
    assert_eq!(
        compare_entries(&own(20, 5000), Some(&own(10, 5000)), None, None),
        DiffStatus::Differ
    );
    assert_eq!(
        compare_entries(&own(10, 5000), Some(&own(10, 5500)), None, None),
        DiffStatus::Same
    );
    assert_eq!(
        compare_entries(&entry("sub/"), Some(&entry("sub/")), Some(100), Some(200)),
        DiffStatus::Differ
    );
    assert_eq!(
        compare_entries(&entry("sub/"), Some(&entry("sub/")), Some(100), Some(100)),
        DiffStatus::Same
    );
    assert_eq!(
        compare_entries(&entry("sub/"), Some(&entry("sub/")), None, Some(1)),
        DiffStatus::Same
    );
    assert_eq!(
        compare_entries(&entry("sub/"), Some(&own(1, 1)), None, None),
        DiffStatus::Unique
    );
}

/// Files' rule (`Win32StorageEnumerator.cs`): a hidden item needs hidden items on, and one of Windows' own the system
/// files as well; a dot in front counts by itself.
#[test]
fn shows_follows_files_for_every_combination() {
    for case in 0..64_u32 {
        let on = |bit: u32| (case >> bit) & 1 == 1;
        let (hidden, system, dot, show_hidden, show_system, show_dot) = (on(0), on(1), on(2), on(3), on(4), on(5));
        let mut item = entry_with(if dot { ".x" } else { "x" }, 1, 1);
        item.attrs = if hidden { attr::HIDDEN } else { 0 } | if system { attr::SYSTEM } else { 0 };
        let left_out = LeftOut {
            dot_files: !show_dot,
            system_files: !show_system,
        };
        let expected = (!hidden || (show_hidden && (!system || show_system))) && (!dot || show_dot);
        assert_eq!(shows(&item, show_hidden, left_out), expected, "{case:06b}");
    }
}

#[test]
fn an_entry_grows_by_eight_bytes_at_most() {
    // A folder of a hundred thousand holds as many of them: one more field is counted, not slipped in.
    assert!(size_of::<FileEntry>() <= 136 + 8, "{}", size_of::<FileEntry>());
    let raw = RawEntry {
        name: "a.txt".into(),
        created: 7,
        ..RawEntry::default()
    };
    assert_eq!(with_details(raw, "C:\\x").created, 7);
}

#[test]
fn files_first_and_mixed() {
    let list: Vec<FileEntry> = [("b", true), ("a.txt", false), ("d", true), ("c.txt", false)]
        .into_iter()
        .zip(1..)
        .map(|((name, dir), at)| FileEntry {
            modified: at,
            created: at,
            dir,
            ..entry(name)
        })
        .collect();
    for key in every_sort_key() {
        for desc in [false, true] {
            let is_dir = |folders| -> Vec<bool> {
                let list = sort_entries(list.clone(), Sort { key, desc }, folders, false, None, None, None);
                list.iter().map(|e| e.dir).collect()
            };
            assert_eq!(is_dir(Folders::First), [true, true, false, false], "{key:?} {desc}");
            assert_eq!(is_dir(Folders::Last), [false, false, true, true], "{key:?} {desc}");
        }
    }
    let mixed = |key, desc| {
        names(&sort_entries(
            list.clone(),
            Sort { key, desc },
            Folders::Mixed,
            false,
            None,
            None,
            None,
        ))
    };
    assert_eq!(mixed(SortKey::Name, false), "a.txt,b,c.txt,d");
    assert_eq!(mixed(SortKey::Created, true), "c.txt,d,a.txt,b");
}

/// `list` by `key`, up and down.
fn both_ways(list: &[FileEntry], key: SortKey, reads: Reads) -> [String; 2] {
    [false, true].map(|desc| {
        let mut list = list.to_vec();
        list.sort_by(entry_order_by(
            Sort { key, desc },
            Folders::First,
            false,
            reads,
            |e: &FileEntry| e,
            by_name,
        ));
        names(&list)
    })
}

#[test]
fn nothing_to_sort_by_comes_last_both_ways() {
    let made = |name: &str, created| FileEntry { created, ..entry(name) };
    let list = [made("none", 0), made("late", 9), made("early", 3), made("also none", 0)];
    assert_eq!(
        both_ways(&list, SortKey::Created, Reads::default()),
        ["early,late,also none,none", "late,early,also none,none"]
    );
    let from = |name: &str, folder: Option<&str>| FileEntry {
        origin: folder.map(PathBuf::from),
        ..entry(name)
    };
    let list = [from("x", None), from("y", Some(r"C:\b 10")), from("z", Some(r"C:\B 2"))];
    assert_eq!(both_ways(&list, SortKey::Origin, Reads::default()), ["z,y,x", "y,z,x"]);

    let pages = PropId::new("System.Document.PageCount").expect("a property");
    let kept: HashMap<&str, PropValue> = [
        ("nine", PropOrder::Number(9.)),
        ("ten", PropOrder::Number(10.)),
        ("odd", PropOrder::Number(f64::NAN)),
        ("text 10", PropOrder::Text),
        ("Text 9", PropOrder::Text),
    ]
    .map(|(name, order)| {
        (
            name,
            PropValue {
                text: name.into(),
                order,
            },
        )
    })
    .into();
    let said = |e: &FileEntry, id: PropId| (id == pages).then(|| kept.get(e.name.as_str())).flatten();
    let reads = Reads {
        props: Some(&said),
        ..Reads::default()
    };
    let list: Vec<FileEntry> = ["ten", "none", "text 10", "nine", "Text 9"].map(entry).into();
    assert_eq!(
        both_ways(&list, SortKey::Property(pages), reads),
        ["nine,ten,Text 9,text 10,none", "text 10,Text 9,ten,nine,none"]
    );
    // Sizes go by their bytes, and one that isn't known yet is behind them either way.
    let taken = |e: &FileEntry, _: PropId| -> Option<&'static PropValue> {
        static SIZES: std::sync::OnceLock<[PropValue; 3]> = std::sync::OnceLock::new();
        let sizes = SIZES.get_or_init(|| {
            let bytes = |bytes| PropValue {
                text: "".into(),
                order: PropOrder::Bytes(bytes),
            };
            let pending = PropValue {
                text: "\u{2026}".into(),
                order: PropOrder::Number(f64::NAN),
            };
            [bytes(900), bytes(1 << 40), pending]
        });
        let at = ["small", "big", "pending"].iter().position(|name| *name == e.name)?;
        sizes.get(at)
    };
    let sizes = Reads {
        props: Some(&taken),
        ..Reads::default()
    };
    let list: Vec<FileEntry> = ["pending", "big", "small"].map(entry).into();
    assert_eq!(
        both_ways(&list, SortKey::Property(pages), sizes),
        ["small,big,pending", "big,small,pending"]
    );
    // Before anything is read, the names' order stays.
    let list: Vec<FileEntry> = ["ten", "none", "text 10", "nine", "Text 9"].map(entry).into();
    let unread = both_ways(&list, SortKey::Property(pages), Reads::default());
    assert_eq!(unread[0], unread[1]);
}

#[test]
fn paths_sort_like_names() {
    let at = |path: &str| FileEntry {
        path: path.into(),
        ..entry("x")
    };
    let mut list = [at(r"C:\b\x10"), at(r"C:\B\x9"), at(r"C:\a\y"), at(r"C:\b 2\x")];
    list.sort_by(entry_order(
        Sort {
            key: SortKey::Path,
            desc: false,
        },
        Folders::First,
        false,
        None,
        None,
        None,
    ));
    let paths = list.map(|e| e.path.display().to_string());
    assert_eq!(paths, [r"C:\a\y", r"C:\b 2\x", r"C:\B\x9", r"C:\b\x10"]);

    let beyond_ascii = [r"C:\Zoë\é2", r"C:\Zoë\E10", r"C:\zoë\f", r"C:\Zoe\z"];
    let list = beyond_ascii.map(|path| FileEntry {
        origin: Some(path.into()),
        ..at(path)
    });
    let ordered = |key| {
        let mut list = list.to_vec();
        list.sort_by(entry_order(
            Sort { key, desc: false },
            Folders::First,
            false,
            None,
            None,
            None,
        ));
        list.into_iter()
            .map(|e| e.path.display().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(ordered(SortKey::Path), beyond_ascii);
    assert_eq!(ordered(SortKey::Origin), beyond_ascii);
}

#[test]
fn sync_goes_by_state() {
    let with = |name: &str, attrs| FileEntry { attrs, ..entry(name) };
    let list = [
        with("kept", attr::PINNED | attr::CLOUD),
        with("no cloud", 0),
        with("here", attr::CLOUD),
        with("online", attr::RECALL_ON_DATA_ACCESS),
        with("on its way", attr::CLOUD_PENDING),
    ];
    let ranks: Vec<Option<u8>> = list.iter().map(sync_rank).collect();
    assert_eq!(ranks, [Some(3), None, Some(2), Some(1), Some(0)]);
    assert_eq!(
        both_ways(&list, SortKey::Sync, Reads::default()),
        [
            "on its way,online,here,kept,no cloud",
            "kept,here,online,on its way,no cloud"
        ]
    );
}

#[test]
fn a_sort_is_read_back_from_its_text() {
    for key in every_sort_key() {
        let sort = Sort { key, desc: true };
        let text = serde_json::to_string(&sort).expect("it is written");
        assert_eq!(serde_json::from_str::<Sort>(&text).ok(), Some(sort), "{text}");
    }
    let text = |key| serde_json::to_string(&key).expect("it is written");
    assert_eq!(
        text(SortKey::Modified),
        r#""modified""#,
        "as Glint has always written it"
    );
    assert!(serde_json::from_str::<SortKey>(r#""bogus""#).is_err());
}
