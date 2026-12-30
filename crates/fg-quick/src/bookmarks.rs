//! The bookmarks of the browsers on this PC. Only the files that hold them are read, and nothing is written.

use glint_win::sqlite::{Database, Value};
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
/// The largest file that is read, and the most bookmarks taken from all of them.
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
        folders_in(&local.join(data)).map(move |profile| (browser, profile.join("Bookmarks")))
    });
    let firefox = folders_in(&roaming.join(PROFILES)).map(|profile| (FIREFOX, profile.join("places.sqlite")));
    let mut found: Vec<Source> = chrome
        .chain(firefox)
        .filter_map(|(browser, file)| {
            let about = fs::metadata(&file)
                .ok()
                .filter(|about| about.is_file() && about.len() <= LARGEST)?;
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

/// The bookmarks in `sources`. An address that several have is there once.
#[must_use]
pub fn read(sources: &[Source]) -> Vec<Bookmark> {
    let mut all = Vec::new();
    for source in sources {
        if source.browser == FIREFOX {
            of_firefox(&source.file, &mut all);
        } else if let Some(json) = fs::read(&source.file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        {
            of_chrome(&json, source.browser, &mut all);
        }
    }
    let mut seen = HashSet::new();
    all.retain(|one| seen.insert(one.address.clone()));
    all.truncate(MOST);
    all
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

/// Those in what Chrome wrote: folders in folders, under `roots`.
fn of_chrome(json: &Json, browser: &'static str, to: &mut Vec<Bookmark>) {
    let roots = json.get("roots").and_then(Json::as_object);
    let mut waiting: Vec<&Json> = roots.into_iter().flat_map(|roots| roots.values()).collect();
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
fn of_firefox(file: &Path, to: &mut Vec<Bookmark>) {
    const SQL: &str = "SELECT b.title, p.url FROM moz_bookmarks b JOIN moz_places p ON p.id = b.fk \
                       WHERE b.type = 1 AND b.title IS NOT NULL ORDER BY b.id";
    let Ok(database) = Database::open(file) else { return };
    // What was read before it failed counts.
    let _ = database.read(SQL, WITHIN, |row| {
        if let [Value::Text(name), Value::Text(address)] = &row[..] {
            add(name, address, FIREFOX, to);
        }
        if to.len() < MOST {
            ControlFlow::Continue(())
        } else {
            ControlFlow::Break(())
        }
    });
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
                "other": {"type": "folder", "children": []}, "sync_transaction_version": "1"}}"#,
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
        let read: Vec<(String, String)> = read(&found)
            .into_iter()
            .map(|one| (one.name, one.browser.to_owned()))
            .collect();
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
