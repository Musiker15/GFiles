use super::*;
use glint_model::entries::{Folders, RawEntry, attr, is_hidden, with_details};

#[test]
fn a_path_is_found_where_it_is_whichever_row_was_found_last() {
    let entries: Arc<[FileEntry]> = (0..50).map(|i| file(&format!("f{i:02}.txt"), 1, 1)).collect();
    let rows = Rows::identity(entries);
    assert_eq!(rows.position_of(Path::new("C:\\x\\f10.txt")), Some(10));
    // Beside the last one, either way, far from it, and not there at all.
    assert_eq!(rows.position_of(Path::new("C:\\x\\f11.txt")), Some(11));
    assert_eq!(rows.position_of(Path::new("C:\\x\\f10.txt")), Some(10));
    assert_eq!(rows.position_of(Path::new("C:\\x\\f49.txt")), Some(49));
    assert_eq!(rows.position_of(Path::new("C:\\x\\f00.txt")), Some(0));
    assert_eq!(rows.position_of(Path::new("C:\\x\\nope.txt")), None);
    assert_eq!(rows.position_of(Path::new("C:\\x\\f01.txt")), Some(1));
    // A copy, and rows in another order, answer the same.
    let copy = rows.clone();
    assert_eq!(copy.position_of(Path::new("C:\\x\\f02.txt")), Some(2));
    assert_eq!(Rows::empty().position_of(Path::new("C:\\x\\f00.txt")), None);
}

fn file(name: &str, size: u64, modified: i64) -> FileEntry {
    with_details(
        RawEntry {
            name: name.into(),
            size,
            modified,
            ..Default::default()
        },
        "C:\\x",
    )
}

fn folder(name: &str) -> FileEntry {
    with_details(
        RawEntry {
            name: name.into(),
            dir: true,
            attrs: attr::DIRECTORY,
            ..Default::default()
        },
        "C:\\x",
    )
}

fn hidden(name: &str) -> FileEntry {
    with_details(
        RawEntry {
            name: name.into(),
            attrs: attr::HIDDEN,
            ..Default::default()
        },
        "C:\\x",
    )
}

#[test]
fn the_rows_of_a_selection_come_in_display_order_few_or_many() {
    use crate::explorer::Selection;
    let entries: Arc<[FileEntry]> = Arc::from((0..40).map(|i| file(&format!("f{i:02}.txt"), i, 0)).collect::<Vec<_>>());
    // By size, biggest first: the display order is the listing's backwards.
    let spec = RowSpec {
        sort: Sort {
            key: SortKey::Size,
            desc: true,
        },
        ..RowSpec::default()
    };
    let rows = build_rows(&entries, &spec, 0);
    let names = |selection: &Selection| -> Vec<String> {
        rows.chosen(selection).iter().map(|entry| entry.name.clone()).collect()
    };
    assert_eq!(names(&Selection::of([])), Vec::<String>::new());
    // A few: each found by its own path, then put in the rows' order.
    let few = Selection::of(["C:\\x\\f03.txt", "C:\\x\\f30.txt", "C:\\x\\gone.txt"].map(Path::new));
    assert_eq!(names(&few), ["f30.txt", "f03.txt"]);
    // Many: one pass over the rows, which ends at the last of them.
    let paths: Vec<String> = (10..20).map(|i| format!("C:\\x\\f{i}.txt")).collect();
    let many = Selection::of(paths.iter().map(Path::new));
    let found = names(&many);
    assert_eq!(found.len(), 10);
    assert_eq!(found.first().map(String::as_str), Some("f19.txt"));
    assert_eq!(found.last().map(String::as_str), Some("f10.txt"));
}

/// A listing as the engine sends it: folders first, natural name order.
fn listing() -> Arc<[FileEntry]> {
    Arc::from(vec![
        folder("docs"),
        folder("src"),
        file("a2.txt", 30, 300),
        file("a10.txt", 10, 100),
        hidden(".secret"),
        file("zed.md", 20, 200),
    ])
}

fn names(rows: &Rows) -> Vec<String> {
    rows.iter().map(|e| e.name.clone()).collect()
}

#[test]
fn the_default_view_is_the_listing_itself_with_no_order_built() {
    let entries = listing();
    let spec = RowSpec {
        show_hidden: true,
        ..Default::default()
    };
    let rows = build_rows(&entries, &spec, 0);
    assert!(rows.is_identity());
    assert_eq!(rows.len(), 6);
    assert_eq!(rows.hidden, 0);
}

