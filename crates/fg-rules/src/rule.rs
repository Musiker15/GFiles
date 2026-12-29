//! What a rule is, and which files it is for.

use crate::files::File;
use crate::plan::{Chosen, Real};
use glint_model::file_types::{TYPE_GROUPS, kind_of_name};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// A day in milliseconds.
const DAY: i64 = 24 * 60 * 60 * 1000;

/// The rules of one folder.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Folder {
    /// The folder whose files they are for.
    pub folder: PathBuf,
    /// A file goes by the first one that fits it.
    pub rules: Vec<Rule>,
    /// Whether the files in its subfolders are looked at, too.
    #[serde(default)]
    pub subfolders: bool,
    /// Whether they run by themselves while GFiles runs.
    #[serde(default)]
    pub by_itself: bool,
}

/// What becomes of the files that fit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Rule {
    /// What a file has to be like.
    #[serde(rename = "if")]
    pub conditions: Conditions,
    /// What becomes of it.
    pub then: Action,
}

/// What a file has to be like. All that is set has to hold.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Conditions {
    /// The whole name with `*` and `?` in it, or a part of it. Several are separated by `;`. Empty for any.
    pub name: String,
    /// Extensions without their dot, of which it has one. Empty for any.
    pub extensions: Vec<String>,
    /// The kind of file.
    pub kind: Option<Kind>,
    /// How large it is.
    pub size: Option<Size>,
    /// How long ago it came here or was last changed, whichever was later.
    pub age: Option<Age>,
}

/// A kind of file, by its extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// Pictures and photos.
    Pictures,
    /// Videos.
    Videos,
    /// Music and other sound.
    Music,
    /// Documents, tables and presentations.
    Documents,
    /// Archives such as a zip.
    Archives,
    /// Programs and setups.
    Programs,
}

/// How large a file is, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Size {
    /// Larger than this.
    Above(u64),
    /// Smaller than this.
    Below(u64),
}

/// How old a file is, in days.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Age {
    /// Older than this.
    Above(u32),
    /// Not older than this.
    Below(u32),
}

/// What becomes of a file. Running a program isn't among it, and isn't meant to be.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    /// It goes into this folder.
    Move(PathBuf),
    /// It gets a name by this pattern, as in Batch rename.
    Rename(String),
    /// It goes to the Recycle Bin.
    Recycle,
}

impl Kind {
    /// All of them, in the order they are offered.
    pub const ALL: [Self; 6] = [
        Self::Pictures,
        Self::Videos,
        Self::Music,
        Self::Documents,
        Self::Archives,
        Self::Programs,
    ];

    fn has(self, name: &str) -> bool {
        let group = match self {
            Self::Pictures => &TYPE_GROUPS.images,
            Self::Videos => &TYPE_GROUPS.video,
            Self::Music => &TYPE_GROUPS.audio,
            Self::Documents => &TYPE_GROUPS.documents,
            Self::Archives => &TYPE_GROUPS.archives,
            Self::Programs => &TYPE_GROUPS.programs,
        };
        kind_of_name(name).group.name == group.name
    }
}

impl Conditions {
    /// Whether nothing is set. Such a rule is for no file: `*` says that all are meant.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        names(&self.name).next().is_none()
            && self.extensions.is_empty()
            && self.kind.is_none()
            && self.size.is_none()
            && self.age.is_none()
    }

    /// Whether `file` is like this at `now`, in Unix milliseconds.
    #[must_use]
    pub fn fit(&self, file: &File, now: i64) -> bool {
        let name = file.name.to_lowercase();
        let any_name = names(&self.name).next().is_none();
        // `tar.gz` is one, too.
        let ends = |extension: &String| {
            let before = name.strip_suffix(&extension.to_lowercase());
            before.is_some_and(|stem| stem.ends_with('.'))
        };
        !self.is_empty()
            && (any_name || names(&self.name).any(|one| is_called(&one.to_lowercase(), &name)))
            && (self.extensions.is_empty() || self.extensions.iter().any(ends))
            && self.kind.is_none_or(|kind| kind.has(&file.name))
            && self.size.is_none_or(|size| match size {
                Size::Above(bytes) => file.size > bytes,
                Size::Below(bytes) => file.size < bytes,
            })
            && self.age.is_none_or(|age| {
                let old = |days: u32| now.saturating_sub(file.since) > i64::from(days) * DAY;
                match age {
                    Age::Above(days) => old(days),
                    Age::Below(days) => !old(days),
                }
            })
    }
}

/// The names in `list`, which `;` separates.
fn names(list: &str) -> impl Iterator<Item = &str> {
    list.split(';').map(str::trim).filter(|name| !name.is_empty())
}

/// Whether `name` is as `asked`: as a whole where that has `*` or `?` in it, else a part of it. Both in small letters.
fn is_called(asked: &str, name: &str) -> bool {
    if asked.contains(['*', '?']) {
        is_like(&asked.chars().collect::<Vec<_>>(), &name.chars().collect::<Vec<_>>())
    } else {
        name.contains(asked)
    }
}

/// Whether all of `name` is as `asked`, where `*` is any text and `?` one character. It never goes back further than to
/// the last `*`, so a long pattern takes no longer than its length times that of the name.
fn is_like(asked: &[char], name: &[char]) -> bool {
    let (mut at, mut in_name) = (0, 0);
    // Where the last `*` was, and up to where it reaches so far.
    let mut star: Option<(usize, usize)> = None;
    while let Some(&character) = name.get(in_name) {
        match asked.get(at) {
            Some('*') => {
                star = Some((at, in_name));
                at += 1;
            }
            Some(&wanted) if wanted == '?' || wanted == character => {
                at += 1;
                in_name += 1;
            }
            _ => {
                let Some((from, reached)) = star else { return false };
                star = Some((from, reached + 1));
                at = from + 1;
                in_name = reached + 1;
            }
        }
    }
    asked.iter().skip(at).all(|&rest| rest == '*')
}

impl Folder {
    /// Which of `files` goes by which rule at `now`. A file goes by the first one that fits, also where that has nothing
    /// to do any more: it is in the folder it would go to, or called as the pattern would call it.
    #[must_use]
    pub fn chosen(&self, files: Vec<File>, now: i64) -> Vec<Chosen> {
        let rule_for = |file: &File| self.rules.iter().position(|rule| rule.conditions.fit(file, now));
        let mut places = Real::default();
        files
            .into_iter()
            .filter_map(|file| Some((rule_for(&file)?, file)))
            .filter(|(rule, file)| {
                self.rules
                    .get(*rule)
                    .is_some_and(|rule| !rule.then.is_done(file, &mut places))
            })
            .map(|(rule, file)| Chosen { file, rule })
            .collect()
    }
}
