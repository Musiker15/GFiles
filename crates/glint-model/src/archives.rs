//! The archives Glint reads (glint-core's archive/read.rs): which file names Enter opens like folders.

/// Disk images, installers and packages 7-Zip reads (archive/image.rs): Enter browses these...
pub const IMAGES_BROWSED: [&str; 25] = [
    "dmg", "wim", "esd", "swm", "vmdk", "qcow2", "qcow", "vdi", "squashfs", "sfs", "deb", "rpm", "cpio", "chm", "xar",
    "apfs", "hfs", "hfsx", "ext2", "ext3", "ext4", "lzh", "lha", "arj", "cramfs",
];

/// ...and these it looks inside on request (Windows mounts discs and disks, and runs programs).
pub const IMAGES_ON_REQUEST: [&str; 5] = ["iso", "img", "vhd", "vhdx", "exe"];

/// Extensions Enter opens like a folder: archives, tars (.tar.gz ends in "gz" like a lone .gz), single compressed
/// files. The list's own names come first, then `IMAGES_BROWSED`.
pub const BROWSED_OWN: [&str; 15] = [
    "zip", "7z", "rar", "tar", "tgz", "txz", "tbz", "tbz2", "tzst", "gz", "xz", "bz2", "zst", "lz4", "cab",
];

/// Whether Enter opens a file with this extension (no dot, any case) like a folder. Covers `BROWSED`.
#[must_use]
pub fn is_browsed_ext(ext: &str) -> bool {
    BROWSED_OWN.iter().any(|known| known.eq_ignore_ascii_case(ext))
        || IMAGES_BROWSED.iter().any(|known| known.eq_ignore_ascii_case(ext))
}

/// The archive's own name when `name` is that of the first file of a split zip or 7z ("photos.7z" for
/// "photos.7z.001"): Enter opens that one, and the others with it.
#[must_use]
pub fn split_name(name: &str) -> Option<&str> {
    let archive = name.strip_suffix(".001")?;
    let (stem, ext) = archive.rsplit_once('.')?;
    let splits = ext.eq_ignore_ascii_case("zip") || ext.eq_ignore_ascii_case("7z");
    (splits && !stem.is_empty()).then_some(archive)
}

/// Whether what is in an archive called `name` can be changed: a zip, a 7z or a tar, compressed ones too. Not one that is
/// split, nor a file that is only a zip inside (a .docx, a .jar), nor what Glint reads alone (a .rar, a .cab).
#[must_use]
pub fn is_changeable(name: &str) -> bool {
    /// What a tar is called when one extension says that it is compressed.
    const TARS: [&str; 6] = ["tar", "tgz", "txz", "tbz", "tbz2", "tzst"];
    let Some((stem, ext)) = name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()) else {
        return false;
    };
    let is = |known: &str| known.eq_ignore_ascii_case(ext);
    let tarred = || {
        let ending = stem.len().checked_sub(4).and_then(|end| stem.get(end..));
        stem.len() > 4 && ending.is_some_and(|ending| ending.eq_ignore_ascii_case(".tar"))
    };
    is("zip") || is("7z") || TARS.into_iter().any(is) || (SINGLE_FILE.into_iter().any(is) && tarred())
}

/// What an archive's own folder is called: its name without its ending, without the ".tar" before that, and without the
/// ".001" of the first file of a split one ("photos" for "photos.tar.gz" and "photos.7z.001").
#[must_use]
pub fn unpacked_name(name: &str) -> &str {
    let name = split_name(name).unwrap_or(name);
    let stem = match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => return name,
    };
    match stem.split_at_checked(stem.len().saturating_sub(4)) {
        Some((name, end)) if !name.is_empty() && end.eq_ignore_ascii_case(".tar") => name,
        _ => stem,
    }
}

/// Formats that hold one compressed file (shown as a folder of one): Extract here writes the file itself
/// next to them.
pub const SINGLE_FILE: [&str; 5] = ["gz", "xz", "bz2", "zst", "lz4"];

/// Files that are archives by another name (a .docx, a .jar, an .msi...): Enter opens them in their app (or runs the
/// installer), and "Open as archive" looks inside. The list's own names come first, then `IMAGES_ON_REQUEST`.
pub const ON_REQUEST_OWN: [&str; 38] = [
    "docx",
    "docm",
    "dotx",
    "dotm",
    "xlsx",
    "xlsm",
    "xltx",
    "xltm",
    "pptx",
    "pptm",
    "potx",
    "potm",
    "odt",
    "ods",
    "odp",
    "odg",
    "ott",
    "ots",
    "otp",
    "jar",
    "war",
    "ear",
    "apk",
    "aab",
    "nupkg",
    "vsix",
    "whl",
    "epub",
    "msix",
    "msixbundle",
    "appx",
    "appxbundle",
    "xpi",
    "kmz",
    "3mf",
    "ipa",
    "msi",
    "msm",
];

