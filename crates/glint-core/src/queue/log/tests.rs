use super::*;
use std::path::PathBuf;

fn head(kind: JobKind) -> Head {
    Head::new(
        kind,
        (true, false),
        &[PathBuf::from(r"C:\from\a")],
        Path::new(r"D:\to"),
        &[(r"C:\from".into(), 7)],
    )
}

fn done(name: &str, at: i64) -> Line {
    Line::Done(DoneLine {
        from: Written::Text(name.into()),
        to: Written::Text(format!("to {name}")),
        size: 3,
        modified: 5,
        replaced: false,
        number: None,
        at,
    })
}

fn begin(name: &str) -> Line {
    Line::Begin {
        from: Written::Text(name.into()),
        to: Written::Text(format!("to {name}")),
        beside: None,
        at: 0,
    }
}

fn read(lines: &[Line], boot: i64) -> Before {
    match Before::read(&in_lines(lines), boot) {
        Found::Job(before) => *before,
        other => panic!("{other:?}"),
    }
}

const BOOT: i64 = 1_000_000;

#[test]
fn a_log_says_what_the_job_is_and_how_far_it_got() {
    let odd = PathBuf::from(OsString::from_wide(&[0x61, 0xD800, 0x62]));
    let before = read(
        &[
            Line::Job(head(JobKind::Move)),
            Line::Runs { boot: BOOT, at: 1 },
            Line::Always { answer: "skip".into() },
            Line::Named {
                from: (&odd).into(),
                to: Some(Written::Text("elsewhere".into())),
                replaces: Some((6, 7)),
            },
            Line::Settled { files: 4, bytes: 9 },
            begin("a"),
            done("a", 2),
            begin("b"),
            begin("c"),
            Line::Not {
                from: Written::Text("c".into()),
            },
        ],
        BOOT + 500,
    );
    assert_eq!(before.head.sources(), [PathBuf::from(r"C:\from\a")]);
    assert_eq!(before.head.places().collect::<Vec<_>>(), [(r"C:\from".into(), 7)]);
    assert_eq!((before.head.kind(), before.always), (JobKind::Move, Some(Answer::Skip)));
    let place = Place {
        to: "elsewhere".into(),
        replaces: Some((6, 7)),
    };
    assert_eq!(before.named[&odd], Some(place));
    assert_eq!(before.settled, Some((4, 9)));
    assert_eq!(before.begun.keys().collect::<Vec<_>>(), [Path::new("b")]);
    assert_eq!(before.done.keys().collect::<Vec<_>>(), [Path::new("a")]);
    assert!(before.done[Path::new("a")].in_doubt, "a move believes nothing");
}

/// Wherever it was cut, a log says what its whole lines say, and nothing more.
#[test]
fn a_line_that_was_cut_off_was_never_written() {
    let lines = [Line::Job(head(JobKind::Copy)), begin("a"), done("a", 2), begin("b")];
    let whole = in_lines(&lines);
    let ends: Vec<usize> = (1..=lines.len()).map(|count| in_lines(&lines[..count]).len()).collect();
    for cut in 0..=whole.len() {
        let there = ends.iter().filter(|&&end| end <= cut).count();
        match Before::read(&whole[..cut], BOOT) {
            Found::Job(before) => {
                assert!(there > 0);
                assert_eq!(before.length, ends[there - 1] as u64, "cut at {cut}");
                assert_eq!(before.done.len(), usize::from(there >= 3), "cut at {cut}");
            }
            found => assert_eq!((found, there), (Found::Nothing, 0)),
        }
    }
    // Nor is anything believed that comes after zeros.
    let mut zeros = in_lines(&lines[..2]);
    zeros.extend([0; 20]);
    zeros.push(b'\n');
    zeros.extend(in_lines(&lines[2..3]));
    assert!(matches!(Before::read(&zeros, BOOT), Found::Job(before) if before.done.is_empty()));
}

#[test]
fn a_log_of_a_later_version_is_left_and_one_that_says_nothing_isnt() {
    let mut later = head(JobKind::Copy);
    later.version = VERSION + 1;
    assert_eq!(Before::read(&in_lines(&[Line::Job(later)]), BOOT), Found::Later);
    let other = format!("{{\"is\":\"job\",\"version\":{},\"new\":1}}\n", VERSION + 1);
    assert_eq!(Before::read(other.as_bytes(), BOOT), Found::Later);
    for nothing in ["", "\n", "{}\n", "{\"is\":\"compared\"}\n"] {
        assert_eq!(Before::read(nothing.as_bytes(), BOOT), Found::Nothing, "{nothing}");
    }
}