#[test]
fn a_closed_group_keeps_its_head_and_shows_none_of_its_items() {
    let more = [file("pic.jpg", 5, 50), file("pic2.jpg", 6, 60)];
    let entries: Arc<[FileEntry]> = listing().iter().cloned().chain(more).collect();
    let spec = |closed: &[&str]| RowSpec {
        group: Grouping {
            by: GroupBy::Kind,
            ..Grouping::default()
        },
        closed: Arc::new(closed.iter().map(ToString::to_string).collect()),
        ..RowSpec::default()
    };
    let open = build_rows(&entries, &spec(&[]), 0);
    let heads = |rows: &Rows| rows.groups().expect("groups").headers.clone();
    let labels: Vec<String> = heads(&open).into_iter().map(|head| head.label).collect();
    assert_eq!(labels.len(), 3, "{labels:?}");
    let all = names(&open);
    let rows = build_rows(&entries, &spec(&[&labels[1]]), 0);
    let (first, away) = (heads(&open)[1].first, heads(&open)[1].count);
    let mut left = all.clone();
    left.drain(first..first + away);
    assert_eq!(names(&rows), left);
    assert_eq!([rows.len(), rows.count()], [7 - away, 7]);
    assert_eq!([0, 1, 2].map(|group| rows.is_closed(group)), [false, true, false]);
    let every: Vec<String> = rows.all().iter().map(|entry| entry.name.clone()).collect();
    assert_eq!(every, all, "in the order they come back in");
    assert_eq!(heads(&rows)[1].count, away, "the head still counts them");
    // Each line leads to its row, each row to its line, and the closed head has the next one right under it.
    let layout = rows.groups().expect("groups");
    for (row, &line) in layout.line_of.iter().enumerate() {
        assert_eq!(rows.line(usize::try_from(line).unwrap()), Line::Row(row));
    }
    assert_eq!(rows.line_count(), rows.len() + 3);
    let heads_at: Vec<usize> = (0..rows.line_count())
        .filter(|&line| matches!(rows.line(line), Line::Header(..)))
        .collect();
    assert_eq!(heads_at[2], heads_at[1] + 1);
    // With all of them closed there is no row, and still something to show. A name no group has does nothing.
    let every: Vec<&str> = labels.iter().map(String::as_str).chain(["gone"]).collect();
    let none = build_rows(&entries, &spec(&every), 0);
    assert_eq!([none.len(), none.count(), none.line_count()], [0, 7, 3]);
    let around = none.closed_around(&HashSet::from(["C:\\x\\src".into()]));
    assert_eq!(around.into_iter().collect::<Vec<_>>(), labels[..1]);
}

#[test]
fn hidden_items_are_left_out_and_counted() {
    let rows = build_rows(&listing(), &RowSpec::default(), 0);
    assert_eq!(names(&rows), ["docs", "src", "a2.txt", "a10.txt", "zed.md"]);
    assert_eq!(rows.hidden, 1);
    assert!(!rows.is_identity());
}

/// Settings' "Folders first", on or off.
fn first_or_mixed(first: bool) -> Folders {
    if first { Folders::First } else { Folders::Mixed }
}

#[test]
fn the_engines_order_is_only_kept_for_folders_first() {
    let entries = listing();
    let rows = |folders| {
        let spec = RowSpec {
            folders,
            show_hidden: true,
            ..RowSpec::default()
        };
        build_rows(&entries, &spec, 0)
    };
    assert!(rows(Folders::First).is_identity());
    for folders in [Folders::Last, Folders::Mixed] {
        assert!(!rows(folders).is_identity(), "{folders:?}");
    }
    let last = rows(Folders::Last);
    let dirs: Vec<bool> = last.iter().map(|e| e.dir).collect();
    assert!(
        dirs.is_sorted() && dirs.contains(&true) && dirs.contains(&false),
        "files, then folders"
    );
}

#[test]
fn sorting_matches_sort_entries_which_the_web_list_used() {
    let entries = listing();
    for (key, desc, folders_first) in [
        (SortKey::Size, false, true),
        (SortKey::Size, true, true),
        (SortKey::Modified, true, false),
        (SortKey::Type, false, true),
        (SortKey::Name, true, true),
        (SortKey::Name, false, false),
    ] {
        let sort = Sort { key, desc };
        let spec = RowSpec {
            sort,
            folders: first_or_mixed(folders_first),
            show_hidden: true,
            ..Default::default()
        };
        let ours = names(&build_rows(&entries, &spec, 0));
        let theirs: Vec<String> =
            glint_model::entries::sort_entries(entries.to_vec(), sort, spec.folders, true, None, None, None)
                .into_iter()
                .map(|e| e.name)
                .collect();
        assert_eq!(ours, theirs, "{key:?} desc={desc} folders_first={folders_first}");
    }
}