/// Whether a file with this extension (no dot, any case) is an archive by another name. Covers `ON_REQUEST`.
#[must_use]
pub fn is_on_request_ext(ext: &str) -> bool {
    ON_REQUEST_OWN.iter().any(|known| known.eq_ignore_ascii_case(ext))
        || IMAGES_ON_REQUEST.iter().any(|known| known.eq_ignore_ascii_case(ext))
}

/// Whether `path` goes into an archive, by its names: a dot, one of the extensions of `BROWSED` or `ON_REQUEST` (any
/// case), and then a separator or the end. Every `.` is tried, and what follows it up to the next separator must be
/// exactly one of the extensions (so ".tar.gz" counts through its ".gz", and ".zipper" does not). The first file of a
/// split archive counts too.
#[must_use]
pub fn archive_in_path(path: &str) -> bool {
    path.split(['\\', '/']).any(|segment| {
        split_name(segment).is_some()
            || segment.match_indices('.').any(|(at, _)| {
                segment
                    .get(at + 1..)
                    .is_some_and(|ext| is_browsed_ext(ext) || is_on_request_ext(ext))
            })
    })
}

/// What Compress to writes: a zip (Deflate), a 7z (LZMA2), or a tar compressed with gzip or Zstandard. The menus, the
/// dialog with the options and the explorer all name the format with it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CompressFormat {
    /// Deflate, which Windows opens without a tool.
    #[default]
    Zip,
    /// LZMA2, which can take a password.
    SevenZ,
    /// gzip in a tar, which every Linux and Mac opens. It takes no password.
    TarGz,
    /// Zstandard in a tar, which takes no password.
    TarZst,
}

/// How hard an archive is packed: the smaller it gets, the longer it takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PackLevel {
    /// Soon done, and somewhat bigger.
    Fast,
    /// Between the two.
    #[default]
    Normal,
    /// As small as it gets, which takes long.
    Small,
}

/// The least a part of a split archive may hold.
pub const LEAST_PART: u64 = 1 << 20;

/// How Compress to packs an archive.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Packing {
    /// What it becomes.
    pub format: CompressFormat,
    /// How hard it is packed. A tar.zst knows one level.
    pub level: PackLevel,
    /// A zip's or a 7z's password (AES-256; a 7z's file names too).
    pub password: Option<String>,
    /// Split the archive (a zip or a 7z) into files of this many bytes, at least [`LEAST_PART`].
    pub part: Option<u64>,
}

impl From<CompressFormat> for Packing {
    fn from(format: CompressFormat) -> Self {
        Packing {
            format,
            ..Packing::default()
        }
    }
}

/// Without the password, which has no place in a log.
impl std::fmt::Debug for Packing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Packing")
            .field("format", &self.format)
            .field("level", &self.level)
            .field("has_password", &self.password.is_some())
            .field("part", &self.part)
            .finish()
    }
}

