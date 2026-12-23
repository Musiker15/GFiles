//! What the general page says of one item, and of a drive.

use crate::library::{Library, is_library, library};
use crate::link::{read_link, target_path};
use glint_model::entries::attr;
use glint_win::files::streams;
use glint_win::text::{exact_path, from_wide, wide, wide_path};
use glint_win::volumes::{self, DriveType};
use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::os::windows::io::AsRawHandle as _;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use windows::Win32::Foundation::{GetLastError, HANDLE, NO_ERROR, SetLastError};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_NO_RECALL, FILE_FLAGS_AND_ATTRIBUTES, FILE_READ_ATTRIBUTES,
    GetCompressedFileSizeW, GetDiskFreeSpaceW, GetVolumeInformationByHandleW, GetVolumePathNameW, INVALID_FILE_SIZE,
};
use windows::Win32::System::SystemServices::{FILE_FILE_COMPRESSION, FILE_PERSISTENT_ACLS};
use windows::Win32::UI::Shell::{SHFILEINFOW, SHGFI_TYPENAME, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW};
use windows::core::PCWSTR;

/// The attributes of a file whose contents are only online.
pub(crate) const ONLINE_ONLY: u32 = attr::OFFLINE | attr::RECALL_ON_OPEN | attr::RECALL_ON_DATA_ACCESS;

/// The attribute of what its drive keeps compressed (`FILE_ATTRIBUTE_COMPRESSED`).
pub const COMPRESSED: u32 = 0x800;

/// What a file is that leads somewhere else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkKind {
    /// A shortcut, `.lnk`.
    Shell,
    /// A web address, `.url`.
    Web,
    /// A symbolic link, or a junction.
    Symbolic,
}

/// What the general page says of a file or folder.
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a fact of its own that the page shows"
)]
pub struct About {
    /// Where it is.
    pub path: PathBuf,
    /// Its name, with the extension. That of a library has none.
    pub name: String,
    /// Whether it is a folder.
    pub folder: bool,
    /// What it is, if it leads somewhere else.
    pub link: Option<LinkKind>,
    /// Where a symbolic link or a junction leads.
    pub leads_to: Option<PathBuf>,
    /// The program it is, or the one a shortcut starts. Nobody looks whether that is there.
    pub program: Option<PathBuf>,
    /// What it shows, if it is a library.
    pub library: Option<Library>,
    /// Whether its contents are only online: reading them would download it.
    pub online_only: bool,
    /// Windows' name for its type, such as "Text Document".
    pub kind: String,
    /// Its `FILE_ATTRIBUTE_*` bits.
    pub attributes: u32,
    /// Its size in bytes. 0 for a folder, which is counted ([`count`](crate::count())).
    pub size: u64,
    /// The bytes it takes on the drive, where Windows can say.
    pub on_disk: Option<u64>,
    /// When it was made.
    pub created: SystemTime,
    /// When it was last changed.
    pub modified: SystemTime,
    /// When it was last read.
    pub accessed: SystemTime,
    /// Whether Windows noted that it came from the internet.
    pub downloaded: bool,
    /// Whether its drive can compress it.
    pub compressible: bool,
    /// Whether its drive keeps who may do what with it.
    pub keeps_rights: bool,
}

/// What Windows knows of the file or folder at `path`. Its contents aren't read.
///
/// # Errors
///
/// When there is nothing at `path`, or Windows can't read it.
pub fn about(path: &Path) -> io::Result<About> {
    let exact = exact_path(path);
    let found = std::fs::symlink_metadata(&exact)?;
    let attributes = found.file_attributes();
    let folder = attributes & attr::DIRECTORY != 0;
    let online_only = attributes & ONLINE_ONLY != 0;
    let drive = volume_flags(&exact);
    let link = if found.file_type().is_symlink() {
        Some(LinkKind::Symbolic)
    } else if folder {
        None
    } else {
        link_kind(path)
    };
    let shows = (!folder && !online_only && is_library(path))
        .then(|| library(path).ok())
        .flatten();
    let name = if shows.is_some() {
        path.file_stem()
    } else {
        path.file_name()
    };
    Ok(About {
        path: path.to_path_buf(),
        name: text(name.unwrap_or(path.as_os_str())),
        folder,
        link,
        leads_to: (link == Some(LinkKind::Symbolic))
            .then(|| std::fs::read_link(&exact).ok())
            .flatten(),
        program: if folder || online_only {
            None
        } else {
            program(path, link)
        },
        library: shows,
        online_only,
        kind: kind(path, attributes),
        attributes,
        size: if folder { 0 } else { found.file_size() },
        on_disk: if folder { None } else { on_disk(path) },
        created: found.created()?,
        modified: found.modified()?,
        accessed: found.accessed()?,
        downloaded: !folder && is_downloaded(path),
        compressible: !online_only
            && link != Some(LinkKind::Symbolic)
            && attributes & attr::ENCRYPTED == 0
            && drive & FILE_FILE_COMPRESSION != 0,
        keeps_rights: drive & FILE_PERSISTENT_ACLS != 0,
    })
}

