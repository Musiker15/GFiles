//! What Windows tells of a drive that goes, read from its events, and heard from a disk made for the test.

use super::testing::TestDisk;
use super::*;
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};
use windows::Win32::Devices::DeviceAndDriverInstallation::CM_NOTIFY_ACTION_DEVICEREMOVEPENDING;

/// What was told, in its order.
type Heard = Arc<Mutex<Vec<Removal>>>;

fn heard(list: &Heard) -> Vec<Removal> {
    list.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Waits until `there` says so.
fn wait(there: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !there() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn an_event_is_read_by_what_it_asks_for() {
    let custom = CM_NOTIFY_ACTION_DEVICECUSTOMEVENT;
    for (action, guid, expected) in [
        (CM_NOTIFY_ACTION_DEVICEQUERYREMOVE, None, Some(Removal::Asked)),
        (CM_NOTIFY_ACTION_DEVICEQUERYREMOVEFAILED, None, Some(Removal::Refused)),
        (CM_NOTIFY_ACTION_DEVICEREMOVEPENDING, None, None),
        (CM_NOTIFY_ACTION_DEVICEREMOVECOMPLETE, None, Some(Removal::Gone)),
        (custom, Some(GUID_IO_VOLUME_LOCK), Some(Removal::LockAsked)),
        (custom, Some(GUID_IO_VOLUME_LOCK_FAILED), Some(Removal::LockOver)),
        (custom, Some(GUID_IO_VOLUME_UNLOCK), Some(Removal::LockOver)),
        (custom, Some(GUID_IO_VOLUME_MOUNT), Some(Removal::LockOver)),
        (custom, Some(GUID_DEVINTERFACE_DISK), None),
        (custom, None, None),
    ] {
        assert_eq!(Removal::read(action, guid), expected, "{action:?} {guid:?}");
    }
}

#[test]
fn a_question_and_a_lock_each_end_on_their_own() {
    use Removal::{Asked, Gone, LockAsked, LockOver, Refused};
    for (told, wanted) in [
        (&[Asked][..], true),
        (&[Asked, Refused], false),
        (&[LockAsked, LockOver], false),
        (&[LockAsked, Asked, LockOver], true),
        (&[LockAsked, Asked, LockOver, Refused], false),
        (&[Asked, LockAsked, Refused], true),
        (&[Gone, Refused, LockOver], true),
    ] {
        let mut standing = Standing::default();
        for removal in told {
            standing.hear(*removal);
        }
        assert_eq!(standing.is_wanted(), wanted, "{told:?}");
        assert_eq!(standing.is_gone(), told.contains(&Gone));
        standing.stays();
        assert_eq!(standing.is_wanted(), told.contains(&Gone));
    }
}

#[test]
fn only_the_device_itself_is_plugged_into_usb() {
    for (id, itself) in [
        (r"USB\VID_0BC2&PID_231A\NA8", true),
        (r"usb\vid_0bc2&pid_231a\na8", true),
        (r"USB\VID_0BC2&PID_231A&MI_00\6&1", false),
        (r"USBSTOR\DISK&VEN_WD&PROD_X\575", false),
        (r"SCSI\DISK&VEN_NVME\5&1", false),
    ] {
        assert_eq!(is_on_usb(id), itself, "{id}");
    }
    // Every device has a parent, and each of them a name.
    let windows = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap());
    if let Ok(number) = volumes::disk_number(windows.ancestors().last().unwrap()) {
        assert!(id_of(disk_device(number).unwrap()).is_some_and(|id| id.contains('\\')));
    }
}

#[test]
fn a_folder_is_registered_for_without_being_kept_open() {
    let folder = std::env::temp_dir().join(format!("glint-win-removal-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let notice = RemovalNotice::of(&folder, |_| {}).unwrap();
    // A folder that is open under its name keeps that name, for all others too, until it is closed.
    std::fs::remove_dir(&folder).unwrap();
    std::fs::create_dir(&folder).unwrap();
    std::fs::remove_dir(&folder).unwrap();
    drop(notice);
    let missing = RemovalNotice::of(&folder, |_| {}).unwrap_err();
    assert_eq!(missing.kind(), io::ErrorKind::NotFound);
}

#[test]
fn the_system_drives_disk_has_a_device() {
    let windows = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap());
    let root = windows.ancestors().last().unwrap();
    // A volume across several disks has no number.
    let Ok(number) = volumes::disk_number(root) else {
        return;
    };
    assert!(disk_device(number).unwrap() != 0);
    assert_eq!(disk_device(u32::MAX).unwrap_err().kind(), io::ErrorKind::NotFound);
}

#[test]
fn a_drive_goes_once_what_is_open_on_it_is_closed() {
    let Some(disk) = TestDisk::new() else { return };
    let folder = disk.root().join("folder");
    std::fs::create_dir(&folder).unwrap();
    let list = Heard::default();
    let open = Arc::new(Mutex::new(Some(std::fs::File::create(folder.join("a.txt")).unwrap())));
    let close = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let notice = {
        let (list, open, close) = (list.clone(), open.clone(), close.clone());
        RemovalNotice::of(&folder, move |removal| {
            list.lock().unwrap().push(removal);
            if removal == Removal::Asked && close.load(std::sync::atomic::Ordering::SeqCst) {
                *open.lock().unwrap() = None;
            }
        })
        .unwrap()
    };
    // Kept open, the drive stays, and that is told too.
    assert_eq!(disk.remove().unwrap_err().kind(), io::ErrorKind::ResourceBusy);
    wait(|| heard(&list).len() >= 2);
    assert_eq!(heard(&list), [Removal::Asked, Removal::Refused]);
    assert!(disk.is_there());

    list.lock().unwrap().clear();
    close.store(true, std::sync::atomic::Ordering::SeqCst);
    disk.remove_once_free().unwrap();
    wait(|| heard(&list).contains(&Removal::Gone));
    assert!(heard(&list).ends_with(&[Removal::Asked, Removal::Gone]));
    assert!(!disk.is_there());
    drop(notice);
}

#[test]
fn a_volume_wanted_for_itself_is_told_too() {
    let Some(disk) = TestDisk::new() else { return };
    let list = Heard::default();
    let told = list.clone();
    let notice = RemovalNotice::of(&disk.root(), move |removal| told.lock().unwrap().push(removal)).unwrap();
    let open = std::fs::File::create(disk.root().join("a.txt")).unwrap();
    assert!(disk.lock().is_err(), "a file is open");
    wait(|| heard(&list).len() >= 2);
    assert_eq!(heard(&list), [Removal::LockAsked, Removal::LockOver]);
    drop(open);
    list.lock().unwrap().clear();
    disk.lock().unwrap();
    wait(|| heard(&list).len() >= 2);
    assert_eq!(heard(&list)[..2], [Removal::LockAsked, Removal::LockOver]);
    drop(notice);
}

#[test]
fn a_notice_can_be_dropped_by_the_call_it_makes() {
    let Some(disk) = TestDisk::new() else { return };
    let slot: Arc<Mutex<Option<RemovalNotice>>> = Arc::default();
    let (said, dropped) = mpsc::channel();
    let its = slot.clone();
    let notice = RemovalNotice::of(&disk.root(), move |removal| {
        if removal == Removal::Asked {
            drop(its.lock().unwrap().take());
            let _ = said.send(());
        }
    })
    .unwrap();
    *slot.lock().unwrap() = Some(notice);
    disk.remove_once_free().unwrap();
    dropped.recv_timeout(Duration::from_secs(10)).unwrap();
}
