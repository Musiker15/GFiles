//! Which of the actions fits what is shown and selected. Nothing else decides that: the palette, the menus and the keys
//! all ask here, and an action that doesn't fit does nothing.

use super::FileAction;
use crate::git::Place;
use glint_model::entries::{FileEntry, is_archive_file};
use glint_views::components::menus::on_disk;

/// What the active tab shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "each is a fact of its own")]
pub(crate) struct Shown {
    /// A folder on a disk that things can be made in: no archive, no phone, no Recycle Bin, no results, and Windows lets us
    /// in.
    pub folder: bool,
    /// Something of GFiles' own, where nothing is a file: the home page, the settings.
    pub nothing: bool,
    /// What of Git it takes.
    pub git: Place,
    /// There is a code editor.
    pub editor: bool,
    /// Someone wants the tools for PDFs.
    pub pdf: bool,
}

/// `Files.Shared/Helpers/FileExtensionHelpers.cs`
const CERTIFICATES: &[&str] = &["cer", "crt", "der", "pfx"];
const FONTS: &[&str] = &["fon", "otf", "ttc", "ttf"];
const PROGRAMS: &[&str] = &["exe", "bat", "cmd"];
const MEDIA: &[&str] = &[
    "mp4", "m4v", "mp4v", "3g2", "3gp2", "3gp", "3gpp", "mpg", "mp2", "mpeg", "mpe", "mpv", "mkv", "ogg", "avi", "wmv",
    "mov", "qt", "mp3", "m4a", "oga", "wav", "wma", "aac", "flac",
];
const PICTURES: &[&str] = &["png", "bmp", "jpg", "jpeg", "jfif", "gif", "tiff", "tif", "jxr"];
/// What opening runs or puts into the registry, so that reading it takes an editor.
const SCRIPTS: &[&str] = &["bat", "cmd", "ahk", "ps1", "vbs", "reg", "inf"];