#[test]
fn sort_by_size_descending_puts_folders_first_then_the_biggest() {
    let spec = RowSpec {
        sort: Sort {
            key: SortKey::Size,
            desc: true,
        },
        show_hidden: true,
        ..Default::default()
    };
    let rows = build_rows(&listing(), &spec, 0);
    assert_eq!(names(&rows), ["docs", "src", "a2.txt", "zed.md", "a10.txt", ".secret"]);
}

#[test]
fn the_filter_narrows_and_keeps_the_engines_order() {
    let spec = RowSpec {
        filter: "a".into(),
        show_hidden: true,
        ..Default::default()
    };
    let rows = build_rows(&listing(), &spec, 0);
    assert_eq!(names(&rows), ["a2.txt", "a10.txt"]);
    assert_eq!(rows.position_of(Path::new("C:\\x\\a10.txt")), Some(1));
    assert_eq!(rows.get(5), None);
}

#[test]
fn folders_sort_by_their_measured_size_and_one_with_none_comes_before_an_empty_one() {
    let entries: Arc<[FileEntry]> = Arc::from(vec![folder("big"), folder("none"), folder("empty"), folder("small")]);
    let sizes = RowSizes {
        version: 1,
        sizes: Arc::new(HashMap::from([
            ("big".to_string(), 9000),
            ("small".to_string(), 5),
            ("empty".to_string(), 0),
        ])),
    };
    let spec = RowSpec {
        sort: Sort {
            key: SortKey::Size,
            desc: false,
        },
        show_hidden: true,
        sizes: Some(sizes),
        ..Default::default()
    };
    assert_eq!(
        names(&build_rows(&entries, &spec, 0)),
        ["none", "empty", "small", "big"]
    );
    let descending = RowSpec {
        sort: Sort {
            key: SortKey::Size,
            desc: true,
        },
        ..spec.clone()
    };
    assert_eq!(
        names(&build_rows(&entries, &descending, 0)),
        ["big", "small", "empty", "none"]
    );
    // Without the sizes every folder is 0 and the engine's name order stays.
    let unmeasured = RowSpec { sizes: None, ..spec };
    assert_eq!(
        names(&build_rows(&entries, &unmeasured, 0)),
        ["big", "none", "empty", "small"]
    );
}

#[test]
fn grouping_by_size_puts_a_measured_folder_in_its_size_group() {
    let entries: Arc<[FileEntry]> = Arc::from(vec![folder("big"), folder("unmeasured"), file("a.txt", 20, 1)]);
    let spec = RowSpec {
        group: GroupBy::Size.into(),
        show_hidden: true,
        sizes: Some(RowSizes {
            version: 1,
            sizes: Arc::new(HashMap::from([("big".to_string(), 200 << 20)])),
        }),
        ..Default::default()
    };
    let rows = build_rows(&entries, &spec, 0);
    let labels: Vec<String> = rows
        .groups()
        .map(|g| g.headers.iter().map(|h| h.label.clone()).collect())
        .unwrap_or_default();
    assert!(
        labels.iter().any(|l| l == "Folders"),
        "{labels:?}: an unmeasured folder stays a plain folder"
    );
    assert!(labels.iter().any(|l| l.starts_with("Large")), "{labels:?}");
}

#[test]
fn grouping_orders_rows_group_by_group_with_headers() {
    let spec = RowSpec {
        group: GroupBy::Kind.into(),
        show_hidden: true,
        ..Default::default()
    };
    let rows = build_rows(&listing(), &spec, 0);
    let layout = rows.groups().map(|g| g.headers.len());
    assert!(
        layout.is_some_and(|n| n >= 2),
        "folders and documents/other make groups"
    );
    assert_eq!(rows.len(), 6);
    // Every row is on a line, and the lines hold one entry per row plus one per header.
    let groups = rows.groups().map(|g| (g.lines.len(), g.headers.len()));
    assert_eq!(groups.map(|(lines, headers)| lines - headers), Some(6));
}

