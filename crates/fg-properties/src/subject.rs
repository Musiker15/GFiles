//! What a properties window is about, and which pages it has.

use crate::overview::{About, LinkKind};
use std::path::{Component, Path, PathBuf, Prefix};

/// What a properties window is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subject {
    /// Files and folders: one or more.
    Items(Vec<PathBuf>),
    /// A drive, by its root, such as `C:\`.
    Drive(PathBuf),
}

/// A page of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    /// The name, the size, the dates and the attributes.
    General,
    /// Who signed a file.
    Signatures,
    /// Who may do what with the item.
    Security,
    /// The checksums of a file.
    Hashes,
    /// Where a shortcut leads, and how.
    Shortcut,
    /// The folders of a library.
    Library,
    /// What the file has beside its own contents.
    Streams,
    /// What the file says of itself, such as a song's artist.
    Details,
    /// The icon.
    Customization,
    /// How Windows runs an older program.
    Compatibility,
}

/// What `paths` are, together: the root of a drive on its own is the drive. `None` for no path.
#[must_use]
pub fn subject(paths: Vec<PathBuf>) -> Option<Subject> {
    if let [path] = paths.as_slice()
        && let Some(root) = drive_root(path)
    {
        return Some(Subject::Drive(root));
    }
    (!paths.is_empty()).then_some(Subject::Items(paths))
}

/// `path` as the root of a drive, `C:\`, if it is one.
fn drive_root(path: &Path) -> Option<PathBuf> {
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return None;
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return None;
    };
    parts
        .all(|part| part == Component::RootDir)
        .then(|| PathBuf::from(format!(r"{}:\", char::from(letter).to_ascii_uppercase())))
}

/// The extensions of what can be signed (`FileExtensionHelpers.cs`, `_signableTypes`).
const SIGNABLE: &[&str] = &[
    "aab",
    "apk",
    "application",
    "appx",
    "appxbundle",
    "arx",
    "cab",
    "cat",
    "cbx",
    "cpl",
    "crx",
    "dbx",
    "deploy",
    "dll",
    "doc",
    "docm",
    "dot",
    "dotm",
    "drx",
    "ear",
    "efi",
    "exe",
    "jar",
    "js",
    "manifest",
    "mpp",
    "mpt",
    "msi",
    "msix",
    "msixbundle",
    "msm",
    "msp",
    "nupkg",
    "ocx",
    "pot",
    "potm",
    "ppa",
    "ppam",
    "pps",
    "ppsm",
    "ppt",
    "pptm",
    "ps1",
    "psm1",
    "psi",
    "pub",
    "sar",
    "stl",
    "sys",
    "vbs",
    "vdw",
    "vdx",
    "vsd",
    "vsdm",
    "vss",
    "vssm",
    "vst",
    "vstm",
    "vsto",
    "vsix",
    "vsx",
    "vtx",
    "vxd",
    "war",
    "wiz",
    "wsf",
    "xap",
    "xla",
    "xlam",
    "xls",
    "xlsb",
    "xlsm",
];

/// Whether files of the kind of `path` can be signed.
fn takes_signature(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| SIGNABLE.iter().any(|one| extension.eq_ignore_ascii_case(one)))
}

/// The pages for `subject`, `about` being what is known of its items: those of Files
/// (`PropertiesNavigationItemsFactory.cs`) that `GFiles` has, in its order.
#[must_use]
pub fn pages(subject: &Subject, about: &[About]) -> Vec<Page> {
    let mut pages = vec![Page::General];
    match (subject, about) {
        (Subject::Drive(_), _) | (_, []) => {}
        (Subject::Items(_), [one]) if one.library.is_some() => pages.push(Page::Library),
        (Subject::Items(_), [one]) => {
            if !one.folder && takes_signature(&one.path) {
                pages.push(Page::Signatures);
            }
            // The rights of a link are its own, and nobody is asked for them.
            if one.keeps_rights && one.link != Some(LinkKind::Symbolic) {
                pages.push(Page::Security);
            }
            if !one.folder {
                pages.push(Page::Hashes);
            }
            if matches!(one.link, Some(LinkKind::Shell | LinkKind::Web)) {
                pages.push(Page::Shortcut);
            }
            if !one.folder {
                pages.push(Page::Details);
            }
            if one.folder || one.link == Some(LinkKind::Shell) {
                pages.push(Page::Customization);
            }
            if one.program.is_some() {
                pages.push(Page::Compatibility);
            }
            if !one.streams.is_empty() {
                pages.push(Page::Streams);
            }
        }
        (Subject::Items(_), several) => {
            if several.iter().all(|item| !item.folder && item.library.is_none()) {
                pages.push(Page::Details);
            }
        }
    }
    pages
}
