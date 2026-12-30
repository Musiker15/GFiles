//! What the command line understands and prints.

use crate::args::{Command, Search, Topic, Wrong, parse};
use crate::run::{write_hits, write_report, write_window};
use crate::talk::{Ask, Name, Pane, Tab, Window};
use fg_convert::{Options, Quality, Target};
use glint_core::actions::Report;
use glint_index::proto::Hit;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

/// What `args` are read as.
///
/// # Errors
///
/// When they make no command.
fn read(args: &[&str]) -> Result<Command, Wrong> {
    parse(args.iter().map(OsString::from))
}

fn opens(paths: &[&str], new_window: bool) -> Command {
    Command::Open {
        paths: paths.iter().map(PathBuf::from).collect(),
        new_window,
    }
}

#[test]
fn a_path_alone_opens() {
    assert_eq!(read(&[]), Ok(opens(&[], false)));
    assert_eq!(read(&["."]), Ok(opens(&["."], false)));
    assert_eq!(read(&["a", "b", "--new-window"]), Ok(opens(&["a", "b"], true)));
    assert_eq!(read(&["open", "state"]), Ok(opens(&["state"], false)));
    assert_eq!(read(&[".\\open"]), Ok(opens(&[".\\open"], false)));
    assert_eq!(
        read(&["open", "--", "--new-window"]),
        Ok(opens(&["--new-window"], false))
    );
}

#[test]
fn what_it_does_not_know_is_an_error() {
    assert_eq!(read(&["--json"]), Err(Wrong::Option("--json".into())));
    assert_eq!(read(&["state", "x"]), Err(Wrong::Option("x".into())));
    assert_eq!(read(&["state", "--json=no"]), Err(Wrong::Option("--json".into())));
    assert_eq!(read(&["select"]), Err(Wrong::Nothing("select")));
    assert_eq!(read(&["search", " "]), Err(Wrong::Nothing("search for")));
    assert_eq!(read(&["help", "me"]), Err(Wrong::Topic("me".into())));
}

#[test]
fn every_command_has_help() {
    for (word, topic) in [
        ("open", Topic::Open),
        ("select", Topic::Select),
        ("state", Topic::State),
        ("convert", Topic::Convert),
        ("search", Topic::Search),
    ] {
        assert_eq!(read(&[word, "--help"]), Ok(Command::Help(Some(topic))));
        assert_eq!(read(&["help", word]), Ok(Command::Help(Some(topic))));
    }
    assert_eq!(read(&["--help"]), Ok(Command::Help(None)));
    assert_eq!(read(&["-h"]), Ok(Command::Help(None)));
    assert_eq!(read(&["--version"]), Ok(Command::Version));
}

#[test]
fn a_conversion_says_what_to_make() {
    let to = |to: Target, options: Options| {
        Ok(Command::Convert {
            paths: vec!["a.png".into()],
            to,
            options,
            json: false,
        })
    };
    let plain = Options::default();
    assert_eq!(read(&["convert", "a.png", "--to", "pdf"]), to(Target::Pdf, plain));
    assert_eq!(read(&["convert", "--to=.JPEG", "a.png"]), to(Target::Jpeg, plain));
    assert_eq!(read(&["convert", "a.png", "--to", "mp4"]), to(Target::Mp4, plain));
    assert_eq!(read(&["convert", "a.png", "--to", "h265"]), to(Target::Hevc, plain));
    let small = Options {
        quality: Quality::Small,
        most: Some(800),
        facts: false,
    };
    let args = [
        "convert",
        "a.png",
        "--to",
        "jpg",
        "--quality",
        "small",
        "--max=800",
        "--no-metadata",
    ];
    assert_eq!(read(&args), to(Target::Jpeg, small));

    assert_eq!(read(&["convert", "a.png"]), Err(Wrong::NoTarget));
    assert_eq!(read(&["convert", "a.png", "--to"]), Err(Wrong::Missing("--to")));
    assert_eq!(read(&["convert", "--to", "pdf"]), Err(Wrong::Nothing("convert")));
    for (option, value) in [("--to", "exe"), ("--quality", "high"), ("--max", "0"), ("--max", "-1")] {
        let wrong = read(&["convert", "a.png", "--to", "pdf", option, value]);
        assert!(matches!(wrong, Err(Wrong::Value { .. })), "{option} {value}: {wrong:?}");
    }
}