fn labels_of(names: &[&str]) -> Arc<[glint_model::marks::Label]> {
    names
        .iter()
        .map(|name| glint_model::marks::Label {
            name: name.to_string(),
            color: 0,
            was: Vec::new(),
        })
        .collect()
}

fn marked_with(items: &[(&str, Option<&str>, &[&str])], labels: &[&str]) -> RowFileMarks {
    let map: HashMap<PathBuf, glint_model::marks::Marks> = items
        .iter()
        .map(|(name, label, tags)| {
            (
                PathBuf::from(format!("C:\\x\\{name}")),
                glint_model::marks::Marks {
                    label: label.map(String::from),
                    tags: tags.iter().map(ToString::to_string).collect(),
                    comment: None,
                },
            )
        })
        .collect();
    RowFileMarks {
        marks: Arc::new(map),
        labels: labels_of(labels),
    }
}

fn marks_listing() -> Arc<[FileEntry]> {
    Arc::from(vec![
        folder("dir"),
        file("a.txt", 1, 1),
        file("b.txt", 1, 1),
        file("c.txt", 1, 1),
        file("d.txt", 1, 1),
        file("report.txt", 1, 1),
    ])
}

fn sample_marks() -> RowFileMarks {
    marked_with(
        &[
            ("a.txt", Some("Blue"), &[]),
            ("b.txt", Some("Red"), &[]),
            ("c.txt", Some("Zed"), &["home"]),
            ("d.txt", Some("Alpha"), &[]),
            ("report.txt", None, &["work"]),
        ],
        &["Red", "Blue"],
    )
}

#[test]
fn marks_filters_keep_what_the_marks_say_and_without_marks_they_keep_every_row() {
    let entries = marks_listing();
    let kept = |filter: &str, marked: Option<RowFileMarks>| {
        names(&build_rows(
            &entries,
            &RowSpec {
                filter: filter.into(),
                marked,
                ..Default::default()
            },
            0,
        ))
    };
    let marks = marked_with(
        &[
            ("a.txt", None, &["work"]),
            ("b.txt", Some("Work"), &[]),
            ("c.txt", Some("Red"), &["home"]),
        ],
        &["Work", "Red"],
    );
    assert_eq!(kept("tag:work", Some(marks.clone())), ["a.txt", "b.txt"]);
    assert_eq!(kept("!has:label", Some(marks)), ["dir", "a.txt", "d.txt", "report.txt"]);
    let with_report = marked_with(&[("a.txt", None, &["work"]), ("report.txt", None, &["work"])], &[]);
    assert_eq!(kept("report tag:work", Some(with_report)), ["report.txt"]);
    assert_eq!(kept("tag:work", None).len(), entries.len(), "left to the search");
}

#[test]
fn sorted_by_label_the_labels_order_comes_first_then_unknown_ones_by_name_then_none_and_descending_reverses() {
    let entries = marks_listing();
    let by = |desc: bool| {
        names(&build_rows(
            &entries,
            &RowSpec {
                sort: Sort {
                    key: SortKey::Label,
                    desc,
                },
                marked: Some(sample_marks()),
                ..Default::default()
            },
            0,
        ))
    };
    assert_eq!(by(false), ["dir", "b.txt", "a.txt", "d.txt", "c.txt", "report.txt"]);
    assert_eq!(by(true), ["dir", "report.txt", "c.txt", "d.txt", "a.txt", "b.txt"]);
}

#[test]
fn grouped_by_label_the_headers_follow_the_labels_with_no_label_last_and_rows_keep_their_order() {
    let entries = marks_listing();
    let rows = build_rows(
        &entries,
        &RowSpec {
            group: GroupBy::Label.into(),
            marked: Some(marked_with(
                &[
                    ("a.txt", Some("Blue"), &[]),
                    ("b.txt", Some("Red"), &[]),
                    ("c.txt", Some("Blue"), &[]),
                ],
                &["Red", "Blue"],
            )),
            ..Default::default()
        },
        0,
    );
    let layout = rows.groups.as_ref().expect("grouped");
    let heads: Vec<(&str, usize)> = layout.headers.iter().map(|h| (h.label.as_str(), h.count)).collect();
    assert_eq!(heads, [("Red", 1), ("Blue", 2), ("No label", 3)]);
    assert_eq!(names(&rows), ["b.txt", "a.txt", "c.txt", "dir", "d.txt", "report.txt"]);
}