/// `words` to be read by people.
#[expect(clippy::disallowed_methods, reason = "it is shown, and names nothing")]
pub(crate) fn text(words: &OsStr) -> String {
    words.to_string_lossy().into_owned()
}

/// The program that the file at `path` is, or that it starts as a shortcut.
fn program(path: &Path, link: Option<LinkKind>) -> Option<PathBuf> {
    let program = match link {
        None => path.to_path_buf(),
        // What an installer or the Store keeps track of has another path.
        Some(LinkKind::Shell) => {
            let link = read_link(path).ok().filter(|link| !link.target_fixed)?;
            target_path(&link.target)
        }
        Some(LinkKind::Web | LinkKind::Symbolic) => return None,
    };
    let is_program = program
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"));
    (is_program && program.is_absolute()).then_some(program)
}

/// What a file's extension says of where it leads.
fn link_kind(path: &Path) -> Option<LinkKind> {
    let extension = path.extension()?;
    if extension.eq_ignore_ascii_case("lnk") {
        Some(LinkKind::Shell)
    } else if extension.eq_ignore_ascii_case("url") {
        Some(LinkKind::Web)
    } else {
        None
    }
}

/// Windows' name for the type of an item with this name and these attributes: nothing is opened.
fn kind(path: &Path, attributes: u32) -> String {
    let name = wide(path.file_name().unwrap_or(path.as_os_str()));
    let mut info = SHFILEINFOW::default();
    let size = u32::try_from(size_of::<SHFILEINFOW>()).unwrap_or(0);
    // SAFETY: `name` ends in a zero and outlives the call, and `info` is a local passed with its size.
    let answered = unsafe {
        SHGetFileInfoW(
            PCWSTR(name.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(attributes),
            Some(&raw mut info),
            size,
            SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES,
        )
    };
    if answered == 0 {
        return String::new();
    }
    let units = info.szTypeName;
    let len = units.iter().position(|&unit| unit == 0).unwrap_or(units.len());
    text(&from_wide(units.get(..len).unwrap_or_default()))
}

/// Whether the file has the stream Windows notes a download in.
fn is_downloaded(path: &Path) -> bool {
    streams(path).is_ok_and(|streams| {
        streams
            .iter()
            .any(|s| s.name.eq_ignore_ascii_case(":Zone.Identifier:$DATA"))
    })
}

/// The bytes the file at `path` takes on its drive, in whole clusters.
pub(crate) fn on_disk(path: &Path) -> Option<u64> {
    let file = wide_path(path);
    let mut high = 0u32;
    // SAFETY: `file` ends in a zero and outlives the calls, and `high` is a local the second one writes.
    let low = unsafe {
        SetLastError(NO_ERROR);
        GetCompressedFileSizeW(PCWSTR(file.as_ptr()), Some(&raw mut high))
    };
    // The size may end in these bits: only the error tells.
    // SAFETY: the call takes nothing.
    if low == INVALID_FILE_SIZE && unsafe { GetLastError() } != NO_ERROR {
        return None;
    }
    let size = (u64::from(high) << 32) | u64::from(low);
    Some(match cluster(&file) {
        Some(cluster) => size.div_ceil(cluster).saturating_mul(cluster),
        None => size,
    })
}

/// The bytes of a cluster on the drive of `file`, a path that ends in a zero.
fn cluster(file: &[u16]) -> Option<u64> {
    // The root is never longer than the path, with a backslash and a zero after it.
    let mut root = vec![0u16; file.len().max(260).saturating_add(2)];
    let (mut sectors, mut bytes) = (0u32, 0u32);
    // SAFETY: `file` ends in a zero and outlives the calls, `root` is passed with its length and ends in a zero after
    // the first, and the numbers are locals the second writes.
    unsafe {
        GetVolumePathNameW(PCWSTR(file.as_ptr()), &mut root).ok()?;
        GetDiskFreeSpaceW(
            PCWSTR(root.as_ptr()),
            Some(&raw mut sectors),
            Some(&raw mut bytes),
            None,
            None,
        )
        .ok()?;
    }
    Some(u64::from(sectors).saturating_mul(u64::from(bytes))).filter(|&cluster| cluster > 0)
}

/// The item at `path` opened to be asked about, which reads and downloads nothing.
///
/// # Errors
///
/// When there is nothing at `path`, or it can't be opened.
fn open(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_NO_RECALL).0)
        .open(path)
}

