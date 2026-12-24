//! Files' folder in `%LOCALAPPDATA%\Packages`, and what is in it.

use crate::registry::{self, Listed};
use crate::{Files, FolderLayout, MAX_BYTES, Source, Tag, Tagged};
use serde_json::{Map, Value};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The names Files ships under (`Constants.cs`, `KnownAppNames`), and the one its installer from files.community uses.
const NAMES: [&str; 6] = [
    "Files",
    "FilesStable",
    "FilesPreview",
    "FilesDev",
    "49306atecsolution.FilesUWP",
    "49306atecsolution.FilesPreview",
];

/// The tags Files begins with (`FileTagsSettingsService.cs:28-34`): it writes its list only once someone changes one.
const FIRST_TAGS: [(&str, u32, &str); 4] = [
    ("Home", 0x0000_72BD, "f7e0e137-2eb5-4fa4-a50d-ddd65df17c34"),
    ("Work", 0x00D9_5319, "c84a8131-c4de-47d9-9440-26e859d14b3d"),
    ("Photos", 0x00ED_B120, "d4b8d4bd-ceaf-4e58-ac61-a185fcf96c5d"),
    ("Important", 0x0077_AC30, "79376daf-c44a-4fe4-aa3b-8b30baea453e"),
];

/// The color of a tag whose own can't be read, as in Files.
const NO_COLOR: u32 = 0x009E_A3A1;

/// Where Windows keeps the data of packaged apps.
#[must_use]
pub fn packages() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|local| Path::new(&local).join("Packages"))
}

/// The Files in `packages` that was used last. None when there is none with settings.
#[must_use]
pub fn find(packages: &Path) -> Option<Files> {
    let used = |settings: &Path| -> Option<SystemTime> {
        let file = std::fs::metadata(settings.join("user_settings.json")).ok()?;
        file.is_file().then(|| file.modified().ok()).flatten()
    };
    std::fs::read_dir(packages)
        .ok()?
        .flatten()
        .filter_map(|folder| {
            let family = folder.file_name().into_string().ok().filter(|name| is_files(name))?;
            let settings = folder.path().join("LocalState").join("settings");
            Some((used(&settings)?, Files { family, settings }))
        })
        .max_by_key(|(used, _)| *used)
        .map(|(_, files)| files)
}

/// If `family` is a package family of Files': one of its names, then the 13 characters of who signed it.
fn is_files(family: &str) -> bool {
    family.rsplit_once('_').is_some_and(|(name, signer)| {
        NAMES.contains(&name)
            && signer.len() == 13
            && signer.bytes().all(|c| c.is_ascii_digit() || c.is_ascii_lowercase())
    })
}

/// Reads `files`, with `temp` for a file that lasts a moment. Blocks, for up to ten seconds or so.
#[must_use]
pub fn read(files: &Files, temp: &Path) -> Source {
    read_with(files, || registry::export(&files.family, temp))
}

/// [`read`] with what Files keeps of single items from `listed`.
pub(crate) fn read_with(files: &Files, listed: impl FnOnce() -> Result<Listed, String>) -> Source {
    let file = |name: &str| match read_capped(&files.settings.join(name)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        read => read.map(Some),
    };
    let settings = file("user_settings.json").ok().flatten();
    let from = files.settings.join("filetags.json");
    let (tagged, layouts) = match listed() {
        Ok(listed) => (Ok(listed.tagged), Ok(listed.layouts)),
        Err(why) => (Err(why.clone()), Err(why)),
    };
    source(from, settings.as_deref(), file("filetags.json"), tagged, layouts)
}

/// What the bytes of the two files say, the tags' being those of `from`, with the `layouts`, and with what is `tagged`
/// unless the tags themselves can't be read.
pub(crate) fn source(
    from: PathBuf,
    settings: Option<&[u8]>,
    tags: io::Result<Option<Vec<u8>>>,
    tagged: Result<Vec<Tagged>, String>,
    layouts: Result<Vec<FolderLayout>, String>,
) -> Source {
    let tags = match tags {
        Ok(None) => Ok(first_tags()),
        Ok(Some(bytes)) => parse_tags(&bytes).ok_or_else(|| "filetags.json isn't a list of tags".to_owned()),
        Err(e) => Err(format!("filetags.json: {e}")),
    };
    let (tags, tagged) = match tags {
        Ok(tags) => (tags, tagged),
        Err(why) => (Vec::new(), Err(why)),
    };
    Source {
        from,
        tags,
        tagged,
        layouts,
        settings: settings.and_then(|bytes| serde_json::from_slice::<Map<String, Value>>(unmarked(bytes)).ok()),
    }
}

fn first_tags() -> Vec<Tag> {
    FIRST_TAGS
        .map(|(name, color, uid)| Tag {
            uid: uid.into(),
            name: name.into(),
            color,
        })
        .into()
}

fn parse_tags(bytes: &[u8]) -> Option<Vec<Tag>> {
    let read: Value = serde_json::from_slice(unmarked(bytes)).ok()?;
    let Some(list) = read.as_object()?.get("FileTagList") else {
        return Some(first_tags());
    };
    let tag = |tag: &Value| {
        let text = |key: &str| tag.get(key).and_then(Value::as_str);
        Some(Tag {
            uid: text("Uid")?.to_owned(),
            name: text("TagName")?.to_owned(),
            color: text("ColorString").and_then(color).unwrap_or(NO_COLOR),
        })
    };
    // Files begins again with its own four when one of them has no id (`GetTagById`).
    Some(
        list.as_array()?
            .iter()
            .map(tag)
            .collect::<Option<_>>()
            .unwrap_or_else(first_tags),
    )
}

/// `#RRGGBB` or `#AARRGGBB` as `0xRRGGBB`.
fn color(text: &str) -> Option<u32> {
    let digits = text.strip_prefix('#')?;
    if !matches!(digits.len(), 6 | 8) || !digits.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(digits, 16).ok().map(|color| color & 0x00FF_FFFF)
}

/// `bytes` without the mark some programs put in front of UTF-8.
pub(crate) fn unmarked(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes)
}

/// # Errors
///
/// When it can't be read, or is far larger than anything Files writes.
fn read_capped(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(bytes)
}
