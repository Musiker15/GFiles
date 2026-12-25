//! Extensions in a real process of their own, which the example `extension_worker` is here.

#![expect(clippy::missing_panics_doc, reason = "tests panic when they fail")]

use fg_extensions::{Error, Installed, Item, Job, Manifest, Outcome, Part, Store, run_with};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const SCRIPT: &str = "export const commands = {
  say: () => 'hello',
  forever: () => { gfiles.progress(1, 2); for (;;); },
};
export const previews = { forever: () => { for (;;); } };";

/// The worker, which is an example of this crate.
fn worker() -> PathBuf {
    let own = std::env::current_exe().expect("this program");
    let mut places = own
        .ancestors()
        .map(|above| above.join(r"examples\extension_worker.exe"));
    let exe = places.find(|place| place.exists());
    exe.expect("cargo builds the examples for the tests")
}

/// A new folder called `name`.
fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("fg-extensions-process-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a folder");
    folder
}

/// Runs `part`.
///
/// # Errors
///
/// As `run_with`.
fn run(part: Part<'_>, stop: &AtomicBool, progress: &dyn Fn(f64, f64)) -> Result<Outcome, Error> {
    let kind = if matches!(part, Part::Command(_)) {
        "command"
    } else {
        "preview"
    };
    let (Part::Command(id) | Part::Preview(id)) = part;
    let folder = scratch(&[kind, id].concat());
    std::fs::write(folder.join("main.js"), SCRIPT).expect("a file");
    let manifest = r#"{"id":"one","name":"One","version":"1","commands":[{"id":"say","title":"Say"}]}"#;
    let extension = Installed {
        manifest: Manifest::read(manifest).expect("a manifest"),
        folder: folder.clone(),
        on: true,
        wants_more: false,
        from: None,
    };
    let job = Job {
        extension: &extension,
        part,
        items: &[],
        folder: None,
        language: "en",
        closed: &[],
    };
    let came = run_with(&worker(), &job, stop, progress, &mut String::new());
    std::fs::remove_dir_all(folder).expect("nothing has it open");
    came
}

/// The two that the docs show, installed and used as someone would.
#[test]
fn the_examples_work() {
    let root = scratch("examples");
    let shown = root.join("shown");
    std::fs::create_dir_all(&shown).expect("a folder");
    let put = |name: &str, text: &str| {
        let path = shown.join(name);
        std::fs::write(&path, text).expect("a file");
        path
    };
    let store = Store::new(root.join("store"));
    for name in ["helpers", "subtitles"] {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/extensions")
            .join(name);
        store.install(&store.open(&source).expect(name)).expect(name);
    }
    let (all, wrong) = store.all().expect("a list");
    assert!(wrong.is_empty(), "{wrong:?}");
    let run = |id: &str, part: Part<'_>, paths: &[PathBuf]| {
        let items: Vec<Item> = paths
            .iter()
            .map(|path| Item {
                path: path.clone(),
                folder: false,
                size: 0,
            })
            .collect();
        let job = Job {
            extension: all.iter().find(|one| one.manifest.id == id).expect(id),
            part,
            items: &items,
            folder: Some(&shown),
            language: "de",
            closed: &[],
        };
        run_with(&worker(), &job, &AtomicBool::new(false), &|_, _| {}, &mut String::new())
    };
    let texts = [put("a.txt", "eins zwei\r\n drei"), put("b.md", "vier")];
    let counted = run("gfiles-helpers", Part::Command("count"), &texts).expect("it counts");
    assert_eq!(counted.message.as_deref(), Some("4 Wörter"));
    let names = run("gfiles-helpers", Part::Command("names"), &texts).expect("it copies");
    assert_eq!(names.copied.as_deref(), Some("- a.txt\r\n- b.md"));
    let note = run("gfiles-helpers", Part::Command("note"), &[]).expect("it writes");
    assert!(note.made.first().is_some_and(|made| made.exists()));
    let again = run("gfiles-helpers", Part::Command("note"), &[]);
    assert!(matches!(again, Err(Error::Threw(_))), "it is there: {again:?}");
    let said = "1\r\n00:00:01,500 --> 00:00:03,000\r\n<i>Hallo</i> [Welt]\r\nda\r\n\r\n2\r\n00:01:04,000 --> 00:01:05,000\r\nTschüss\r\n";
    let shown = run("gfiles-subtitles", Part::Preview("subtitles"), &[put("film.srt", said)]).expect("it shows");
    assert_eq!(
        shown.markdown,
        "| Zeit | Text |\n| :-- | :-- |\n| 00:00:01 | Hallo \\[Welt\\] da |\n| 00:01:04 | Tschüss |"
    );
    std::fs::remove_dir_all(root).expect("nothing has it open");
}

#[test]
fn it_answers() {
    let came = run(Part::Command("say"), &AtomicBool::new(false), &|_, _| {});
    assert_eq!(came.expect("it runs").message.as_deref(), Some("hello"));
}

#[test]
fn stop_ends_a_command_that_never_does() {
    let stop = AtomicBool::new(false);
    let began = Instant::now();
    let came = run(Part::Command("forever"), &stop, &|_, _| {
        stop.store(true, Ordering::SeqCst);
    });
    assert!(matches!(came, Err(Error::Cancelled)), "{came:?}");
    assert!(began.elapsed() < Duration::from_secs(9));
}

#[test]
fn a_preview_that_never_ends_is_ended() {
    let came = run(Part::Preview("forever"), &AtomicBool::new(false), &|_, _| {});
    assert!(matches!(came, Err(Error::Stopped)), "{came:?}");
}