#[test]
fn specs_with_the_very_same_marks_are_equal_and_with_other_maps_are_not() {
    let one = sample_marks();
    let a = RowSpec {
        marked: Some(one.clone()),
        ..Default::default()
    };
    assert_eq!(
        a,
        RowSpec {
            marked: Some(one.clone()),
            ..Default::default()
        }
    );
    let other = marked_with(&[("a.txt", None, &["x"])], &["Red", "Blue"]);
    assert_ne!(
        a,
        RowSpec {
            marked: Some(other),
            ..Default::default()
        }
    );
    let other_labels = RowFileMarks {
        labels: labels_of(&["Blue"]),
        ..one
    };
    assert_ne!(
        a,
        RowSpec {
            marked: Some(other_labels),
            ..Default::default()
        }
    );
    assert_ne!(a, RowSpec::default());
}

#[test]
fn a_filter_a_sort_or_a_group_by_a_mark_reads_marks_and_nothing_else_does() {
    let by_name = Sort {
        key: SortKey::Name,
        desc: false,
    };
    assert!(reads_marks(
        "x label:red",
        by_name,
        Then::default(),
        GroupBy::None.into()
    ));
    assert!(reads_marks(
        "",
        Sort {
            key: SortKey::Tags,
            desc: false
        },
        Then::default(),
        GroupBy::None.into()
    ));
    assert!(reads_marks(
        "",
        Sort {
            key: SortKey::Label,
            desc: true
        },
        Then::default(),
        GroupBy::None.into()
    ));
    assert!(reads_marks("", by_name, Then::default(), GroupBy::Label.into()));
    assert!(!reads_marks(
        "x ext:pdf",
        by_name,
        Then::default(),
        GroupBy::None.into()
    ));
    assert!(!reads_marks(
        "",
        Sort {
            key: SortKey::Size,
            desc: false
        },
        Then::default(),
        GroupBy::Kind.into()
    ));
    // Behind the first sort as well.
    let label = Sort {
        key: SortKey::Label,
        desc: false,
    };
    assert!(reads_marks("", by_name, Then::new([label]), GroupBy::None.into()));
}

/// A folder, three photos and a text file: each photo's date taken, pixels and artist put them in another order
/// than their names and dates modified do.
fn media_listing() -> Arc<[FileEntry]> {
    Arc::from(vec![
        folder("album"),
        file("a.jpg", 1, 30),
        file("b.jpg", 1, 20),
        file("c.jpg", 1, 500),
        file("notes.txt", 1, 400),
    ])
}

/// What the photos of [`media_listing`] say. c.jpg's date taken is 0, which says nothing.
fn sample_media() -> RowFileMedia {
    let said = |taken, side, artist: &str| MediaFacts {
        taken: Some(taken),
        width: Some(side),
        height: Some(side),
        artist: Some(artist.into()),
        ..MediaFacts::default()
    };
    let map = [
        ("a.jpg", said(50, 100, "Zed")),
        ("b.jpg", said(300, 400, "Muse")),
        ("c.jpg", said(0, 200, "abba")),
    ]
    .into_iter()
    .map(|(name, facts)| (PathBuf::from(format!("C:\\x\\{name}")), facts))
    .collect();
    RowFileMedia(Arc::new(map))
}

#[test]
fn a_sort_by_what_files_say_goes_by_the_map_handed_in_and_without_it_by_dates_modified_or_names() {
    let entries = media_listing();
    let by = |key, media: Option<RowFileMedia>| {
        let spec = RowSpec {
            sort: Sort { key, desc: false },
            media,
            ..Default::default()
        };
        names(&build_rows(&entries, &spec, 0))
    };
    let said = || Some(sample_media());
    // c.jpg says 0, so its date modified counts, as the Date taken column shows it.
    assert_eq!(
        by(SortKey::Taken, said()),
        ["album", "a.jpg", "b.jpg", "notes.txt", "c.jpg"]
    );
    assert_eq!(
        by(SortKey::Dimensions, said()),
        ["album", "notes.txt", "a.jpg", "c.jpg", "b.jpg"]
    );
    assert_eq!(
        by(SortKey::Artist, said()),
        ["album", "notes.txt", "c.jpg", "b.jpg", "a.jpg"]
    );
    // Nothing handed in yet: when each was modified, and the names' order.
    assert_eq!(
        by(SortKey::Taken, None),
        ["album", "b.jpg", "a.jpg", "notes.txt", "c.jpg"]
    );
    assert_eq!(
        by(SortKey::Dimensions, None),
        ["album", "a.jpg", "b.jpg", "c.jpg", "notes.txt"]
    );
}

