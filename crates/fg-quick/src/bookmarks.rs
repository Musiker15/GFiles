//! The bookmarks of the browsers on this PC. Only the files that hold them are read, and nothing is written.

use glint_win::sqlite::{Database, SqliteError, Value};
use serde_json::Value as Json;
use std::collections::HashSet;
use std::fs;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// A bookmark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bookmark {
    /// What it is called. Its address where it has no name.
    pub name: String,
    /// The address, one of the web's.
    pub address: String,
    /// The browser it is in.
    pub browser: &'static str,
}

/// The browsers that keep bookmarks as Chrome does, each with where its data is under `%LOCALAPPDATA%`.
const LIKE_CHROME: &[(&str, &str)] = &[
    ("Microsoft Edge", r"Microsoft\Edge\User Data"),
    ("Google Chrome", r"Google\Chrome\User Data"),
    ("Brave", r"BraveSoftware\Brave-Browser\User Data"),
    ("Vivaldi", r"Vivaldi\User Data"),
];
const FIREFOX: &str = "Mozilla Firefox";
/// Firefox's profiles, under `%APPDATA%`.
const PROFILES: &str = r"Mozilla\Firefox\Profiles";
/// What Chrome and those like it call the files: the bookmarks of the PC, and those of the account signed in to.
const FILES: [&str; 2] = ["Bookmarks", "AccountBookmarks"];
/// The largest of these that is read, all of which goes into memory, and the most bookmarks taken from all of them.
const LARGEST: u64 = 64 << 20;
const MOST: usize = 50_000;
/// How long reading Firefox's file may take.
const WITHIN: Duration = Duration::from_secs(5);

/// A file with bookmarks, as it was when it was looked at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    file: PathBuf,
    browser: &'static str,
    changed: Option<SystemTime>,
}

/// The files with bookmarks: of each browser's every profile. `local` is `%LOCALAPPDATA%`, `roaming` `%APPDATA%`. Two
/// lists that are the same say that nothing has changed.
#[must_use]
pub fn sources(local: &Path, roaming: &Path) -> Vec<Source> {
    let chrome = LIKE_CHROME.iter().flat_map(|&(browser, data)| {
        let profiles = folders_in(&local.join(data));
        profiles.flat_map(move |profile| FILES.map(|file| (browser, profile.join(file))))
    });
    let firefox = folders_in(&roaming.join(PROFILES)).map(|profile| (FIREFOX, profile.join("places.sqlite")));
    let mut found: Vec<Source> = chrome
        .chain(firefox)
        .filter_map(|(browser, file)| {
            let about = fs::metadata(&file)
                .ok()
                .filter(|about| about.is_file() && (browser == FIREFOX || about.len() <= LARGEST))?;
            Some(Source {
                file,
                browser,
                changed: about.modified().ok(),
            })
        })
        .collect();
    found.sort_by(|a, b| a.file.cmp(&b.file));
    found
}

fn folders_in(folder: &Path) -> impl Iterator<Item = PathBuf> + use<> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries.map(|entry| entry.path()).filter(|path| path.is_dir())
}

/// The bookmarks in `sources`, and those of the files that could be read: the browser may be writing one just now, and it is
/// to be read another time. An address that several have is there once.
#[must_use]
pub fn read(sources: &[Source]) -> (Vec<Bookmark>, Vec<Source>) {
    let mut all = Vec::new();
    let mut done = Vec::new();
    for source in sources {
        let is_read = if source.browser == FIREFOX {
            of_firefox(&source.file, &mut all).is_ok()
        } else if let Ok(bytes) = fs::read(&source.file) {
            // One that isn't what it should be isn't better the next time.
            if let Ok(json) = serde_json::from_slice(&bytes) {
                of_chrome(&json, source.browser, &mut all);
            }
            true
        } else {
            false
        };
        done.extend(is_read.then(|| source.clone()));
    }
    let mut seen = HashSet::new();
    all.retain(|one| seen.insert(one.address.clone()));
    all.truncate(MOST);
    (all, done)
}

/// Whether `address` is one of the web's. A bookmark can also be a script, a file or a page of the browser's own.
#[must_use]
pub fn is_web(address: &str) -> bool {
    let start = |scheme: &str| {
        address
            .get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    };
    let rest = if start("https://") {
        address.get(8..)
    } else if start("http://") {
        address.get(7..)
    } else {
        None
    };
    rest.is_some_and(|rest| !rest.is_empty()) && !address.contains(|c: char| c.is_whitespace() || c.is_control())
}

