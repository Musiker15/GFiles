//! What extensions may do and what they can't, over pipes in this process. `tests/process.rs` has the real one.

use super::*;
use crate::manifest::is_id;
use crate::reach::Reach;
use crate::worker::beside;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// A folder that goes when it is dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let own = MADE.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("fg-extensions ä {}-{own}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        // As Windows has it, not with a short name.
        let real = fs::canonicalize(&folder).unwrap();
        Self(PathBuf::from(real.to_str().unwrap().trim_start_matches(r"\\?\")))
    }

    fn put(&self, name: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name.replace('/', "\\"));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path
    }

    fn text(&self, name: &str) -> String {
        self.0.join(name).to_str().unwrap().to_owned()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn manifest(rights: &str) -> String {
    format!(
        r#"{{"id":"one","name":"One","version":"1.0","rights":{rights},
            "commands":[{{"id":"go","title":"Go"}}],"previews":[{{"id":"show","endings":["X"]}}]}}"#
    )
}

/// An extension whose script is `script`, with what it is allowed.
fn extension(at: &Scratch, script: &str, rights: &str) -> Installed {
    at.put("extension/main.js", script);
    Installed {
        manifest: Manifest::read(&manifest(rights)).unwrap(),
        folder: at.0.join("extension"),
        on: true,
        wants_more: false,
        from: None,
    }
}

/// Runs `part` of it on `items` in `folder`, with the JavaScript on a thread.
fn run_here(one: &Installed, part: Part<'_>, items: &[PathBuf], folder: &Path) -> (Result<Outcome, Error>, String) {
    let items: Vec<Item> = items
        .iter()
        .map(|path| Item {
            path: path.clone(),
            folder: path.is_dir(),
            size: 3,
        })
        .collect();
    let job = Job {
        extension: one,
        part,
        items: &items,
        folder: Some(folder),
        language: "de",
        closed: &[],
    };
    let (asked, asks) = io::pipe().unwrap();
    let (told, tells) = io::pipe().unwrap();
    let thread = std::thread::Builder::new().stack_size(8 << 20);
    let thread = thread.spawn(move || worker::serve(told, asks)).unwrap();
    let mut log = String::new();
    let came = run::serve(&job, asked, tells, &AtomicBool::new(false), &|_, _| {}, &mut log);
    let _ = thread.join();
    (came, log)
}

#[test]
fn a_manifest_says_what_is_wrong_with_it() {
    let good = manifest("{}");
    let read = Manifest::read(&good).unwrap();
    assert_eq!(read.previews[0].endings, ["x"], "endings are in small letters");
    let wrong = |from: &str, to: &str| {
        assert!(good.contains(from), "{from}");
        matches!(Manifest::read(&good.replace(from, to)), Err(Error::Manifest(_)))
    };
    // A right that this version doesn't know isn't left out silently.
    assert!(wrong("\"rights\":{}", "\"rights\":{\"run\":true}"));
    assert!(wrong("\"rights\":{}", "\"rights\":{\"hosts\":[\"192.168.0.1\"]}"));
    assert!(wrong("\"rights\":{}", "\"rights\":{\"hosts\":[\"*.example.com\"]}"));
    assert!(wrong("\"id\":\"one\"", "\"id\":\"..\\\\x\""));
    assert!(wrong("\"id\":\"one\"", "\"id\":\"con\""));
    assert!(
        wrong("\"name\":\"One\"", "\"name\":\"O\\u202ene\""),
        "it turns the text around"
    );
    assert!(wrong("\"name\":\"One\"", "\"name\":\" \""));
    assert!(wrong(
        "\"version\":\"1.0\"",
        "\"version\":\"1.0\",\"main\":\"../main.js\""
    ));
    assert!(wrong("[\"X\"]", "[]"));
    assert!(["", ".", "-a", "A", "a b", "com1", "ä"].iter().all(|id| !is_id(id)));
}

