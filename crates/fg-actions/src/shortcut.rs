//! Making shortcuts: to an item, to a program with its arguments, or to an address in the web.

use glint_model::paths::into_text;
use glint_win::shell::Shortcut;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};

/// Where a shortcut leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// To a file or a folder, with what a program is given.
    Item {
        /// The whole path.
        path: PathBuf,
        /// What follows it, as it was typed.
        arguments: String,
    },
    /// To an address of the web.
    Web(String),
}

impl Target {
    /// What the shortcut is called unless someone says otherwise: the item's name, or the address' server.
    #[must_use]
    pub fn name(&self) -> OsString {
        match self {
            // A drive has no name of its own.
            Self::Item { path, .. } => path.file_name().map_or_else(
                || into_text(path).trim_end_matches(['\\', ':']).to_owned().into(),
                OsStr::to_os_string,
            ),
            Self::Web(address) => {
                let rest = address.split_once("//").map_or(address.as_str(), |(_, rest)| rest);
                let server = rest.split(['/', '?', '#']).next().unwrap_or_default();
                let server = server.rsplit_once('@').map_or(server, |(_, server)| server);
                server.split(':').next().unwrap_or_default().into()
            }
        }
    }

    fn extension(&self) -> &'static str {
        match self {
            Self::Item { .. } => ".lnk",
            Self::Web(_) => ".url",
        }
    }
}

/// Where `typed` leads: to a whole path, in quotes or not, with a program's arguments behind it, to a program that
/// `find` knows the place of, or to the web. `exists` says whether something is at a path. None for what leads nowhere.
#[must_use]
pub fn target_of(
    typed: &str,
    exists: &dyn Fn(&Path) -> bool,
    find: &dyn Fn(&str) -> Option<PathBuf>,
) -> Option<Target> {
    let typed = typed.trim();
    if let Some(address) = fg_properties::web_address(typed, "") {
        return Some(Target::Web(address.to_owned()));
    }
    let whole = |text: &str| {
        Path::new(text)
            .is_absolute()
            .then(|| PathBuf::from(text))
            .filter(|path| exists(path))
    };
    let item = |path: PathBuf, arguments: &str| Target::Item {
        path,
        arguments: arguments.trim().to_owned(),
    };
    if let Some(quoted) = typed.strip_prefix('"') {
        let (path, arguments) = quoted.split_once('"')?;
        return whole(path).or_else(|| find(path)).map(|path| item(path, arguments));
    }
    if let Some(path) = whole(typed) {
        return Some(item(path, ""));
    }
    // The longest beginning that is there: a path can have spaces in it.
    let ends = typed
        .char_indices()
        .rev()
        .filter(|(_, letter)| *letter == ' ')
        .map(|(at, _)| at);
    for end in ends {
        let (path, arguments) = typed.split_at(end);
        if let Some(path) = whole(path.trim_end()) {
            return Some(item(path, arguments));
        }
    }
    let (program, arguments) = typed.split_once(' ').unwrap_or((typed, ""));
    find(program).map(|path| item(path, arguments))
}

/// Where the program `name` is that Windows finds by that alone, as `notepad`.
#[must_use]
pub fn find_program(name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.contains(['\\', '/', ':']) {
        return None;
    }
    let folders: Vec<PathBuf> = std::env::split_paths(&std::env::var_os("PATH")?).collect();
    let names = ["", ".exe", ".com", ".bat", ".cmd"].map(|extension| format!("{name}{extension}"));
    let is_program = |path: &Path| {
        let extension = path
            .extension()
            .and_then(OsStr::to_str)
            .unwrap_or_default()
            .to_lowercase();
        matches!(&*extension, "exe" | "com" | "bat" | "cmd") && path.is_file()
    };
    folders
        .iter()
        .filter(|folder| folder.is_absolute())
        .flat_map(|folder| names.iter().map(|name| folder.join(name)))
        .find(|path| is_program(path))
}

/// What a shortcut beside the item `name` is called: as this PC's Windows is set to, or as `usual` has it, where `{name}`
/// stands for the item's name.
#[must_use]
pub fn link_name(name: &OsStr, usual: &str) -> OsString {
    let own = windows_registry::CURRENT_USER
        .open(r"Software\Microsoft\Windows\CurrentVersion\Explorer\NamingTemplates")
        .and_then(|key| key.get_string("ShortcutNameTemplate"))
        .ok();
    link_name_by(name, own.as_deref(), usual)
}

