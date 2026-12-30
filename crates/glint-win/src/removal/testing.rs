//! A disk of its own for a test: made in a file, given a letter, and taken away as an ejected one is.

use super::{checked, disk_device};
use crate::volumes::{self, DriveLetters};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use windows::Win32::Devices::DeviceAndDriverInstallation::{CM_Query_And_Remove_SubTreeW, PNP_VETO_TYPE};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{FSCTL_LOCK_VOLUME, FSCTL_UNLOCK_VOLUME};

/// One at a time, as `diskpart` works on one.
static ONE: Mutex<()> = Mutex::new(());

/// Numbers the disks of this process.
static NEXT: AtomicU32 = AtomicU32::new(1);

/// A disk made in a file of the temporary folder, formatted with NTFS.
#[derive(Debug)]
pub struct TestDisk {
    letter: char,
    file: PathBuf,
    _one: MutexGuard<'static, ()>,
}

impl TestDisk {
    /// A new disk. None on a PC where tests make none: they need an administrator, and only a build server's own drives
    /// are nobody's (`CI`).
    ///
    /// # Panics
    ///
    /// When Windows doesn't make it.
    #[must_use]
    pub fn new() -> Option<Self> {
        std::env::var_os("CI")?;
        if !Command::new("net")
            .arg("session")
            .output()
            .is_ok_and(|answer| answer.status.success())
        {
            return None;
        }
        let one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        // Windows may hold on to the file of a disk that was ejected, so none has the name of one before it. Such a disk
        // can also come back and take its letter again. So Windows chooses the letter, and the label says which disk is
        // this one.
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let label = format!("GLINT{}-{number}", std::process::id());
        let file = std::env::temp_dir().join(format!("glint-test-disk-{}-{number}.vhdx", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let mut disk = Self {
            letter: '?',
            file,
            _one: one,
        };
        let made = disk.diskpart(&format!(
            "create vdisk file=\"{0}\" maximum=64 type=expandable\r\nselect vdisk file=\"{0}\"\r\nattach vdisk\r\n\
             create partition primary\r\nformat fs=ntfs quick label={label}\r\nassign noerr\r\n",
            disk.file.display()
        ));
        let until = Instant::now() + Duration::from_secs(20);
        disk.letter = loop {
            let letters = DriveLetters::now();
            let mut here = ('D'..='Z').filter(|letter| letters.contains(*letter));
            let is_ours = |letter: &char| {
                volumes::volume_names(Path::new(&format!("{letter}:\\")))
                    .is_ok_and(|names| names.label == label.as_str())
            };
            if let Some(letter) = here.find(is_ours) {
                break letter;
            }
            assert!(Instant::now() < until, "no disk came: {made}");
            std::thread::sleep(Duration::from_millis(100));
        };
        Some(disk)
    }

    /// The disk's letter.
    #[must_use]
    pub fn letter(&self) -> char {
        self.letter
    }

    /// Its root, such as `W:\`.
    #[must_use]
    pub fn root(&self) -> PathBuf {
        PathBuf::from(format!("{}:\\", self.letter))
    }

    /// Whether it is still there.
    #[must_use]
    pub fn is_there(&self) -> bool {
        volumes::has_volume(&self.root())
    }

    /// Has Windows remove it, as when it is ejected.
    ///
    /// # Errors
    ///
    /// [`io::ErrorKind::ResourceBusy`] when something on it is still open.
    pub fn remove(&self) -> io::Result<()> {
        let device = disk_device(volumes::disk_number(&self.root())?)?;
        let mut veto = PNP_VETO_TYPE::default();
        let mut by = [0u16; 260];
        // SAFETY: the device goes by value, and `veto` and `by` are locals the call writes, `by` with its length.
        checked(unsafe { CM_Query_And_Remove_SubTreeW(device, Some(&raw mut veto), Some(&mut by), 1) })
    }

    /// [`Self::remove`], tried again while another program has something open: Windows' virus scanner reads what was just
    /// written.
    ///
    /// # Errors
    ///
    /// As [`Self::remove`], once it has been busy for 20 seconds.
    pub fn remove_once_free(&self) -> io::Result<()> {
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            match self.remove() {
                Err(busy) if busy.kind() == io::ErrorKind::ResourceBusy && Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(250));
                }
                done => return done,
            }
        }
    }

    /// Takes the volume for itself and gives it back, as a program that checks it does.
    ///
    /// # Errors
    ///
    /// When something on it is open.
    pub fn lock(&self) -> io::Result<()> {
        let volume = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(3)
            .open(format!(r"\\.\{}:", self.letter))?;
        for code in [FSCTL_LOCK_VOLUME, FSCTL_UNLOCK_VOLUME] {
            let mut written = 0;
            // SAFETY: the handle is open, the code takes and gives nothing, and the call is synchronous.
            unsafe {
                DeviceIoControl(
                    HANDLE(volume.as_raw_handle()),
                    code,
                    None,
                    0,
                    None,
                    0,
                    Some(&raw mut written),
                    None,
                )
            }?;
        }
        Ok(())
    }

    /// Runs `script` and gives what it said.
    ///
    /// # Panics
    ///
    /// When the script can't be written.
    fn diskpart(&self, script: &str) -> String {
        let at: &Path = &self.file.with_extension("txt");
        std::fs::write(at, script).expect("the script is written");
        let said = Command::new("diskpart").arg("/s").arg(at).output();
        let _ = std::fs::remove_file(at);
        said.map_or_else(|error| error.to_string(), |said| said.stdout.escape_ascii().to_string())
    }
}

impl Drop for TestDisk {
    fn drop(&mut self) {
        // Says so when it was detached already, which is fine.
        self.diskpart(&format!(
            "select vdisk file=\"{}\"\r\ndetach vdisk\r\n",
            self.file.display()
        ));
        let _ = std::fs::remove_file(&self.file);
    }
}