/// What the drive of the item at `path` can do, as `FILE_*` bits. None of it where that can't be asked.
fn volume_flags(path: &Path) -> u32 {
    // Who may not even open an item may still ask where it is.
    let above = || open(path.parent().ok_or(io::ErrorKind::NotFound)?);
    let Ok(file) = open(path).or_else(|_| above()) else {
        return 0;
    };
    let mut flags = 0u32;
    // SAFETY: `file` is open through the call, and `flags` is a local the call writes.
    let asked = unsafe {
        GetVolumeInformationByHandleW(
            HANDLE(file.as_raw_handle()),
            None,
            None,
            None,
            Some(&raw mut flags),
            None,
        )
    };
    if asked.is_ok() { flags } else { 0 }
}

/// What the general page says of a drive.
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "each is a fact of its own")]
pub struct DriveAbout {
    /// Its root, such as `C:\`.
    pub root: PathBuf,
    /// The volume's label: empty when it has none.
    pub label: String,
    /// Its letter.
    pub letter: char,
    /// The file system's name, such as `NTFS`.
    pub file_system: String,
    /// The bytes taken.
    pub used: u64,
    /// The bytes the user can still write.
    pub free: u64,
    /// The bytes there are.
    pub capacity: u64,
    /// Whether it is another computer's.
    pub network: bool,
    /// Whether it holds discs.
    pub disc: bool,
    /// Whether Windows runs from it.
    pub windows: bool,
    /// Whether it keeps who may do what with its files.
    pub keeps_rights: bool,
}

/// Whether two paths begin with the same drive.
fn same_drive(one: &Path, other: &Path) -> bool {
    match (one.components().next(), other.components().next()) {
        (Some(one), Some(other)) => one.as_os_str().eq_ignore_ascii_case(other.as_os_str()),
        _ => false,
    }
}

/// Whether Windows runs from the drive with this `root`.
#[must_use]
pub fn has_windows(root: &Path) -> bool {
    std::env::var_os("SystemRoot").is_some_and(|windows| same_drive(Path::new(&windows), root))
}

/// What Windows knows of the drive with this `root`.
///
/// # Errors
///
/// When `root` is no drive's, or nothing can be read there, as when a card reader is empty.
pub fn drive(root: &Path) -> io::Result<DriveAbout> {
    let letter = root
        .to_str()
        .and_then(|root| root.chars().next())
        .filter(char::is_ascii_alphabetic)
        .ok_or(io::ErrorKind::InvalidInput)?;
    let names = volumes::volume_names(root)?;
    let space = volumes::space(root)?;
    let kind = volumes::drive_type(root);
    Ok(DriveAbout {
        root: root.to_path_buf(),
        label: text(&names.label),
        letter: letter.to_ascii_uppercase(),
        file_system: text(&names.file_system),
        used: space.total.saturating_sub(space.available),
        free: space.available,
        capacity: space.total,
        network: matches!(kind, DriveType::Remote),
        disc: matches!(kind, DriveType::CdRom),
        windows: has_windows(root),
        keeps_rights: volume_flags(root) & FILE_PERSISTENT_ACLS != 0,
    })
}
