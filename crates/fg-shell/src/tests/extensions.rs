//! Extensions in the window: where their commands are offered, what they are given, and that nothing is installed before
//! someone said yes to what it may do. What an extension can do is tested in `fg-extensions`; here a fake runs them.

use super::commands::choose_in_palette;
use super::pairs::act;
use super::*;
use crate::extensions::dialog::{Dialog, may};
use crate::extensions::{self, Extensions, titles};
use fg_extensions::{Agreed, Error, Item, Job, Manifest, Outcome, Part, Store};
use glint_model::entries::FileEntry;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// The part, the items and the folder of a run.
type Ran = (String, Vec<PathBuf>, Option<PathBuf>);

static RAN: Mutex<Vec<Ran>> = Mutex::new(Vec::new());

fn ran() -> Vec<Ran> {
    std::mem::take(&mut RAN.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Writes down what it is to run.
///
/// # Errors
///
/// For the command `fails`.
fn fake(job: &Job<'_>, _: &AtomicBool, _: &dyn Fn(f64, f64), log: &mut String) -> Result<Outcome, Error> {
    let (Part::Command(id) | Part::Preview(id)) = job.part;
    let items = job.items.iter().map(|item: &Item| item.path.clone()).collect();
    RAN.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((id.to_owned(), items, job.folder.map(PathBuf::from)));
    log.push_str("noted");
    if id == "fails" {
        return Err(Error::Threw("no such luck".into()));
    }
    Ok(Outcome {
        message: Some("All done".into()),
        copied: Some("copied text".into()),
        ..Outcome::default()
    })
}

const MANIFEST: &str = r#"{"id":"words","name":"Words","version":"1.0","rights":{"read":"selection"},"commands":[
    {"id":"count","title":"Count words","endings":["txt"]},
    {"id":"fails","title":"Fail","endings":["txt"],"most":1},
    {"id":"here","title":"Count here","on":"background"}]}"#;

struct Rig {
    folder: PathBuf,
    visual: VisualTestContext,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Rig {
    fn new(cx: &mut TestAppContext, name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("fg-shell-extensions-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        ran();
        let disk = FakeDisk::new();
        disk.folder(
            "C:\\x",
            ["a.txt", "b.txt", "c.png"]
                .map(|name| file("C:\\x", name, 1, 0))
                .to_vec(),
        );
        let mut visual = open(cx, &disk, "C:\\x");
        let store = Store::new(folder.join("store"));
        visual.update(|_, cx| extensions::init_in(store, fake, cx));
        Self { folder, visual }
    }

    fn store(&mut self) -> Store {
        self.visual.update(|_, cx| cx.global::<Extensions>().store.clone())
    }

    /// Puts one with this manifest in a folder.
    fn source(&self, manifest: &str) -> PathBuf {
        let source = self.folder.join("source");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("extension.json"), manifest).unwrap();
        fs::write(source.join("main.js"), "").unwrap();
        source
    }

    fn install(&mut self, manifest: &str) {
        let (source, store) = (self.source(manifest), self.store());
        store.install(&store.open(&source).unwrap()).unwrap();
        self.visual.update(|_, cx| extensions::refresh(cx));
    }

    fn select(&mut self, names: &[&str]) {
        let paths: Vec<PathBuf> = names.iter().map(|name| Path::new("C:\\x").join(name)).collect();
        act(&mut self.visual, |e, cx| {
            let first = paths.first().map(PathBuf::as_path);
            e.set_selection(&paths, first, first, cx);
        });
    }

    /// The rows for the items with these names in their menu, or for the folder.
    fn rows(&mut self, names: &[&str]) -> Vec<String> {
        let items: Vec<FileEntry> = names.iter().map(|name| file("C:\\x", name, 1, 0)).collect();
        let items: Vec<&FileEntry> = items.iter().collect();
        self.visual.update(|_, cx| titles(&extensions::rows(&items, cx)))
    }

    fn dialog(&mut self) -> Entity<Dialog> {
        let dialog = self.visual.update(extensions::dialog::show);
        frame(&mut self.visual);
        dialog
    }
}

#[gpui_kit::test]
fn commands_are_offered_where_they_fit_and_only_while_it_is_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "offered");
    assert_eq!(rig.rows(&["a.txt"]), [""; 0]);
    rig.install(MANIFEST);
    assert_eq!(rig.rows(&["a.txt"]), ["Count words", "Fail"]);
    assert_eq!(rig.rows(&["a.txt", "b.txt"]), ["Count words"]);
    assert_eq!(rig.rows(&["a.txt", "c.png"]), [""; 0]);
    assert_eq!(rig.rows(&[]), ["Count here"]);
    rig.store().turn("words", false).unwrap();
    rig.visual.update(|_, cx| extensions::refresh(cx));
    assert_eq!(rig.rows(&["a.txt"]), [""; 0]);
    // Its files want more than someone said yes to.
    rig.install(MANIFEST);
    let installed = rig.folder.join("store").join("words").join("extension.json");
    fs::write(&installed, MANIFEST.replace("selection", "folder")).unwrap();
    rig.visual.update(|_, cx| extensions::refresh(cx));
    assert_eq!(rig.rows(&["a.txt"]), [""; 0]);
}