/// After Windows was started again, the last copies are doubted, and stay so when the job is cut off once more. Of a move
/// all of them are, always.
#[test]
fn copies_that_may_not_be_on_the_disk_are_doubted() {
    let minute = 60_000;
    let doubted = |lines: &[Line], boot| {
        let before = read(lines, boot);
        let mut names: Vec<String> = before
            .done
            .iter()
            .filter(|(_, copied)| copied.in_doubt)
            .map(|(from, _)| from.to_str().unwrap().to_string())
            .collect();
        names.sort();
        names.join(" ")
    };
    let job = |kind| {
        vec![
            Line::Job(head(kind)),
            Line::Runs { boot: BOOT, at: 0 },
            done("early", minute),
            done("late", 15 * minute),
            done("last", 20 * minute),
        ]
    };
    let (copy, moving) = (job(JobKind::Copy), job(JobKind::Move));
    assert_eq!(doubted(&copy, BOOT), "");
    assert_eq!(doubted(&copy, BOOT + 2_000), "", "the clock was set");
    assert_eq!(doubted(&moving, BOOT), "early last late");
    let next = BOOT + 60 * minute;
    assert_eq!(doubted(&copy, next), "last late");
    assert_eq!(doubted(&moving, next), "early last late");
    // It went on after Windows was started again, and was cut off once more.
    let again = |lines: &[Line]| {
        let mut all = copy.clone();
        all.push(Line::Runs {
            boot: next,
            at: 61 * minute,
        });
        all.extend_from_slice(lines);
        all
    };
    assert_eq!(doubted(&again(&[]), next), "last late");
    let (anew, new) = (done("late", 62 * minute), done("new", 62 * minute));
    assert_eq!(doubted(&again(&[anew, new.clone()]), next), "last");
    assert_eq!(doubted(&again(std::slice::from_ref(&new)), next * 2), "last late new");
    // A drive that was pulled out may have lost the last ones too.
    let mut pulled = copy.clone();
    pulled.extend([Line::Lost, new]);
    assert_eq!(doubted(&pulled, BOOT), "last late");
}

/// What was settled about a file holds, whatever became of its copy before.
#[test]
fn a_name_that_is_settled_ends_what_was_before() {
    let named = |name: &str| Line::Named {
        from: Written::Text(name.into()),
        to: None,
        replaces: None,
    };
    let lines = [
        Line::Job(head(JobKind::Copy)),
        begin("a"),
        done("b", 1),
        named("a"),
        named("b"),
    ];
    let before = read(&lines[..3], BOOT);
    assert_eq!((before.begun.len(), before.done.len()), (1, 1));
    let before = read(&lines, BOOT);
    assert_eq!((before.begun.len(), before.done.len()), (0, 0));
    assert_eq!((&before.named[Path::new("a")], before.named.len()), (&None, 2));
}

#[test]
fn a_log_is_one_processs_alone_goes_on_where_it_ended_and_goes_with_its_job() {
    let folder = std::env::temp_dir().join(format!("glint-copy-log-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let log = Log::begin(&folder, head(JobKind::Copy)).unwrap();
    let path = log.path.clone();
    log.say(&[begin("a"), done("a", 1)]);
    assert!(Log::take(&path).is_none(), "it is in use");
    drop(log);
    assert!(path.exists(), "GFiles was ended");
    // A line that was cut off isn't joined to the next one.
    let mut file = OpenOptions::new().append(true).open(&path).unwrap();
    file.write_all(b"{\"is\":\"do").unwrap();
    drop(file);
    let (log, before) = Log::take(&path).unwrap();
    assert_eq!(before.done.len(), 1);
    assert_eq!(log.places(), [(PathBuf::from(r"C:\from"), 7)]);
    log.say(&[begin("b"), done("b", 2)]);
    assert_eq!(log.look_back().unwrap().done.len(), 2);
    log.say(&[begin("c")]);
    assert_eq!(log.look_back().unwrap().begun.len(), 1, "it goes on at its end");
    drop(log);
    let (log, before) = Log::take(&path).unwrap();
    assert_eq!(before.done.len(), 2);
    assert!(log.is_kept());
    log.end();
    assert!(!path.exists() && !log.is_kept() && log.look_back().is_none());
    log.say(&[begin("c")]);
    assert!(!path.exists());
    std::fs::write(&path, "nothing").unwrap();
    assert!(Log::take(&path).is_none() && !path.exists());
    std::fs::remove_dir_all(&folder).unwrap();
}