/// Whether `action` can do something with what is `chosen`, or where nothing is, with the folder `shown`.
pub(crate) fn fits(action: FileAction, shown: Shown, chosen: &[&FileEntry]) -> bool {
    use FileAction as A;
    // In an archive, on a phone, in the Recycle Bin and in a closed folder nothing of this is a file that Windows could take.
    let real = chosen.iter().all(|entry| on_disk(entry));
    let some = !chosen.is_empty() && real;
    let files = |kinds: &[&str]| some && chosen.iter().all(|entry| !entry.dir && kinds.contains(&entry.ext()));
    let one = chosen.len() == 1;
    match action {
        A::Rules | A::PinToStart if chosen.is_empty() => shown.folder,
        A::Shortcut | A::Duplicate => some,
        A::FolderWithSelection => shown.folder && some,
        A::Protect => some && one && chosen.iter().all(|entry| entry.dir),
        A::Rules => real && one && chosen.iter().all(|entry| entry.dir),
        A::Stream => some && chosen.iter().all(|entry| !entry.dir),
        A::WhoHolds => some && one,
        A::Flatten => some && one && chosen.iter().all(|entry| entry.dir),
        A::ExtractFiles | A::ExtractHere | A::ExtractSmart | A::ExtractToFolder => {
            some && chosen.iter().all(|entry| is_archive_file(entry))
        }
        A::Convert => {
            let paths = chosen.iter().map(|entry| entry.path.as_path());
            some && chosen.iter().all(|entry| !entry.dir) && fg_convert::shared_family(paths).is_some()
        }
        A::PdfCombine => shown.pdf && !one && files(&["pdf"]),
        A::PdfSmaller => shown.pdf && files(&["pdf"]),
        A::PdfPages | A::PdfLock | A::PdfUnlock => shown.pdf && one && files(&["pdf"]),
        A::Database => one && files(glint_core::doctext::DATABASES),
        A::PinToStart => {
            some && chosen
                .iter()
                .all(|entry| entry.dir || matches!(entry.ext(), "exe" | "lnk"))
        }
        A::InstallCertificate => files(CERTIFICATES),
        A::InstallFont => files(FONTS),
        A::InstallDriver => one && files(&["inf"]),
        A::InstallPackage | A::RepairPackage | A::UninstallPackage => one && files(&["msi"]),
        A::RunAsAnotherUser => one && files(PROGRAMS),
        A::RunWithPowerShell => one && files(&["ps1"]),
        A::PlayAll => files(MEDIA),
        A::LockScreen => one && files(PICTURES),
        A::Slideshow => !one && files(PICTURES),
        A::Notepad => files(SCRIPTS),
        A::NewItem | A::NewFolders | A::NewShortcut | A::NewDatabase | A::NewLocked | A::TerminalAsAdmin => {
            shown.folder
        }
        A::GitFetch | A::GitPull | A::GitPush | A::GitSync | A::GitNewBranch => shown.git == Place::Inside,
        A::OpenInEditor => shown.folder && shown.editor,
        A::OpenRepoInEditor => shown.editor && shown.git == Place::Inside,
        A::GitInit | A::GitClone => shown.git == Place::Outside,
        A::OpenLog | A::OpenLogFolder | A::OpenSettingsFile => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_explorer::explorer::fake::{file, folder};
    use glint_model::entries::attr;

    const FOLDER: Shown = Shown {
        folder: true,
        nothing: false,
        git: Place::None,
        editor: false,
        pdf: false,
    };

    const EXTRACTS: [FileAction; 4] = [
        FileAction::ExtractFiles,
        FileAction::ExtractHere,
        FileAction::ExtractSmart,
        FileAction::ExtractToFolder,
    ];

    fn fitting(shown: Shown, chosen: &[FileEntry]) -> Vec<FileAction> {
        let chosen: Vec<&FileEntry> = chosen.iter().collect();
        let all = FileAction::ALL.into_iter();
        all.filter(|action| fits(*action, shown, &chosen)).collect()
    }

    fn named(name: &str) -> FileEntry {
        file("C:\\x", name, 1, 0)
    }

    #[test]
    fn each_action_fits_what_files_has_it_for() {
        use FileAction as A;
        let always = [A::OpenLog, A::OpenLogFolder, A::OpenSettingsFile];
        let folder_shown = [
            A::NewItem,
            A::NewFolders,
            A::NewShortcut,
            A::NewDatabase,
            A::NewLocked,
            A::TerminalAsAdmin,
        ];
        let any_file = [A::Shortcut, A::Duplicate, A::FolderWithSelection, A::Stream];
        for (names, own) in [
            (vec!["a.txt"], vec![A::Convert]),
            (vec!["a.docx", "b.xlsx"], vec![A::Convert]),
            (vec!["a.unknown"], vec![]),
            (vec!["a.sqlite"], vec![A::Database]),
            (vec!["a.sqlite", "b.DB"], vec![]),
            (vec!["a.cer", "b.PFX"], vec![A::InstallCertificate]),
            (vec!["a.ttf"], vec![A::InstallFont]),
            (vec!["a.zip", "b.7z"], EXTRACTS.to_vec()),
            (vec!["a.inf"], vec![A::InstallDriver, A::Notepad]),
            (vec!["a.inf", "b.inf"], vec![A::Notepad]),
            (
                vec!["a.msi"],
                vec![A::InstallPackage, A::RepairPackage, A::UninstallPackage],
            ),
            (vec!["a.msi", "b.msi"], Vec::new()),
            (vec!["a.exe"], vec![A::RunAsAnotherUser, A::PinToStart]),
            (vec!["a.bat"], vec![A::RunAsAnotherUser, A::Notepad]),
            (vec!["a.ps1"], vec![A::RunWithPowerShell, A::Notepad]),
            (vec!["a.mp3"], vec![A::PlayAll, A::Convert]),
            (vec!["a.mp3", "b.mkv"], vec![A::PlayAll]),
            (vec!["a.mp3", "b.txt"], vec![]),
            (vec!["a.jpg"], vec![A::LockScreen, A::Convert]),
            (vec!["a.jpg", "b.png"], vec![A::Slideshow, A::Convert]),
        ] {
            let chosen: Vec<FileEntry> = names.iter().map(|name| named(name)).collect();
            let mut wanted = [&always[..], &folder_shown, &any_file, &own].concat();
            if names.len() == 1 {
                wanted.push(A::WhoHolds);
            }
            wanted.sort();
            assert_eq!(fitting(FOLDER, &chosen), wanted, "{names:?}");
        }
        let mut wanted = [
            &always[..],
            &folder_shown,
            &[
                A::Shortcut,
                A::Duplicate,
                A::FolderWithSelection,
                A::Flatten,
                A::PinToStart,
                A::WhoHolds,
                A::Protect,
                A::Rules,
            ],
        ]
        .concat();
        wanted.sort();
        assert_eq!(fitting(FOLDER, &[folder("C:\\x", "sub")]), wanted);
        let mut wanted = [&always[..], &folder_shown, &[A::PinToStart, A::Rules]].concat();
        wanted.sort();
        assert_eq!(fitting(FOLDER, &[]), wanted, "with nothing selected");
        assert!(!fitting(Shown::default(), &[]).contains(&A::Rules), "without a folder");
        let two = [folder("C:\\x", "sub"), folder("C:\\x", "other")];
        assert!(!fitting(FOLDER, &two).contains(&A::Rules), "one folder at a time");
    }

    #[test]
    fn pdfs_have_tools_once_someone_wants_them() {
        use FileAction as A;
        let tools = [A::PdfCombine, A::PdfPages, A::PdfSmaller, A::PdfLock, A::PdfUnlock];
        let there = |shown, names: &[&str]| {
            let chosen: Vec<FileEntry> = names.iter().map(|name| named(name)).collect();
            let mut fitting = fitting(shown, &chosen);
            fitting.retain(|action| tools.contains(action));
            fitting
        };
        let on = Shown { pdf: true, ..FOLDER };
        assert_eq!(there(on, &["a.pdf"]), tools[1..]);
        assert_eq!(there(on, &["a.pdf", "b.PDF"]), [A::PdfCombine, A::PdfSmaller]);
        assert_eq!(there(on, &["a.pdf", "b.txt"]), []);
        assert_eq!(there(on, &[]), []);
        assert_eq!(there(FOLDER, &["a.pdf", "b.pdf"]), []);
    }

    #[test]
    fn where_nothing_can_change_only_the_apps_own_are_left() {
        use FileAction as A;
        let own = [A::OpenLog, A::OpenLogFolder, A::OpenSettingsFile];
        for flag in [attr::RECYCLED, attr::IN_ARCHIVE, attr::CLOSED, attr::ON_DEVICE] {
            for name in ["a.exe", "a.ttf", "a.ps1", "a.jpg", "a.mp3", "a.db"] {
                let mut entry = named(name);
                entry.attrs |= flag;
                assert_eq!(fitting(Shown::default(), &[entry]), own, "{name}, {flag:x}");
            }
        }
        // Of a search's results each is somewhere, but there is no folder to make something in.
        let found = fitting(Shown::default(), &[named("a.jpg")]);
        assert!(found.contains(&A::Shortcut) && found.contains(&A::LockScreen));
        assert!(!found.contains(&A::FolderWithSelection) && !found.contains(&A::NewItem));
    }
}