#[gpui_kit::test]
fn a_command_gets_what_is_selected_and_says_how_it_went(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "runs");
    rig.install(MANIFEST);
    let x = PathBuf::from("C:\\x");
    rig.select(&["a.txt", "b.txt"]);
    choose_in_palette(&mut rig.visual, "Words: Count words");
    frame(&mut rig.visual);
    assert_eq!(
        ran(),
        [("count".into(), vec![x.join("a.txt"), x.join("b.txt")], Some(x.clone()))]
    );
    assert_eq!(testing::notices(&mut rig.visual), 1);
    let copied = rig
        .visual
        .update(|_, cx| cx.read_from_clipboard())
        .and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("copied text"));

    // One for the folder isn't told what is selected.
    choose_in_palette(&mut rig.visual, "Words: Count here");
    frame(&mut rig.visual);
    assert_eq!(ran(), [("here".into(), Vec::new(), Some(x))]);

    rig.select(&["a.txt"]);
    choose_in_palette(&mut rig.visual, "Words: Fail");
    frame(&mut rig.visual);
    assert_eq!(ran().len(), 1);
    assert_eq!(testing::notices(&mut rig.visual), 3, "a failure is said too");
}

#[gpui_kit::test]
fn nothing_is_installed_before_the_yes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "asks");
    let (source, store) = (rig.source(MANIFEST), rig.store());
    let dialog = rig.dialog();
    let look = |rig: &mut Rig| {
        let ready = store.open(&source).unwrap();
        rig.visual
            .update(|_, cx| dialog.update(cx, |dialog, cx| dialog.read(ready, None, cx)));
        frame(&mut rig.visual);
    };
    look(&mut rig);
    assert!(store.all().unwrap().0.is_empty());
    assert!(testing::has_id(&mut rig.visual, "fg-extension-may"));
    testing::click(&mut rig.visual, "fg-extension-no");
    frame(&mut rig.visual);
    assert!(store.all().unwrap().0.is_empty());
    assert_eq!(rig.rows(&["a.txt"]), [""; 0]);
    look(&mut rig);
    testing::click(&mut rig.visual, "fg-extension-yes");
    let there = |visual: &mut VisualTestContext| visual.update(|_, cx| !extensions::rows(&[], cx).is_empty());
    testing::settle(&mut rig.visual, "it is installed", there);
    assert_eq!(store.all().unwrap().0.len(), 1);
    assert_eq!(rig.rows(&["b.txt", "a.txt"]), ["Count words"]);

    // Another one at the address of this one doesn't take its place.
    let other = store
        .open(&rig.source(&MANIFEST.replace(r#""id":"words""#, r#""id":"other""#)))
        .unwrap();
    rig.visual.update(|_, cx| {
        dialog.update(cx, |dialog, cx| {
            dialog.read(other, Some(("words".into(), "1.0".into())), cx);
            assert!(dialog.asking.is_none());
        });
    });
}

#[test]
fn everything_it_may_do_is_said_and_what_is_new_too() {
    let of = |rights: &str| {
        let text = format!(
            r#"{{"id":"a","name":"A","version":"1","rights":{rights},"previews":[{{"id":"p","endings":["abc"]}}]}}"#
        );
        Manifest::read(&text).unwrap()
    };
    let all = of(r#"{"read":"folder","write":true,"hosts":["api.example.com"],"clipboard":true}"#);
    let said = may(&all, None);
    assert_eq!(said.len(), 5);
    assert!(said.iter().all(|one| !one.new), "all of it is, so nothing is marked");
    for part in [
        "everything in the folder",
        ".abc",
        "Make new files",
        "api.example.com",
        "clipboard",
    ] {
        assert!(said.iter().any(|one| one.says.contains(part)), "{part}");
    }
    assert!(
        said.iter()
            .any(|one| one.says.contains("send them what it sees or reads"))
    );
    let old = Agreed::of(&of(r#"{"read":"selection","write":true}"#));
    let new: Vec<bool> = may(&all, Some(&old)).iter().map(|one| one.new).collect();
    assert_eq!(new, [true, true, false, true, false]);
}

#[test]
fn names_that_go_out_are_said_and_many_kinds_hide_nothing() {
    let endings: Vec<String> = (0..90).map(|at| format!("\"kind{at}\"")).collect();
    let text = format!(
        r#"{{"id":"a","name":"A","version":"1","rights":{{"hosts":["api.example.com"]}},
            "commands":[{{"id":"c","title":"C"}}],"previews":[{{"id":"p","endings":[{}]}}]}}"#,
        endings.join(",")
    );
    let manifest = Manifest::read(&text).unwrap();
    let said: Vec<String> = may(&manifest, None).iter().map(|one| one.says.to_string()).collect();
    assert!(said[0].contains("api.example.com"), "{said:?}");
    assert!(said[1].contains("names, places and sizes"));
    assert!(said[2].contains("and 78 more") && said[2].len() < 300, "{}", said[2]);
    let old = Agreed {
        shows: ["kind1".to_owned()].into(),
        ..Agreed::of(&manifest)
    };
    let new: Vec<bool> = may(&manifest, Some(&old)).iter().map(|one| one.new).collect();
    assert_eq!(new, [false, false, true]);
}
