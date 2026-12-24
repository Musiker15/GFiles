//! Short names for folders, which the address takes for their paths: `@work` for `D:\\Work`, and `@work\\notes` for a folder
//! in it. The app says which there are; without any, an `@` is a letter like any other.

use std::sync::{PoisonError, RwLock};

/// What a typed alias starts with.
pub const SIGN: char = '@';
const SEPARATORS: [char; 2] = ['\\', '/'];

/// A folder's short name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Alias {
    /// What is typed after the [`SIGN`], in any case.
    pub name: String,
    /// The folder it stands for.
    pub path: String,
}

static ALL: RwLock<Vec<Alias>> = RwLock::new(Vec::new());

/// Has the address take `aliases` from now on, in place of those before.
pub fn set(aliases: Vec<Alias>) {
    *ALL.write().unwrap_or_else(PoisonError::into_inner) = aliases;
}

/// The name alone, of one written with the [`SIGN`] before it too, and without the spaces round it.
#[must_use]
pub fn bare(name: &str) -> &str {
    let name = name.trim();
    name.strip_prefix(SIGN).unwrap_or(name).trim()
}

/// Whether a folder can be called `name`: it has to end where a separator begins.
#[must_use]
pub fn can_be_called(name: &str) -> bool {
    !name.trim().is_empty() && !name.contains(SEPARATORS)
}

/// The path that `text` stands for, which starts with an alias. `None` where it starts with none there is.
#[must_use]
pub fn resolve(text: &str) -> Option<String> {
    resolve_in(text, &ALL.read().unwrap_or_else(PoisonError::into_inner))
}

fn resolve_in(text: &str, all: &[Alias]) -> Option<String> {
    let typed = text.trim().strip_prefix(SIGN)?;
    let (name, rest) = match typed.find(SEPARATORS) {
        Some(at) => typed.split_at(at),
        None => (typed, ""),
    };
    let name = name.trim().to_lowercase();
    let alias = all.iter().find(|alias| alias.name.to_lowercase() == name)?;
    let folder = alias.path.trim_end_matches(SEPARATORS);
    // A drive's root keeps its separator.
    let rest = if rest.is_empty() && folder.ends_with(':') {
        "\\"
    } else {
        rest
    };
    Some(format!("{folder}{rest}"))
}

/// The aliases that `text` may be the start of, by name. `None` unless one is being typed.
#[must_use]
pub fn matching(text: &str) -> Option<Vec<Alias>> {
    matching_in(text, &ALL.read().unwrap_or_else(PoisonError::into_inner))
}

fn matching_in(text: &str, all: &[Alias]) -> Option<Vec<Alias>> {
    let typed = text.trim().strip_prefix(SIGN)?;
    if typed.contains(SEPARATORS) {
        return None;
    }
    let typed = typed.to_lowercase();
    let starts = |alias: &&Alias| alias.name.to_lowercase().starts_with(&typed);
    let mut found: Vec<Alias> = all.iter().filter(starts).cloned().collect();
    found.sort_by_key(|alias| alias.name.to_lowercase());
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Alias> {
        let alias = |name: &str, path: &str| Alias {
            name: name.into(),
            path: path.into(),
        };
        vec![
            alias("Work", r"D:\Work\"),
            alias("web", r"D:\Work\Web"),
            alias("root", r"E:\"),
            alias("übung", r"\\nas\share"),
        ]
    }

    #[test]
    fn an_alias_stands_for_its_folder_and_what_is_in_it() {
        for (typed, path) in [
            ("@work", Some(r"D:\Work")),
            (" @WORK ", Some(r"D:\Work")),
            (r"@work\", Some(r"D:\Work\")),
            (r"@work\notes\a.txt", Some(r"D:\Work\notes\a.txt")),
            ("@web/css", Some(r"D:\Work\Web/css")),
            ("@root", Some(r"E:\")),
            (r"@root\a", Some(r"E:\a")),
            ("@ÜBUNG", Some(r"\\nas\share")),
            ("@wor", None),
            ("@", None),
            ("work", None),
            (r"C:\@work", None),
        ] {
            assert_eq!(resolve_in(typed, &all()).as_deref(), path, "{typed}");
        }
    }

    #[test]
    fn the_start_of_a_name_finds_those_it_may_be() {
        let names = |typed| {
            let found = matching_in(typed, &all());
            found.map(|found| found.into_iter().map(|alias| alias.name).collect::<Vec<_>>())
        };
        assert_eq!(names("@w").unwrap(), ["web", "Work"]);
        assert_eq!(names("@").unwrap().len(), 4);
        assert_eq!(names("@x").unwrap(), [""; 0]);
        assert!(names(r"@work\n").is_none() && names("w").is_none());
        assert_eq!([" @work ", "work", "@"].map(bare), ["work", "work", ""]);
        assert!(can_be_called("my work") && !can_be_called(" ") && !can_be_called("a/b"));
    }
}