/// [`link_name`] with what Windows is set to: `"%s.lnk"`, in quotes.
fn link_name_by(name: &OsStr, own: Option<&str>, usual: &str) -> OsString {
    let template = own
        .map(|own| own.trim().trim_matches('"'))
        .and_then(|own| own.strip_suffix(".lnk").or_else(|| own.strip_suffix(".LNK")))
        .and_then(|own| own.split_once("%s"));
    let (before, after) = template.or_else(|| usual.split_once("{name}")).unwrap_or_default();
    let mut made = OsString::from(before);
    made.push(name);
    made.push(after);
    made
}

/// The first name in `folder` that nothing has: `name` with `extension`, else with a number before that.
#[must_use]
pub fn free_name(folder: &Path, name: &OsStr, extension: impl AsRef<OsStr>) -> PathBuf {
    let extension = extension.as_ref();
    let numbered = |n: u32| {
        let mut name = name.to_os_string();
        if n > 1 {
            name.push(format!(" ({n})"));
        }
        name.push(extension);
        folder.join(name)
    };
    let mut n = 1;
    loop {
        let path = numbered(n);
        // Also a link that leads nowhere is something.
        if n == u32::MAX || std::fs::symlink_metadata(&path).is_err() {
            return path;
        }
        n += 1;
    }
}

