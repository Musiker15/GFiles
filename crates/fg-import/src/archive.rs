//! What Files writes under "Export settings": a zip with its settings, its tags, the list of what has them,
//! and the layouts of single folders.

use crate::found::{source, unmarked};
use crate::layouts::parse_export;
use crate::{Error, MAX_BYTES, Source, Tagged};
use serde_json::Value;
use std::io::{self, Read as _, Seek};
use std::path::Path;
use zip::ZipArchive;
use zip::result::ZipError;

/// Reads the export of Files' settings at `path`. Nothing is unpacked. Blocks.
///
/// # Errors
///
/// When it can't be read or is something else.
pub fn read_archive(path: &Path) -> Result<Source, Error> {
    let mut zip = match ZipArchive::new(io::BufReader::new(std::fs::File::open(path)?)) {
        Ok(zip) => zip,
        Err(ZipError::Io(e)) if e.kind() != io::ErrorKind::UnexpectedEof => return Err(e.into()),
        Err(_) => return Err(Error::NotAnExport),
    };
    let settings = entry(&mut zip, "user_settings.json");
    let tags = entry(&mut zip, "filetags.json");
    if matches!((&settings, &tags), (Ok(None), Ok(None))) {
        return Err(Error::NotAnExport);
    }
    let tagged = entry(&mut zip, "filetags.db")
        .map_err(|e| format!("filetags.db: {e}"))
        .and_then(|list| list.ok_or_else(|| "the export has no filetags.db".into()))
        .and_then(|list| parse_list(&list).ok_or_else(|| "filetags.db isn't a list of tagged items".into()));
    // In spite of its name it is a list like the other.
    let layouts = entry(&mut zip, "user_settings.db")
        .map_err(|e| format!("user_settings.db: {e}"))
        .and_then(|list| match list {
            None => Ok(Vec::new()),
            Some(list) => parse_export(&list).ok_or_else(|| "user_settings.db isn't a list of layouts".into()),
        });
    let settings = settings.ok().flatten();
    Ok(source(path.to_path_buf(), settings.as_deref(), tags, tagged, layouts))
}

/// The bytes of the file `name` in the zip, or None when there is none.
///
/// # Errors
///
/// When it can't be unpacked, or is far larger than anything Files writes.
fn entry(zip: &mut ZipArchive<impl io::Read + Seek>, name: &str) -> io::Result<Option<Vec<u8>>> {
    let file = match zip.by_name(name) {
        Ok(file) => file,
        Err(ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(io::Error::other(e)),
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(Some(bytes))
}

fn parse_list(bytes: &[u8]) -> Option<Vec<Tagged>> {
    let list: Value = serde_json::from_slice(unmarked(bytes)).ok()?;
    let tagged = list.as_array()?.iter().filter_map(|item| {
        let uids: Vec<String> = item
            .get("Tags")?
            .as_array()?
            .iter()
            .filter_map(|uid| uid.as_str().map(str::to_owned))
            .collect();
        let path = item.get("FilePath")?.as_str().filter(|path| !path.is_empty())?;
        (!uids.is_empty()).then(|| Tagged {
            path: path.into(),
            id: item.get("Frn").and_then(Value::as_u64),
            uids,
        })
    });
    Some(tagged.collect())
}