#[test]
fn every_kind_can_be_typed_and_no_two_are_typed_alike() {
    let kinds = crate::args::kinds();
    let kinds: Vec<&str> = kinds.split(", ").collect();
    assert_eq!(kinds.len(), Target::ALL.len());
    for (kind, target) in kinds.into_iter().zip(Target::ALL) {
        let Ok(Command::Convert { to, .. }) = read(&["convert", "x", "--to", kind]) else {
            panic!("{kind}");
        };
        assert_eq!(to, target, "{kind}");
    }
}

#[test]
fn a_search_takes_words_and_folders() {
    let search = Search {
        words: "tax 2026".into(),
        folders: vec!["a".into(), "b".into()],
        most: 5,
        hidden: true,
        json: true,
    };
    let args = [
        "search", "tax", "2026", "--in", "a", "--in=b", "--limit", "5", "--hidden", "--json",
    ];
    assert_eq!(read(&args), Ok(Command::Search(search)));
    let Ok(Command::Search(plain)) = read(&["search", "x"]) else {
        panic!();
    };
    assert_eq!(plain.most, 100);
}

#[test]
fn a_name_keeps_every_unit() {
    let odd = PathBuf::from(OsString::from_wide(&[0x43, 0x3a, 0x5c, 0xd800]));
    let ask = Ask::Select(vec![Name::from(odd.as_path())]);
    let line = serde_json::to_vec(&ask).unwrap();
    let Ask::Select(names) = serde_json::from_slice(&line).unwrap() else {
        panic!();
    };
    assert_eq!(PathBuf::from(&names[0]), odd);
}

#[test]
fn a_window_is_printed_with_its_tabs() {
    let tab = |name: &str, path: Option<&str>, active: bool| Tab {
        active,
        name: name.into(),
        path: path.map(Into::into),
        ..Tab::default()
    };
    let mut first = tab("a", Some(r"C:\a"), true);
    first.selected = vec![r"C:\a\b.txt".into()];
    let mut locked = tab("", None, false);
    locked.locked = true;
    let mut window = Window {
        profile: Some("Work".into()),
        visible: true,
        panes: vec![Pane {
            active: true,
            tabs: vec![first, locked, tab("This PC", None, false)],
        }],
        ..Window::default()
    };
    let print = |window: &Window| {
        let mut out = Vec::new();
        write_window(&mut out, 1, window).unwrap();
        String::from_utf8(out).unwrap()
    };
    assert_eq!(
        print(&window),
        "Window 1, profile Work\n  * C:\\a\n      C:\\a\\b.txt\n    (a folder with a password)\n    This PC\n"
    );
    window.visible = false;
    window.panes = vec![
        Pane::default(),
        Pane {
            active: true,
            tabs: Vec::new(),
        },
    ];
    assert_eq!(
        print(&window),
        "Window 1, profile Work (hidden)\n  Pane 1\n  Pane 2 (active)\n"
    );
}

#[test]
fn a_conversion_that_failed_in_part_ends_with_an_error() {
    let mut report = Report {
        made: vec![r"C:\a.pdf".into()],
        ..Report::default()
    };
    let write = |report: &Report, json: bool| {
        let (mut out, mut errors) = (Vec::new(), Vec::new());
        let code = write_report(report, json, &mut out, &mut errors).unwrap();
        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(errors).unwrap(),
        )
    };
    assert_eq!(write(&report, false), (0, "C:\\a.pdf\n".into(), String::new()));
    report.failed = vec![(r"C:\b.png".into(), "broken".into())];
    let (code, out, errors) = write(&report, false);
    assert_eq!(
        (code, out.as_str(), errors.as_str()),
        (1, "C:\\a.pdf\n", "gfiles: “C:\\b.png”: broken\n")
    );
    let (code, out, _) = write(&report, true);
    let says: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!((code, &says["failed"][0]["reason"]), (1, &"broken".into()));
    report.failed.clear();
    report.stopped = true;
    assert_eq!(write(&report, false).0, 1);
}

#[test]
fn hits_are_printed_a_line_each() {
    let hits = [Hit {
        path: "C:\\a\u{85}b".into(),
        dir: false,
        size: 3,
        modified: 0,
        attrs: 0,
        by: 0,
    }];
    let write = |json: bool| {
        let mut out = Vec::new();
        write_hits(&hits, json, &mut out).unwrap();
        String::from_utf8(out).unwrap()
    };
    assert_eq!(write(false), "C:\\a\u{FFFD}b\n");
    let says: serde_json::Value = serde_json::from_str(&write(true)).unwrap();
    assert_eq!(says[0]["path"], "C:\\a\u{85}b");
    assert_eq!(says[0]["modified"], serde_json::Value::Null);
}