/// Makes a shortcut to `target` in `folder` called `name`, or `name (2)` where that is taken, and says where it is.
///
/// # Errors
///
/// When Windows can't make or save it.
pub fn make(target: &Target, folder: &Path, name: &OsStr) -> io::Result<PathBuf> {
    let made = free_name(folder, name, target.extension());
    match target {
        Target::Item { path, arguments } => {
            fg_properties::in_sta(|| {
                let shortcut = Shortcut::new().map_err(io::Error::other)?;
                shortcut.set_target(path).map_err(io::Error::other)?;
                if let Some(folder) = path.parent().filter(|_| !path.is_dir()) {
                    // It only says where a program starts.
                    let _ = shortcut.set_working_folder(folder);
                }
                shortcut.save(&made).map_err(io::Error::other)
            })?;
            if !arguments.is_empty() {
                let before = fg_properties::read_link(&made)?;
                let after = fg_properties::Link {
                    arguments: arguments.clone(),
                    ..before.clone()
                };
                fg_properties::write_link(&made, &before, &after)?;
            }
        }
        Target::Web(address) => std::fs::write(&made, format!("[InternetShortcut]\r\nURL={address}\r\n"))?,
    }
    Ok(made)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A folder of a test's own in `%TEMP%`, gone when it is dropped.
    pub(crate) struct Dir(PathBuf);

    impl Dir {
        pub(crate) fn new(name: &str) -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let next = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("fg-actions-{name}-{}-{next}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            // As Windows has it, not with a short name.
            let real = std::fs::canonicalize(&dir).unwrap();
            Self(PathBuf::from(real.to_str().unwrap().trim_start_matches(r"\\?\")))
        }

        pub(crate) fn file(&self, path: &str) -> PathBuf {
            let path = self.0.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "x").unwrap();
            path
        }

        pub(crate) fn folder(&self, path: &str) -> PathBuf {
            let path = self.0.join(path);
            std::fs::create_dir_all(&path).unwrap();
            path
        }
    }

    impl std::ops::Deref for Dir {
        type Target = Path;

        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn item(path: &str, arguments: &str) -> Target {
        Target::Item {
            path: path.into(),
            arguments: arguments.into(),
        }
    }

    #[test]
    fn what_is_typed_leads_to_an_item_a_program_or_the_web() {
        let there = [
            r"C:\My files\a.txt",
            r"C:\My files",
            r"C:\Tools\run me.exe",
            r"C:\Windows\notepad.exe",
        ];
        let exists = |path: &Path| there.iter().any(|own| Path::new(own) == path);
        let find = |name: &str| (name == "notepad").then(|| r"C:\Windows\notepad.exe".into());
        let of = |typed| target_of(typed, &exists, &find);
        assert_eq!(of(r" C:\My files\a.txt "), Some(item(r"C:\My files\a.txt", "")));
        assert_eq!(of("\"C:\\My files\""), Some(item(r"C:\My files", "")));
        assert_eq!(
            of("\"C:\\Tools\\run me.exe\" /x \"a b\""),
            Some(item(r"C:\Tools\run me.exe", "/x \"a b\""))
        );
        assert_eq!(
            of(r"C:\Tools\run me.exe /x y"),
            Some(item(r"C:\Tools\run me.exe", "/x y"))
        );
        assert_eq!(
            of("notepad C:\\a.txt"),
            Some(item(r"C:\Windows\notepad.exe", "C:\\a.txt"))
        );
        assert_eq!(
            of("https://example.org/a?b"),
            Some(Target::Web("https://example.org/a?b".into()))
        );
        for nothing in [
            "",
            "\"C:\\My files",
            r"C:\gone",
            "a.txt",
            "javascript:alert(1)",
            "https://",
        ] {
            assert_eq!(of(nothing), None, "{nothing}");
        }
    }

    #[test]
    fn a_program_is_found_by_its_name_alone() {
        let found = find_program("notepad").expect("every Windows has it");
        assert!(found.to_str().unwrap().to_lowercase().ends_with("notepad.exe"));
        for name in ["", "no such program", r"..\notepad", "C:notepad"] {
            assert_eq!(find_program(name), None, "{name}");
        }
    }

    #[test]
    fn a_shortcut_is_called_after_what_it_leads_to() {
        let name = |target: Target| target.name().into_string().unwrap();
        assert_eq!(name(item(r"C:\a\b.txt", "")), "b.txt");
        assert_eq!(name(item(r"D:\", "")), "D");
        for address in [
            "https://me:pw@example.org:8080/a",
            "http://example.org",
            "https://example.org?q",
        ] {
            assert_eq!(name(Target::Web(address.into())), "example.org", "{address}");
        }
    }

    #[test]
    fn beside_an_item_it_has_the_name_windows_is_set_to() {
        let by = |own| {
            link_name_by("a.txt".as_ref(), own, "{name} - Shortcut")
                .into_string()
                .unwrap()
        };
        assert_eq!(by(None), "a.txt - Shortcut");
        assert_eq!(by(Some("\"%s.lnk\"")), "a.txt");
        assert_eq!(by(Some("Link to %s.lnk")), "Link to a.txt");
        assert_eq!(by(Some("nonsense")), "a.txt - Shortcut");
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let dir = Dir::new("free");
        let free = || free_name(&dir, "a.b".as_ref(), ".lnk");
        assert_eq!(free(), dir.join("a.b.lnk"));
        dir.file("a.b.lnk");
        dir.file("a.b (2).lnk");
        assert_eq!(free(), dir.join("a.b (3).lnk"));
    }

    #[test]
    fn shortcuts_are_made_and_lead_where_they_should() {
        let dir = Dir::new("make");
        let file = dir.file("Ä file, with 'marks' & more.txt");
        let target = Target::Item {
            path: file.clone(),
            arguments: "/x \"a b\"".into(),
        };
        let made = make(&target, &dir, "Link".as_ref()).unwrap();
        assert_eq!(made, dir.join("Link.lnk"));
        let link = fg_properties::read_link(&made).unwrap();
        assert_eq!(
            (link.target.as_str(), link.arguments.as_str()),
            (file.to_str().unwrap(), "/x \"a b\"")
        );
        assert_eq!(Path::new(&link.folder), &*dir);
        let folder = Target::Item {
            path: dir.folder("sub"),
            arguments: String::new(),
        };
        let made = make(&folder, &dir, "Link".as_ref()).unwrap();
        assert_eq!(made, dir.join("Link (2).lnk"));
        assert!(fg_properties::read_link(&made).unwrap().to_folder);
        let web = make(&Target::Web("https://example.org/ä".into()), &dir, "Web".as_ref()).unwrap();
        assert_eq!(web, dir.join("Web.url"));
        assert!(
            fg_properties::read_web_link(&web)
                .unwrap()
                .starts_with("https://example.org/")
        );
    }
}