#[test]
fn specs_with_the_very_same_media_map_are_equal_and_only_the_media_sorts_read_one() {
    let one = sample_media();
    let spec = |media| RowSpec {
        media,
        ..Default::default()
    };
    assert_eq!(spec(Some(one.clone())), spec(Some(one.clone())));
    assert_ne!(
        spec(Some(one)),
        spec(Some(sample_media())),
        "another map, though it says the same"
    );
    let sort = |key| Sort { key, desc: true };
    for key in glint_model::columns::MEDIA_SORTS {
        assert!(reads_media(sort(key), Then::default(), Grouping::default()), "{key:?}");
    }
    let by_artist = GroupBy::of(ColumnId::Artist).expect("a grouping");
    assert!(reads_media(sort(SortKey::Name), Then::default(), by_artist.into()));
    for key in [SortKey::Name, SortKey::Modified, SortKey::Size, SortKey::Label] {
        assert!(
            !reads_media(sort(key), Then::default(), GroupBy::Label.into()),
            "{key:?}"
        );
    }
}

#[test]
fn rows_no_longer_wanted_are_not_finished_and_wanted_ones_are_the_same_rows() {
    let entries = tricky_listing(20_000);
    let spec = RowSpec {
        filter: "a".into(),
        sort: Sort {
            key: SortKey::Size,
            desc: true,
        },
        ..RowSpec::default()
    };
    let whole = build_rows(&entries, &spec, 0);
    assert!(whole.len() < entries.len(), "the filter leaves some out");
    assert_eq!(names(&build_rows_while(&entries, &spec, 0, &|| true)), names(&whole));
    // Told no at the first asking, it stops there: the listing as it is, after one question.
    let asked = std::cell::Cell::new(0);
    let dropped = build_rows_while(&entries, &spec, 0, &|| {
        asked.set(asked.get() + 1);
        false
    });
    assert_eq!((dropped.len(), asked.get()), (entries.len(), 1));
    // Told no only once the entries are gone through, it stops before the sort.
    let unsorted = build_rows_while(&entries, &spec, 0, &|| asked.replace(asked.get() + 1) < 4);
    assert_eq!(unsorted.len(), entries.len());
}

/// Sorts and filters of a 10,000-row folder by names and sizes, then by label with every row marked. By hand:
/// `cargo test --release -p glint-explorer --lib building_ten_thousand_rows -- --ignored --nocapture`
#[test]
#[ignore = "timing: run in release"]
fn building_ten_thousand_rows_costs_the_same_without_marks_and_this_much_by_label() {
    let entries = tricky_listing(10_000);
    let median = |spec: &RowSpec| {
        let mut times: Vec<f64> = (0..11)
            .map(|_| {
                let started = std::time::Instant::now();
                std::hint::black_box(build_rows(&entries, spec, 0).len());
                started.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        times.sort_by(f64::total_cmp);
        times[5]
    };
    let sort = |key, desc| RowSpec {
        sort: Sort { key, desc },
        presorted: false,
        ..RowSpec::default()
    };
    println!("default spec: {:.2} ms", median(&RowSpec::default()));
    println!("name descending: {:.2} ms", median(&sort(SortKey::Name, true)));
    println!("size: {:.2} ms", median(&sort(SortKey::Size, false)));
    let map: HashMap<PathBuf, glint_model::marks::Marks> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| {
            (
                e.path.clone(),
                glint_model::marks::Marks {
                    label: Some(["Red", "Blue", "Zed"][i % 3].to_string()),
                    ..Default::default()
                },
            )
        })
        .collect();
    let by_label = RowSpec {
        marked: Some(RowFileMarks {
            marks: Arc::new(map),
            labels: labels_of(&["Red", "Blue"]),
        }),
        ..sort(SortKey::Label, false)
    };
    println!("label, every row marked: {:.2} ms", median(&by_label));
}

/// Names that are hard for a key: digit runs and leading zeros, case, accents, scripts, a long shared start
/// (differing only after 32 bytes of key) and digit runs longer than a length byte holds.
fn tricky_names(count: usize) -> Vec<String> {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut next = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        glint_model::num::usize_from_u64(seed % n as u64)
    };
    let parts = [
        "amd64_microsoft-windows-",
        "File",
        "IMG_",
        "é",
        "ß",
        "z",
        "0",
        "007",
        "10",
        "9",
        ".",
        " ",
        "-",
        "a",
        "日本",
        "\u{1F600}",
        "Σ",
        "_copy",
        ".txt",
    ];
    let mut names: Vec<String> = (0..count)
        .map(|_| (0..=next(6)).map(|_| parts[next(parts.len())]).collect::<String>())
        .collect();
    let long = "windows-component-store-assembly-".repeat(2);
    for i in 0..30 {
        names.push(format!("{long}{i}"));
        names.push(format!("{long}{i:03}.dll"));
    }
    for digits in [254usize, 255, 256, 300] {
        names.push(format!("n{}1x", "9".repeat(digits)));
        names.push(format!("n{}2x", "9".repeat(digits)));
        names.push(format!("n0{}", "1".repeat(digits)));
    }
    names
}