/// The server in `address`, without `www.`, for finding a bookmark by it.
#[must_use]
pub fn server_of(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let server = rest.split(['/', '?', '#']).next().unwrap_or_default();
    // What comes before an `@` is no server.
    let server = server.rsplit('@').next().unwrap_or_default();
    server.strip_prefix("www.").unwrap_or(server)
}

fn add(name: &str, address: &str, browser: &'static str, to: &mut Vec<Bookmark>) {
    if is_web(address) && to.len() < MOST {
        let name = name.trim();
        to.push(Bookmark {
            name: if name.is_empty() { address } else { name }.to_owned(),
            address: address.to_owned(),
            browser,
        });
    }
}

/// Those in what Chrome wrote: folders in folders, under `roots`. Vivaldi has its bin for them there too.
fn of_chrome(json: &Json, browser: &'static str, to: &mut Vec<Bookmark>) {
    let roots = json.get("roots").and_then(Json::as_object);
    let mut waiting: Vec<&Json> = roots
        .into_iter()
        .flatten()
        .filter(|(name, _)| *name != "trash")
        .map(|(_, root)| root)
        .collect();
    waiting.reverse();
    while let Some(one) = waiting.pop() {
        let text = |key: &str| one.get(key).and_then(Json::as_str).unwrap_or_default();
        if text("type") == "url" {
            add(text("name"), text("url"), browser, to);
        }
        let inside = one.get("children").and_then(Json::as_array);
        waiting.extend(inside.into_iter().flatten().rev());
    }
}