#[test]
fn more_rights_are_more_and_fewer_are_not() {
    let rights = |text: &str| serde_json::from_str::<Rights>(text).unwrap();
    let old = rights(r#"{"read":"selection","hosts":["a.example.com"]}"#);
    assert!(rights("{}").within(&old) && old.within(&old));
    for more in [
        r#"{"read":"folder"}"#,
        r#"{"write":true}"#,
        r#"{"clipboard":true}"#,
        r#"{"hosts":["a.example.com","b.example.com"]}"#,
    ] {
        assert!(!rights(more).within(&old), "{more}");
    }
}

#[test]
fn a_command_is_offered_for_what_it_is_for() {
    let command = |rest: &str| {
        let text = ["{\"id\":\"go\",\"title\":\"Go\"", rest, "}"].concat();
        serde_json::from_str::<Command>(&text).unwrap()
    };
    let fits = |command: &Command, items: &[(bool, &'static str)]| command.fits(items.iter().copied());
    let texts = command(r#","endings":["txt"],"most":2"#);
    assert!(fits(&texts, &[(false, "txt"), (false, "txt")]));
    assert!(!fits(&texts, &[(false, "txt"), (false, "png")]) && !fits(&texts, &[(true, "")]));
    assert!(!fits(&texts, &[(false, "txt"); 3]) && !fits(&texts, &[]));
    let background = command(r#","on":"background""#);
    assert!(fits(&background, &[]) && !fits(&background, &[(false, "txt")]));
    assert!(fits(&command(r#","on":"any""#), &[(false, "txt"), (true, "")]));
}

#[test]
fn only_what_is_allowed_is_read() {
    let at = Scratch::new();
    let (own, _) = (at.put("a/own.txt", "own"), at.put("a/other.txt", "other"));
    at.put("a/sub/deep.txt", "deep");
    at.put("ab/out.txt", "out");
    let items = [own.clone(), at.0.join("a").join("sub")];
    let folder = at.0.join("a");
    let read = |reads: Reads, name: &str| Reach::new(reads, true, &items, Some(&folder)).read(&at.text(name), None);
    let read = |reads: Reads, name: &str| read(reads, &name.replace('/', "\\")).map(|bytes| bytes.len());
    assert!(read(Reads::Nothing, "a/own.txt").is_err());
    assert_eq!(read(Reads::Selection, "a/own.txt"), Ok(3));
    assert_eq!(read(Reads::Selection, "a/OWN.TXT"), Ok(3), "Windows sees one file");
    assert_eq!(read(Reads::Selection, "a/sub/deep.txt"), Ok(4));
    assert!(read(Reads::Selection, "a/other.txt").is_err());
    assert_eq!(read(Reads::Folder, "a/other.txt"), Ok(5));
    for out in [
        "ab/out.txt",
        "a/../ab/out.txt",
        "a/sub/../../ab/out.txt",
        "a/own.txt:stream",
        "a",
    ] {
        assert!(read(Reads::Folder, out).is_err(), "{out}");
    }
    let whole = Reach::new(Reads::Folder, true, &items, Some(&folder));
    for out in ["own.txt", r"\\server\share\x", "C:own.txt", r"\\.\PhysicalDrive0", ""] {
        assert!(whole.read(out, None).is_err(), "{out}");
    }
}

#[test]
fn a_link_doesn_t_lead_out() {
    let at = Scratch::new();
    at.put("secret/key.txt", "key");
    fs::create_dir(at.0.join("a")).unwrap();
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J", &at.text("a\\link"), &at.text("secret")])
        .output()
        .unwrap();
    assert!(made.status.success());
    let folder = at.0.join("a");
    let mut reach = Reach::new(Reads::Folder, true, &[], Some(&folder));
    assert!(at.0.join(r"a\link\key.txt").exists());
    assert!(reach.read(&at.text(r"a\link\key.txt"), None).is_err());
    assert!(reach.list(&at.text(r"a\link"), 100).is_err());
    assert!(reach.write(&at.text(r"a\link\new.txt"), b"x").is_err());
    fs::remove_dir(at.0.join(r"a\link")).unwrap();
}

#[test]
fn new_files_come_into_the_folder_and_never_over_others() {
    let at = Scratch::new();
    let own = at.put("a/own.txt", "own");
    at.put("a/sub/deep.txt", "deep");
    let folder = at.0.join("a");
    let mut reach = Reach::new(Reads::Nothing, true, std::slice::from_ref(&own), Some(&folder)).marked(true);
    reach.write(&at.text(r"a\new.txt"), b"new").unwrap();
    assert_eq!(fs::read(folder.join("new.txt")).unwrap(), b"new");
    let mark = fs::read_to_string(at.text(r"a\new.txt:Zone.Identifier")).unwrap();
    assert!(mark.contains("ZoneId=3"), "{mark}");
    assert_eq!(reach.read(&at.text(r"a\new.txt"), Some(9)).unwrap(), b"new", "its own");
    for taken in [
        r"a\own.txt",
        r"a\new.txt",
        r"a\sub\new.txt",
        "new.txt",
        r"a\con.txt",
        r"a\x.",
        r"a\x:y",
    ] {
        assert!(reach.write(&at.text(taken), b"x").is_err(), "{taken}");
    }
    assert_eq!(fs::read(&own).unwrap(), b"own");
    reach.make_folder(&at.text(r"a\made")).unwrap();
    reach.write(&at.text(r"a\made\in.txt"), b"in").unwrap();

    // Another name: for what is selected, and only a free one.
    assert!(reach.rename(&at.text(r"a\own.txt"), "new.txt").is_err());
    assert!(reach.rename(&at.text(r"a\own.txt"), r"..\up.txt").is_err());
    assert!(reach.rename(&at.text(r"a\sub"), "other").is_err());
    let now = reach.rename(&at.text(r"a\own.txt"), "Own.txt").unwrap();
    assert_eq!(now, at.text(r"a\Own.txt"));
    assert_eq!(fs::read(folder.join("own.txt")).unwrap(), b"own");

    let mut reads = Reach::new(Reads::Folder, false, &[own], Some(&folder));
    assert!(reads.write(&at.text(r"a\no.txt"), b"x").is_err());
    assert!(reads.rename(&at.text(r"a\Own.txt"), "no.txt").is_err());
    let mut closed = Reach::new(Reads::Folder, true, &[], Some(&folder)).closed([at.0.clone()]);
    assert!(closed.write(&at.text(r"a\no.txt"), b"x").is_err());
}

#[test]
fn only_named_servers_are_asked() {
    let hosts = BTreeSet::from(["api.example.com".to_owned()]);
    assert!(net::allowed("https://api.example.com/a?b", &hosts).is_ok());
    for other in [
        "http://api.example.com/",
        "https://example.com/",
        "https://api.example.com.evil.net/",
        "https://api.example.com@evil.net/",
        "https://me:word@api.example.com/",
        "https://api.example.com:8443/",
        "file:///C:/x",
        "",
    ] {
        assert!(net::allowed(other, &hosts).is_err(), "{other}");
    }
}

#[test]
fn a_command_does_what_it_may() {
    let at = Scratch::new();
    let own = at.put("a/own ä.txt", "zwölf Wörter");
    let script = r#"
        import { twice } from "./lib/more.js";
        export const commands = {
          async go({ folder, items }) {
            const text = await Promise.resolve(gfiles.readText(items[0].path));
            gfiles.write(folder + "\\made.txt", twice(text) + " 🙂");
            gfiles.copyText(items[0].name);
            console.log("länge", text.length, { a: 1 });
            return gfiles.language + gfiles.decode(gfiles.read(folder + "\\made.txt")).length;
          },
        };"#;
    let one = extension(&at, script, r#"{"read":"selection","write":true,"clipboard":true}"#);
    at.put("extension/lib/more.js", "export const twice = (text) => text + text;");
    let (came, log) = run_here(&one, Part::Command("go"), &[own], &at.0.join("a"));
    let came = came.unwrap();
    assert_eq!(came.message.as_deref(), Some("de27"), "{log}");
    assert_eq!(came.copied.as_deref(), Some("own ä.txt"));
    assert_eq!(came.made, [at.0.join(r"a\made.txt")]);
    assert_eq!(log, "länge 12 {\"a\":1}\n");
    let made = fs::read_to_string(at.0.join(r"a\made.txt")).unwrap();
    assert_eq!(made, "zwölf Wörterzwölf Wörter 🙂");
}

#[test]
fn what_it_may_not_do_is_thrown() {
    let at = Scratch::new();
    let own = at.put("a/own.txt", "own");
    for (does, allowed) in [
        ("gfiles.read(items[0].path)", "{}"),
        ("gfiles.list(folder)", r#"{"read":"selection"}"#),
        ("gfiles.write(folder + '\\\\x', 'x')", r#"{"read":"folder"}"#),
        ("gfiles.copyText('x')", "{}"),
        (
            "gfiles.fetch('https://example.com/')",
            r#"{"hosts":["api.example.com"]}"#,
        ),
        ("gfiles.asset('../../a/own.txt')", r#"{"read":"folder"}"#),
    ] {
        let script = format!("export const commands = {{ go({{ folder, items }}) {{ {does}; return 'done'; }} }};");
        let one = extension(&at, &script, allowed);
        let (came, _) = run_here(&one, Part::Command("go"), std::slice::from_ref(&own), &at.0.join("a"));
        assert!(matches!(came, Err(Error::Threw(_))), "{does}: {came:?}");
    }
    assert_eq!(fs::read_dir(at.0.join("a")).unwrap().count(), 1);
}

#[test]
fn a_preview_gets_its_file_and_nothing_else() {
    let at = Scratch::new();
    let own = at.put("a/own.x", "a ``` b");
    at.put("a/other.x", "other");
    let all = r#"{"read":"folder","write":true,"clipboard":true,"hosts":["example.com"]}"#;
    let shown = |does: &str| {
        let one = extension(
            &at,
            &format!("export const previews = {{ show({{ item }}) {{ {does} }} }};"),
            all,
        );
        run_here(&one, Part::Preview("show"), std::slice::from_ref(&own), &at.0.join("a")).0
    };
    let text = shown("return { text: gfiles.readText(item.path), language: 'js`' };").unwrap();
    assert_eq!(text.markdown, "````js\na ``` b\n````\n");
    assert_eq!(shown("return { markdown: '# Hi' };").unwrap().markdown, "# Hi");
    for no in [
        "gfiles.read(item.path.replace('own', 'other'))",
        "gfiles.write(item.path + '.new', 'x')",
        "gfiles.copyText('x')",
        "gfiles.fetch('https://example.com/')",
    ] {
        assert!(matches!(shown(no), Err(Error::Threw(_))), "{no}");
    }
}

#[test]
fn javascript_that_goes_wrong_says_so() {
    let at = Scratch::new();
    let came = |script: &str| {
        let one = extension(&at, script, "{}");
        match run_here(&one, Part::Command("go"), &[], &at.0).0 {
            Err(Error::Threw(why)) => why,
            other => panic!("{script}: {other:?}"),
        }
    };
    assert!(came("export const commands = { go() { throw new Error('broken'); } }").contains("broken"));
    assert!(came("export const commands = {").contains("main.js"));
    assert!(came("export const other = 1").contains("no function commands.go"));
    assert!(came("import x from 'fs'").contains("not a script of this extension"));
    assert!(came("export const commands = { go() { const again = () => again() + 1; again(); } }").contains("stack"));
    let much = "export const commands = { go() { const a = []; for (;;) a.push('x'.repeat(1e6) + a.length); } }";
    assert!(!came(much).is_empty(), "it runs out of memory and not the PC");
    assert_eq!(beside("a/main.js", "../b.js").as_deref(), Some("b.js"));
    for out in ["../../b.js", "b.js", "C:/b.js", "./x:y.js"] {
        assert_eq!(beside("a/main.js", out), None, "{out}");
    }
}

#[test]
fn addresses_are_read_as_people_copy_them() {
    let read = |text: &str| Address::parse(text).map(|address| (address.to_string(), address.zip()));
    let (address, zip) = read(" https://github.com/me/tool.git?tab=readme ").unwrap();
    assert_eq!(address, "https://github.com/me/tool");
    assert_eq!(zip, "https://codeload.github.com/me/tool/zip/HEAD");
    let (address, zip) = read("https://www.github.com/me/tool/tree/v1.2/sub/one/").unwrap();
    assert_eq!(address, "https://github.com/me/tool/tree/v1.2/sub/one");
    assert_eq!(zip, "https://codeload.github.com/me/tool/zip/v1.2");
    assert!(read("me/tool").is_ok());
    for no in [
        "",
        "me",
        "https://gitlab.com/me/tool",
        "https://github.com.evil.net/me/tool",
        "https://github.com/me/..",
        "https://github.com/me/tool/issues/1",
        "https://github.com/me/tool/tree/main/../../x",
        "https://github.com/m%65/tool",
    ] {
        assert!(matches!(Address::parse(no), Err(Error::NotGitHub)), "{no}");
    }
    let names = [
        "tool-main/examples/a/extension.json",
        "tool-main/one/extension.json",
        "tool-main/README.md",
    ];
    let names = names.map(str::to_owned);
    assert_eq!(package::root_of(&names, "").as_deref(), Some("tool-main/one/"));
    assert_eq!(
        package::root_of(&names, "examples/a").as_deref(),
        Some("tool-main/examples/a/")
    );
    assert_eq!(package::root_of(&names, "examples"), None);
    let spaced = Address::parse("https://github.com/me/tool/tree/main/my%20folder/100%25").unwrap();
    assert_eq!(spaced.inside, "my folder/100%");
    assert_eq!(Address::parse(&spaced.to_string()).unwrap(), spaced);
    assert!(Address::parse("https://github.com/me/tool/tree/main/%2e%2e/x").is_err());
}

fn zipped(at: &Scratch, files: &[(&str, &str)]) -> PathBuf {
    let path = at.0.join("one.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
    for (name, text) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        io::Write::write_all(&mut zip, text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    path
}

#[test]
fn a_zip_puts_nothing_beside_the_extension() {
    let at = Scratch::new();
    let store = Store::new(at.0.join("store"));
    let manifest = manifest("{}");
    let ready = store
        .open(&zipped(
            &at,
            &[("x/extension.json", &manifest), ("x/main.js", "1"), ("out.txt", "out")],
        ))
        .unwrap();
    assert!(ready.folder.join("main.js").exists() && !ready.folder.join("out.txt").exists());
    let copy = ready.folder.clone();
    drop(ready);
    assert!(!copy.exists(), "a copy that isn't installed goes");
    for bad in ["../out.js", "a/../../out.js", "C:/out.js", "a:b.js", "/out.js"] {
        let zip = zipped(&at, &[("extension.json", &manifest), ("main.js", "1"), (bad, "bad")]);
        assert!(matches!(store.open(&zip), Err(Error::Zip)), "{bad}");
    }
    assert!(matches!(
        store.open(&zipped(&at, &[("a.txt", "a")])),
        Err(Error::NoManifest)
    ));
    let broken = at.put("broken.zip", "no zip");
    assert!(matches!(store.open(&broken), Err(Error::Zip)));
    assert!(
        matches!(store.open(&at.0), Err(Error::NoManifest)),
        "a folder that is none isn't copied"
    );
    assert_eq!(fs::read_dir(store.folder()).unwrap().count(), 0);
}

#[test]
fn one_that_wants_more_than_was_agreed_to_is_off() {
    let at = Scratch::new();
    let store = Store::new(at.0.join("store"));
    let source = at.0.join("source");
    at.put("source/main.js", "1");
    at.put("source/.git/config", "x");
    let install = |rights: &str| {
        at.put("source/extension.json", manifest(rights));
        store.install(&store.open(&source).unwrap()).unwrap();
    };
    let on = || store.all().unwrap().0.first().map(|one| one.on);
    install(r#"{"read":"selection"}"#);
    assert_eq!(on(), Some(true));
    assert!(!store.folder().join("one").join(".git").exists());
    // Someone, or something, changes the files that are installed.
    let installed = store.folder().join("one").join("extension.json");
    fs::write(&installed, manifest(r#"{"read":"folder"}"#)).unwrap();
    assert_eq!(on(), Some(false));
    install(r#"{"read":"folder"}"#);
    assert_eq!(on(), Some(true));
    store.turn("one", false).unwrap();
    assert_eq!(on(), Some(false));
    fs::write(&installed, "{").unwrap();
    let (all, wrong) = store.all().unwrap();
    assert!(all.is_empty() && wrong.len() == 1);
    store.remove("..").unwrap();
    store.remove("one").unwrap();
    assert_eq!(on(), None);
    let left: Vec<_> = fs::read_dir(store.folder())
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    assert_eq!(left, ["extensions.json"]);
}

/// An extension that may write but not read makes folders, and gives what is selected the name one of them had.
#[test]
fn a_new_name_opens_nothing() {
    let at = Scratch::new();
    at.put("a/Secret/.ssh/id_rsa", "key");
    let folder = at.0.join("a");
    let selected = [folder.join("Secret")];
    let mut reach = Reach::new(Reads::Nothing, true, &selected, Some(&folder));
    let path = |name: &str| at.text(&["a\\", name].concat());
    reach.make_folder(&path("t")).unwrap();
    reach.make_folder(&path(r"t\.ssh")).unwrap();
    reach.write(&path(r"t\.ssh\id_rsa"), b"mine").unwrap();
    reach.rename(&path("t"), "away").unwrap();
    reach.rename(&path("Secret"), "t").unwrap();
    assert!(reach.list(&path(r"t\.ssh"), 100).is_err());
    assert!(reach.read(&path(r"t\.ssh\id_rsa"), None).is_err());
    assert!(reach.write(&path(r"t\.ssh\new"), b"x").is_err());
    // What it made went along.
    assert_eq!(reach.read(&path(r"away\.ssh\id_rsa"), None).unwrap(), b"mine");
    let made: Vec<_> = reach.made.iter().map(|made| made.shown.clone()).collect();
    assert_eq!(
        made,
        ["away", r"away\.ssh", r"away\.ssh\id_rsa"].map(|name| folder.join(name))
    );
    // What may be read can be read under its new name, and only that.
    let mut reads = Reach::new(Reads::Selection, true, &[folder.join("t")], Some(&folder));
    reads.rename(&path("t"), "Secret").unwrap();
    assert_eq!(reads.read(&path(r"Secret\.ssh\id_rsa"), None).unwrap(), b"key");
    reads.make_folder(&path("t")).unwrap();
    fs::write(folder.join(r"t\other"), "other").unwrap();
    assert!(reads.read(&path(r"t\other"), None).is_err());
}

#[test]
fn a_name_that_only_looks_the_same_is_another_file() {
    let at = Scratch::new();
    let own = at.put("k.txt", "own");
    at.put("\u{212a}.txt", "other");
    let reach = Reach::new(Reads::Selection, false, &[own], None);
    assert_eq!(reach.read(&at.text("K.TXT"), None).unwrap(), b"own");
    assert!(reach.read(&at.text("\u{212a}.txt"), None).is_err());
}

#[test]
fn names_can_be_seen_and_are_what_they_say() {
    let with = |name: &str| Manifest::read(&manifest("{}").replace(r#""name":"One""#, &[r#""name":"#, name].concat()));
    for no in [
        "{}",
        r#"{"de":"Eins"}"#,
        "\"\u{3164}\"",
        "\"\u{2800}\"",
        "\"\u{ad}\"",
        "\"a\u{61c}\"",
        "\"a\u{2028}b\"",
        "\"a\u{e0041}\"",
        r#""…""#,
    ] {
        assert!(with(no).is_err(), "{no}");
    }
    assert!(with(r#"{"en":"One","de":"Eins"}"#).is_ok());
    let Err(Error::Manifest(why)) = with(&format!("\"{}\"", "x".repeat(9000))) else {
        panic!("it is too long");
    };
    assert!(why.len() < 1000);
    for device in ["nul", "com1", "a/aux.txt", "CON .js"] {
        assert!(!manifest::is_inside(device), "{device}");
    }
}

#[test]
fn what_is_too_long_is_cut_or_refused() {
    let at = Scratch::new();
    let big = "x".repeat(3 << 20);
    let own = at.put("a/own.x", &big);
    let one = |does: &str| {
        let script = format!("export const previews = {{ show({{ item }}) {{ {does} }} }};");
        let one = extension(&at, &script, "{}");
        run_here(&one, Part::Preview("show"), std::slice::from_ref(&own), &at.0).0
    };
    let shown = one("return { markdown: gfiles.readText(item.path) };").unwrap();
    assert!(shown.more && shown.markdown.len() == 1 << 20);
    let Err(Error::Threw(why)) = one("throw new Error(gfiles.readText(item.path));") else {
        panic!("it throws");
    };
    assert!(why.len() <= 1000);
    let large = fs::File::create(at.0.join("large")).unwrap();
    large.set_len(65 << 20).unwrap();
    let reach = Reach::new(Reads::Folder, false, &[], Some(&at.0));
    assert!(
        reach.read(&at.text("large"), None).is_err(),
        "not a part of it as if it were all"
    );
    assert_eq!(reach.read(&at.text("large"), Some(5)).unwrap().len(), 5);

    let one = extension(&at, "export const commands = { go() {} };", "{}");
    let long = "x".repeat(200);
    let many: Vec<PathBuf> = (0..150_000)
        .map(|at| PathBuf::from(format!("C:\\{long}\\{at}")))
        .collect();
    assert!(matches!(
        run_here(&one, Part::Command("go"), &many, &at.0).0,
        Err(Error::TooMany)
    ));
}

#[test]
fn one_that_shows_more_kinds_is_off_too() {
    let at = Scratch::new();
    let store = Store::new(at.0.join("store"));
    at.put("source/main.js", "1");
    at.put("source/extension.json", manifest("{}"));
    store.install(&store.open(&at.0.join("source")).unwrap()).unwrap();
    let installed = store.folder().join("one").join("extension.json");
    fs::write(&installed, manifest("{}").replace(r#"["X"]"#, r#"["X","pdf"]"#)).unwrap();
    let one = |store: &Store| store.all().unwrap().0.remove(0);
    assert!(!one(&store).on && one(&store).wants_more);
    store.turn("one", true).unwrap();
    assert!(!one(&store).on, "the box doesn't agree to anything");
    // One that can't be taken out of the list stays, with its files.
    let list = store.folder().join("extensions.json");
    let kept = fs::OpenOptions::new().read(true).open(&list).unwrap();
    let mut rights = fs::metadata(&list).unwrap().permissions();
    rights.set_readonly(true);
    fs::set_permissions(&list, rights.clone()).unwrap();
    assert!(store.remove("one").is_err());
    assert!(installed.exists());
    drop(kept);
    #[expect(clippy::permissions_set_readonly_false, reason = "Windows has the one flag")]
    rights.set_readonly(false);
    fs::set_permissions(&list, rights).unwrap();
}