/// The listing as entries: every fifth one a folder, sizes and dates that tie often.
fn tricky_listing(count: usize) -> Arc<[FileEntry]> {
    tricky_names(count)
        .iter()
        .enumerate()
        .map(|(i, name)| {
            if i % 5 == 0 {
                folder(name)
            } else {
                file(name, (i % 7) as u64, i64::try_from(i % 11).unwrap())
            }
        })
        .collect()
}

/// What the rows were before they used name keys: `entry_order` over the indices.
fn order_by_comparing_names(entries: &Arc<[FileEntry]>, spec: &RowSpec) -> Vec<usize> {
    let compare = glint_model::entries::entry_order(spec.sort, spec.folders, spec.presorted, None, None, None);
    let mut order: Vec<usize> = (0..entries.len()).filter(|&i| !is_hidden(&entries[i])).collect();
    order.sort_by(|&a, &b| compare(&entries[a], &entries[b]));
    order
}

fn sorted_by_comparing_names(entries: &Arc<[FileEntry]>, spec: &RowSpec) -> Vec<PathBuf> {
    let order = order_by_comparing_names(entries, spec);
    order.into_iter().map(|i| entries[i].path.clone()).collect()
}

/// Rows sort exactly as comparing the names did, for every key, either direction, with and without the
/// engine's presorting, folders first or not.
#[test]
fn rows_sorted_with_name_keys_are_in_the_order_comparing_names_gives() {
    let entries = tricky_listing(1_500);
    for key in [SortKey::Name, SortKey::Modified, SortKey::Size, SortKey::Type] {
        for desc in [false, true] {
            for presorted in [false, true] {
                for folders in [Folders::First, Folders::Last, Folders::Mixed] {
                    let spec = RowSpec {
                        sort: Sort { key, desc },
                        folders,
                        presorted,
                        ..RowSpec::default()
                    };
                    let want = sorted_by_comparing_names(&entries, &spec);
                    let rows = build_rows(&entries, &spec, 0);
                    let got: Vec<PathBuf> = rows.iter().map(|entry| entry.path.clone()).collect();
                    assert_eq!(got.len(), want.len());
                    // Without the engine's order the listing here is not in it, so the by-default shortcut
                    // (which keeps the listing as it is) is not what is being compared.
                    if !(presorted && folders == Folders::First && key == SortKey::Name && !desc) {
                        assert_eq!(
                            got, want,
                            "{key:?} desc={desc} presorted={presorted} folders={folders:?}"
                        );
                    }
                }
            }
        }
    }
}

/// Sorting 20,000 rows by name, by the old way (comparing names) and by name keys. Run in release:
/// `cargo test --release -p glint-explorer --lib sorting_twenty_thousand_rows -- --ignored --nocapture`
#[test]
#[ignore = "timing: run in release"]
fn sorting_twenty_thousand_rows_costs_less_with_name_keys() {
    let entries = tricky_listing(20_000);
    let spec = RowSpec {
        sort: Sort {
            key: SortKey::Name,
            desc: true,
        },
        presorted: false,
        ..RowSpec::default()
    };
    let best = |work: &dyn Fn() -> usize| {
        (0..9)
            .map(|_| {
                let started = std::time::Instant::now();
                std::hint::black_box(work());
                started.elapsed().as_secs_f64() * 1000.0
            })
            .fold(f64::MAX, f64::min)
    };
    let before = best(&|| order_by_comparing_names(&entries, &spec).len());
    let after = best(&|| build_rows(&entries, &spec, 0).len());
    println!(
        "{} rows, name sort: comparing names {before:.2} ms, name keys {after:.2} ms",
        entries.len()
    );
}