impl CompressFormat {
    /// The extension the archive gets, and glint-core's word for the format: "zip", "7z", "tar.gz" or
    /// "tar.zst".
    #[must_use]
    pub fn ext(self) -> &'static str {
        match self {
            CompressFormat::Zip => "zip",
            CompressFormat::SevenZ => "7z",
            CompressFormat::TarGz => "tar.gz",
            CompressFormat::TarZst => "tar.zst",
        }
    }

    /// The format whose extension this is ("zip", "7z", "tar.gz", "tar.zst").
    #[must_use]
    pub fn from_ext(ext: &str) -> Option<Self> {
        match ext {
            "zip" => Some(CompressFormat::Zip),
            "7z" => Some(CompressFormat::SevenZ),
            "tar.gz" => Some(CompressFormat::TarGz),
            "tar.zst" => Some(CompressFormat::TarZst),
            _ => None,
        }
    }

    /// Whether a password can protect the archive (a tar can't).
    #[must_use]
    pub fn can_have_password(self) -> bool {
        matches!(self, CompressFormat::Zip | CompressFormat::SevenZ)
    }

    /// Whether the archive can be split into parts, which Glint and 7-Zip open together (a tar can't).
    #[must_use]
    pub fn can_be_split(self) -> bool {
        matches!(self, CompressFormat::Zip | CompressFormat::SevenZ)
    }

    /// Whether it can be packed harder or faster. What packs Zstandard here knows one level.
    #[must_use]
    pub fn has_levels(self) -> bool {
        self != CompressFormat::TarZst
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_know_their_extension_and_what_they_can_do() {
        let can = |format: CompressFormat| {
            assert_eq!(CompressFormat::from_ext(format.ext()), Some(format));
            (format.can_have_password(), format.can_be_split(), format.has_levels())
        };
        assert_eq!(can(CompressFormat::Zip), (true, true, true));
        assert_eq!(can(CompressFormat::SevenZ), (true, true, true));
        assert_eq!(can(CompressFormat::TarGz), (false, false, true));
        assert_eq!(can(CompressFormat::TarZst), (false, false, false));
        assert_eq!(CompressFormat::from_ext("rar"), None);
    }

    #[test]
    fn a_zip_a_7z_and_a_tar_can_be_changed_and_nothing_else() {
        for name in [
            "a.zip",
            "A.ZIP",
            "a.7z",
            "a.tar",
            "a.tgz",
            "a.txz",
            "a.tbz",
            "a.tbz2",
            "a.tzst",
            "a.tar.gz",
            "a.TAR.xz",
            "a.tar.bz2",
            "a.tar.zst",
            "a.tar.lz4",
            "ü.tar.gz",
        ] {
            assert!(is_changeable(name), "{name}");
        }
        for name in [
            "a.rar",
            "a.cab",
            "a.msi",
            "a.iso",
            "a.docx",
            "a.jar",
            "a.apk",
            "a.gz",
            "tar.gz",
            ".tar.gz",
            ".zip",
            "zip",
            "a.zip.001",
            "a.7z.001",
            "a.txt",
            "",
        ] {
            assert!(!is_changeable(name), "{name}");
        }
    }

    #[test]
    fn an_archives_folder_is_called_by_its_name_without_all_its_endings() {
        for (name, folder) in [
            ("photos.zip", "photos"),
            ("photos.tar.gz", "photos"),
            ("photos.7z.001", "photos"),
            ("v1.2.7z", "v1.2"),
            ("v1.001", "v1"),
            (".tar.gz", ".tar"),
            (".zip", ".zip"),
            ("photos", "photos"),
        ] {
            assert_eq!(unpacked_name(name), folder, "{name}");
        }
    }

    #[test]
    fn the_first_file_of_a_split_archive_is_told_by_its_name() {
        assert_eq!(split_name("photos.7z.001"), Some("photos.7z"));
        assert_eq!(split_name("Photos.ZIP.001"), Some("Photos.ZIP"));
        for other in [
            "photos.7z.002",
            "photos.001",
            "photos.rar.001",
            ".zip.001",
            "zip.001",
            "photos.7z",
        ] {
            assert_eq!(split_name(other), None, "{other}");
        }
        assert!(archive_in_path(r"C:\photos.7z.001\2024"));
        assert!(!archive_in_path(r"C:\photos.001\2024"));
    }

    #[test]
    fn a_password_doesnt_show_in_what_is_logged() {
        let packing = Packing {
            password: Some("kalimat-sirr".into()),
            ..CompressFormat::SevenZ.into()
        };
        let logged = format!("{packing:?}");
        assert!(
            logged.contains("has_password: true") && !logged.contains("sirr"),
            "{logged}"
        );
    }

    #[test]
    fn archive_paths_by_their_names() {
        assert!(archive_in_path("C:\\a\\report.docx\\word"));
        assert!(archive_in_path("C:\\a\\b.7z"));
        assert!(!archive_in_path("C:\\a\\docx\\b"));
        assert!(!archive_in_path("C:\\a\\b.zipper"));
    }

    #[test]
    fn archive_paths_edge_cases() {
        assert!(archive_in_path("C:\\a\\B.ZIP/inside"));
        assert!(archive_in_path("C:\\a\\x.tar.gz"));
        assert!(archive_in_path("C:\\a\\setup.msm"));
        assert!(!archive_in_path(""));
        assert!(!archive_in_path("C:\\a\\zip"));
        assert!(!archive_in_path("C:\\a\\.zip.txt"));
        assert!(archive_in_path("C:\\D\u{f6}\\photos.zip\\2024\\old.7z\\summer"));
    }

    #[test]
    fn browsed_and_on_request_extensions_are_told_apart() {
        assert!(is_browsed_ext("DMG") && is_browsed_ext("tgz"));
        assert!(!is_browsed_ext("docx"));
        assert!(!is_browsed_ext("ncdu"), "ncdu exports open like any unknown file now");
        assert!(is_on_request_ext("iso") && is_on_request_ext("EXE") && is_on_request_ext("msi"));
        assert!(!is_on_request_ext("zip"));
    }
}