/// Those in Firefox's file, which it may have open. A tag is one there too, without a name.
///
/// # Errors
///
/// When it can't be read to its end. What was read before that is there.
fn of_firefox(file: &Path, to: &mut Vec<Bookmark>) -> Result<(), SqliteError> {
    const SQL: &str = "SELECT b.title, p.url FROM moz_bookmarks b JOIN moz_places p ON p.id = b.fk \
                       WHERE b.type = 1 AND b.title IS NOT NULL ORDER BY b.id";
    let read = Database::open(file)?.read(SQL, WITHIN, |row| {
        if let [Value::Text(name), Value::Text(address)] = &row[..] {
            add(name, address, FIREFOX, to);
        }
        if to.len() < MOST {
            ControlFlow::Continue(())
        } else {
            ControlFlow::Break(())
        }
    });
    read.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn those_of_every_profile_are_found_and_each_address_once() {
        let root = std::env::temp_dir().join(format!("fg-quick-bookmarks-{}", std::process::id()));
        let (local, roaming) = (root.join("local"), root.join("roaming"));
        let write = |data: &str, profile: &str, text: &str| {
            let folder = local.join(data).join(profile);
            fs::create_dir_all(&folder).expect("a folder of the test's");
            fs::write(folder.join("Bookmarks"), text).expect("a file of the test's");
        };
        write(
            LIKE_CHROME[0].1,
            "Default",
            r#"{"roots": {"bookmark_bar": {"type": "folder", "name": "Bar", "children": [
                {"type": "url", "name": "Rust", "url": "https://www.rust-lang.org/"},
                {"type": "folder", "name": "More", "children": [
                    {"type": "url", "name": "", "url": "http://example.org/a"},
                    {"type": "url", "name": "A script", "url": "javascript:alert(1)"},
                    {"type": "url", "name": "A file", "url": "file:///C:/Windows/System32/cmd.exe"}]}]},
                "other": {"type": "folder", "children": []}, "sync_transaction_version": "1",
                "trash": {"type": "folder", "children": [{"type": "url", "name": "Thrown away", "url": "https://a.example/"}]}}}"#,
        );
        write(
            LIKE_CHROME[2].1,
            "Profile 1",
            r#"{"roots": {"other": {"children": [{"type": "url", "name": "Rust again", "url": "https://www.rust-lang.org/"},
                {"type": "url", "name": "Wien", "url": "https://wien.example/"}]}}}"#,
        );
        write(LIKE_CHROME[1].1, "Default", "no JSON at all");
        let found = sources(&local, &roaming);
        assert_eq!(found.len(), 3);
        assert_eq!(found, sources(&local, &roaming), "nothing has changed");
        let (all, done) = read(&found);
        assert_eq!(done, found, "the broken one isn't tried again until it is written");
        let read: Vec<(String, String)> = all.into_iter().map(|one| (one.name, one.browser.to_owned())).collect();
        let is = |name: &str, browser: &str| (name.to_owned(), browser.to_owned());
        assert_eq!(
            read,
            [
                is("Rust again", "Brave"),
                is("Wien", "Brave"),
                is("http://example.org/a", "Microsoft Edge")
            ]
        );
        let _ = fs::remove_dir_all(&root);
    }

    fn folder(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("fg-quick-{name}-{}", std::process::id()));
        fs::create_dir_all(&root).expect("a folder of the test's");
        root
    }

    fn names(all: &[Bookmark]) -> Vec<&str> {
        all.iter().map(|one| one.name.as_str()).collect()
    }

    #[test]
    fn those_of_firefox_are_read_while_it_has_them_open() {
        let root = folder("firefox");
        let profile = root.join(PROFILES).join("a.default");
        fs::create_dir_all(&profile).expect("a folder of the test's");
        let file = profile.join("places.sqlite");
        let open = glint_win::sqlite::testing::make(
            &file,
            &[
                "CREATE TABLE moz_places(id INTEGER PRIMARY KEY, url TEXT)",
                "CREATE TABLE moz_bookmarks(id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER, title TEXT)",
                "INSERT INTO moz_places VALUES (1, 'https://one.example/'), (2, 'https://two.example/'), (3, 'about:config')",
                // Two bookmarks, a folder, a tag, and a page of its own.
                "INSERT INTO moz_bookmarks VALUES (1, 1, 1, 'One'), (2, 1, 2, ''), (3, 2, NULL, 'Folder'), \
                 (0, 1, 1, NULL), (5, 1, 3, 'Settings')",
                "BEGIN EXCLUSIVE",
            ],
        );
        let found = sources(&root, &root);
        let (all, done) = read(&found);
        assert_eq!((names(&all), done), (vec!["One", "https://two.example/"], found));
        assert_eq!(all[0].browser, FIREFOX);
        drop(open);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_file_that_cant_be_read_now_is_one_for_the_next_time() {
        use std::os::windows::fs::OpenOptionsExt as _;
        let root = folder("locked");
        let profile = root.join(LIKE_CHROME[1].1).join("Default");
        fs::create_dir_all(&profile).expect("a folder of the test's");
        let one = |name: &str| {
            format!(
                r#"{{"roots": {{"other": {{"children": [{{"type": "url", "name": "{name}", "url": "https://{name}.example"}}]}}}}}}"#
            )
        };
        fs::write(profile.join("Bookmarks"), one("pc")).expect("a file of the test's");
        fs::write(profile.join("AccountBookmarks"), one("account")).expect("a file of the test's");
        let found = sources(&root, &root);
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(profile.join("Bookmarks"));
        let (all, done) = read(&found);
        assert_eq!((names(&all), done.len()), (vec!["account"], 1));
        drop(held);
        assert_eq!(read(&found).1, found);
        // One of Chrome's that is too big isn't looked at, one of Firefox's is.
        let big = |file: &Path| {
            fs::create_dir_all(file.parent().expect("a folder")).expect("a folder of the test's");
            fs::File::create(file)
                .and_then(|file| file.set_len(LARGEST + 1))
                .expect("a big file");
        };
        big(&profile.join("Bookmarks"));
        big(&root.join(PROFILES).join("a").join("places.sqlite"));
        let found: Vec<_> = sources(&root, &root).into_iter().map(|one| one.browser).collect();
        assert_eq!(found, ["Google Chrome", FIREFOX]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn only_addresses_of_the_web_count() {
        for address in ["https://example.org", "HTTP://example.org/a b".trim_end_matches(" b")] {
            assert!(is_web(address), "{address}");
        }
        for address in [
            "",
            "https://",
            "javascript:alert(1)",
            "file:///C:/a.exe",
            "ms-settings:",
            "C:\\a.exe",
            "https://a b",
            "ü",
        ] {
            assert!(!is_web(address), "{address}");
        }
        assert_eq!(server_of("https://www.example.org/a?b"), "example.org");
        assert_eq!(server_of("https://bank.example@evil.example/"), "evil.example");
    }
}