#[test]
fn dot_files_and_system_files_are_left_out_and_counted() {
    let mut system = hidden("desktop.ini");
    system.attrs |= attr::SYSTEM;
    let entries: Arc<[FileEntry]> = Arc::from(vec![
        file(".gitignore", 1, 1),
        system,
        hidden("secret"),
        file("z.txt", 1, 1),
    ]);
    let mut spec = RowSpec {
        show_hidden: true,
        ..Default::default()
    };
    assert_eq!(build_rows(&entries, &spec, 0).len(), 4);
    spec.left_out.system_files = true;
    assert_eq!(
        names(&build_rows(&entries, &spec, 0)),
        [".gitignore", "secret", "z.txt"]
    );
    spec.left_out.dot_files = true;
    let rows = build_rows(&entries, &spec, 0);
    assert_eq!((names(&rows), rows.hidden), (vec!["secret".into(), "z.txt".into()], 2));
    spec.show_hidden = false;
    assert_eq!(names(&build_rows(&entries, &spec, 0)), ["z.txt"]);
}

/// Which of two alike comes first is said by the sorts behind the first one, each its own way round, and by the names
/// behind them all.
#[test]
fn what_is_alike_goes_by_the_sorts_behind() {
    let listed = |entries: Vec<FileEntry>, presorted: bool, first: (SortKey, bool), then: &[(SortKey, bool)]| {
        let sort = |&(key, desc): &(SortKey, bool)| Sort { key, desc };
        let spec = RowSpec {
            sort: sort(&first),
            then: Then::new(then.iter().map(sort)),
            presorted,
            ..RowSpec::default()
        };
        names(&build_rows(&entries.into(), &spec, 0)).join(" ")
    };
    // As the engine lists them: by name.
    let all = || {
        vec![
            file("a.txt", 5, 1),
            file("b.png", 5, 2),
            file("c.txt", 9, 2),
            file("d.png", 5, 1),
            file("e.txt", 5, 3),
        ]
    };
    let kind = (SortKey::Type, false);
    let (big, new) = ((SortKey::Size, true), (SortKey::Modified, true));
    assert_eq!(listed(all(), true, kind, &[]), "b.png d.png a.txt c.txt e.txt");
    assert_eq!(listed(all(), true, kind, &[big]), "b.png d.png c.txt a.txt e.txt");
    assert_eq!(listed(all(), true, kind, &[big, new]), "b.png d.png c.txt e.txt a.txt");
    assert_eq!(
        listed(all(), true, kind, &[(SortKey::Name, true)]),
        "d.png b.png e.txt c.txt a.txt"
    );
    assert_eq!(
        listed(all(), true, (SortKey::Type, true), &[(SortKey::Size, false)]),
        "a.txt e.txt c.txt b.png d.png"
    );
    // A search's results come in any order.
    let mut mixed = all();
    mixed.reverse();
    assert_eq!(listed(mixed, false, kind, &[big]), "b.png d.png c.txt a.txt e.txt");
}

/// The engine's own order is by name, but not of what has one name, as in the Recycle Bin.
#[test]
fn names_that_repeat_go_by_the_sorts_behind_too() {
    let entries: Arc<[FileEntry]> = vec![file("a.txt", 1, 1), file("a.txt", 3, 3), file("b.txt", 2, 2)].into();
    let sort = |key, desc| Sort { key, desc };
    for desc in [false, true] {
        let spec = RowSpec {
            sort: sort(SortKey::Name, desc),
            then: Then::new([sort(SortKey::Modified, true)]),
            presorted: true,
            ..RowSpec::default()
        };
        let rows = build_rows(&entries, &spec, 0);
        let sizes: Vec<u64> = rows.iter().map(|entry| entry.size).collect();
        assert_eq!(sizes, if desc { [2, 3, 1] } else { [3, 1, 2] });
    }
}

/// What the files say is read for the sorts behind the first as well.
#[test]
fn the_sorts_behind_are_read_for_too() {
    let sort = |key| Sort { key, desc: true };
    let (kind, none) = (sort(SortKey::Type), Grouping::default());
    for key in glint_model::columns::MEDIA_SORTS {
        assert!(reads_media(kind, Then::new([sort(key)]), none), "{key:?}");
        assert!(reads_media(kind, Then::new([sort(SortKey::Size), sort(key)]), none));
    }
    let id = PropId::new("System.Author").expect("a name");
    let property = Then::new([sort(SortKey::Property(id))]);
    assert_eq!(reads_props(kind, property, none), [id]);
}
