//! The drives of this PC and its WSL distributions, with their names, file systems and sizes.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use glint_model::paths::into_text;
use glint_win::network::mapped_share;
use glint_win::volumes::{self, DriveLetters, DriveType, NoDiskDialogs};
use std::path::Path;
use std::sync::atomic::AtomicU32;
use std::time::Instant;

/// What kind of volume a [`Drive`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveKind {
    /// A fixed disk.
    Fixed,
    /// A removable drive, such as a USB stick or a card.
    Removable,
    /// A mapped network drive.
    Network,
    /// An optical drive.
    Cdrom,
    /// A RAM disk.
    Ram,
    /// A WSL distribution.
    Wsl,
    /// Anything else, or a drive Windows didn't answer for.
    Unknown,
}

/// A drive, or a WSL distribution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive {
    /// Root path, e.g. "C:\" or "\\wsl.localhost\Ubuntu".
    pub path: String,
    /// The volume label. For a mapped drive without one, its share. Empty when unknown.
    pub label: String,
    /// What kind of volume it is.
    pub kind: DriveKind,
    /// The file system's name, such as "NTFS". Empty when unknown.
    pub fs: String,
    /// The volume's size in bytes. 0 when unknown.
    pub total: u64,
    /// The bytes available to this account. 0 when unknown.
    pub free: u64,
    /// Whether it is a hard disk attached by USB, which Windows counts among the fixed ones.
    pub usb: bool,
}

impl Drive {
    /// Whether it can be ejected: a stick, a card, a disc, or a USB hard disk.
    #[must_use]
    pub fn is_ejectable(&self) -> bool {
        self.usb || matches!(self.kind, DriveKind::Removable | DriveKind::Cdrom)
    }
}

/// The drives of this PC, on a thread of the engine's.
///
/// # Errors
///
/// When the task that lists the drives fails.
pub async fn list_drives() -> Result<Vec<Drive>, JoinError> {
    spawn_blocking(drives).await
}

pub(crate) fn drives() -> Vec<Drive> {
    // Static because a drive's thread can outlive the call that started it (see `ask_each`).
    static ASKED: AtomicU32 = AtomicU32::new(0);

    let letters: Vec<char> = DriveLetters::now().iter().collect();
    let mut list = ask_each(&letters, &ASKED, drive_info, kind_of_silent);
    list.extend(wsl_distros());
    list
}

/// Asks `info` about each drive on a thread of its own, for 800 ms in all: a sleeping network share or an empty
/// card reader can take seconds to answer, and shouldn't hold up the others. A drive that hasn't answered by then is
/// given without its name and size, with what `silent` says it is. So is one whose thread is still out from an earlier
/// call (its bit in `asked`), at once and without being asked again: a server that doesn't answer keeps the thread for
/// some 20 seconds, and every call in that time would leave one more waiting.
pub(super) fn ask_each(
    letters: &[char],
    asked: &'static AtomicU32,
    info: impl Fn(char) -> Drive + Clone + Send + 'static,
    silent: impl Fn(char) -> DriveKind,
) -> Vec<Drive> {
    use std::sync::atomic::Ordering::SeqCst;
    use std::sync::mpsc;
    use std::time::Duration;

    let (tx, rx) = mpsc::channel();
    for (index, &letter) in letters.iter().enumerate() {
        let bit = 1 << (u32::from(letter) - u32::from('A'));
        if asked.fetch_or(bit, SeqCst) & bit != 0 {
            continue;
        }
        let (tx, info) = (tx.clone(), info.clone());
        crate::named_thread("drive-info", move || {
            // The letter can be asked again however this ended.
            let drive = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| info(letter)));
            asked.fetch_and(!bit, SeqCst);
            if let Ok(drive) = drive {
                let _ = tx.send((index, drive));
            }
        });
    }
    drop(tx);
    let deadline = Instant::now() + Duration::from_millis(800);
    let mut found: Vec<Option<Drive>> = letters.iter().map(|_| None).collect();
    while let Ok((index, drive)) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        found[index] = Some(drive);
    }
    letters
        .iter()
        .zip(found)
        .map(|(letter, drive)| {
            drive.unwrap_or_else(|| Drive {
                path: format!("{letter}:\\"),
                label: String::new(),
                kind: silent(*letter),
                fs: String::new(),
                total: 0,
                free: 0,
                usb: false,
            })
        })
        .collect()
}

/// What a drive is that didn't answer in time. Windows knows by itself which letters it gave to a share, and one whose
/// server is off still has to be there to disconnect.
fn kind_of_silent(letter: char) -> DriveKind {
    if mapped_share(letter).is_some() {
        DriveKind::Network
    } else {
        DriveKind::Unknown
    }
}

/// Installed WSL Linux distributions (`\\wsl.localhost\<name>`), read directly from the registry in
/// sub-millisecond time without waking the WSL2 VM.
fn wsl_distros() -> Vec<Drive> {
    use windows_registry::CURRENT_USER;

    let lxss = r"Software\Microsoft\Windows\CurrentVersion\Lxss";
    let Ok(root) = CURRENT_USER.open(lxss) else {
        return Vec::new();
    };
    let mut distros = Vec::new();
    for sub in root.keys().into_iter().flatten().take(64) {
        if !sub.starts_with('{') {
            continue;
        }
        if let Some(name) = glint_win::registry::get_string(&format!(r"{lxss}\{sub}"), "DistributionName") {
            let trimmed = name.trim();
            if !trimmed.is_empty() && !trimmed.to_ascii_lowercase().starts_with("docker-desktop") {
                distros.push(Drive {
                    path: format!(r"\\wsl.localhost\{trimmed}"),
                    label: trimmed.to_string(),
                    kind: DriveKind::Wsl,
                    fs: "WSL".into(),
                    total: 0,
                    free: 0,
                    usb: false,
                });
            }
        }
    }
    distros.sort_by_key(|d| d.label.to_ascii_lowercase());
    distros
}

fn drive_info(letter: char) -> Drive {
    let path = format!("{letter}:\\");
    let root = Path::new(&path);
    // No "There is no disk in the drive" dialogs for empty card readers.
    let _dialogs = NoDiskDialogs::on_this_thread();
    let kind = match volumes::drive_type(root) {
        DriveType::Removable => DriveKind::Removable,
        DriveType::Fixed => DriveKind::Fixed,
        DriveType::Remote => DriveKind::Network,
        DriveType::CdRom => DriveKind::Cdrom,
        DriveType::RamDisk => DriveKind::Ram,
        DriveType::Unknown | DriveType::NoRoot => DriveKind::Unknown,
    };
    let names = volumes::volume_names(root).unwrap_or_default();
    let space = volumes::space(root).unwrap_or_default();
    // A drive's names are shown, so they are text.
    let mut label = into_text(names.label);
    if kind == DriveKind::Network && label.is_empty() {
        // Mapped drives are best known by their share, e.g. \\server\projects.
        if let Some(share) = mapped_share(letter) {
            label = into_text(share);
        }
    }
    let usb = kind == DriveKind::Fixed && !runs_windows(letter) && volumes::is_usb(root).unwrap_or(false);
    Drive {
        path,
        label,
        kind,
        fs: into_text(names.file_system),
        total: space.total,
        free: space.available,
        usb,
    }
}

/// Whether Windows runs from the drive `letter`, which can't be ejected even from a USB case.
fn runs_windows(letter: char) -> bool {
    std::env::var_os("SystemDrive").is_some_and(|drive| drive.eq_ignore_ascii_case(format!("{letter}:")))
}
