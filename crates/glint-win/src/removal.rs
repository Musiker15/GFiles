//! Drives that go: Windows' question whether a drive may be removed, heard by whoever has a file or folder of it open,
//! and a USB disk ejected.
//!
//! Windows asks every program that registered for the drive before it takes the drive away, whoever wants it gone (File
//! Explorer, the taskbar, this process), and refuses when anything on it is still open afterwards.

use crate::volumes;
use std::cell::Cell;
use std::ffi::c_void;
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsHandle, AsRawHandle};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_DEVCAP_REMOVABLE, CM_DRP_CAPABILITIES, CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_DevNode_Registry_PropertyW,
    CM_Get_Device_IDW, CM_Get_Device_Interface_List_SizeW, CM_Get_Device_Interface_ListW,
    CM_Get_Device_Interface_PropertyW, CM_Get_Parent, CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW, CM_MapCrToWin32Err,
    CM_NOTIFY_ACTION, CM_NOTIFY_ACTION_DEVICECUSTOMEVENT, CM_NOTIFY_ACTION_DEVICEQUERYREMOVE,
    CM_NOTIFY_ACTION_DEVICEQUERYREMOVEFAILED, CM_NOTIFY_ACTION_DEVICEREMOVECOMPLETE, CM_NOTIFY_EVENT_DATA,
    CM_NOTIFY_FILTER, CM_NOTIFY_FILTER_0, CM_NOTIFY_FILTER_0_1, CM_NOTIFY_FILTER_TYPE_DEVICEHANDLE,
    CM_Register_Notification, CM_Request_Device_EjectW, CM_Unregister_Notification, CONFIGRET, CR_REMOVE_VETOED,
    CR_SUCCESS, HCMNOTIFICATION, PNP_VETO_TYPE,
};
use windows::Win32::Devices::Properties::{DEVPKEY_Device_InstanceId, DEVPROPTYPE};
use windows::Win32::Foundation::{ERROR_GEN_FAILURE, ERROR_SUCCESS, HANDLE};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES};
use windows::Win32::System::Ioctl::GUID_DEVINTERFACE_DISK;
use windows::Win32::UI::WindowsAndMessaging::{
    GUID_IO_VOLUME_LOCK, GUID_IO_VOLUME_LOCK_FAILED, GUID_IO_VOLUME_MOUNT, GUID_IO_VOLUME_UNLOCK,
};
use windows::core::{GUID, PCWSTR};

#[cfg(any(test, feature = "test-support"))]
pub mod testing;
#[cfg(test)]
mod tests;

/// What Windows tells of a drive that somebody wants gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Removal {
    /// The drive is to be removed. It goes once everything open on it is closed, which has to be done when the call
    /// that tells this returns.
    Asked,
    /// The drive stays: something on it was still open, or somebody said no.
    Refused,
    /// The drive is gone, asked for or pulled out.
    Gone,
    /// A program wants the volume for itself, to format or check it, or to eject the card or stick in its reader. It
    /// gets it once everything open there is closed, as with [`Removal::Asked`].
    LockAsked,
    /// The volume can be used again, or wasn't given to that program at all.
    LockOver,
}

/// Bytes of the event before the GUID of a custom one ends.
const EVENT_GUID_END: u32 = 24;

impl Removal {
    /// What an event of Windows' means. None for one that nobody has to act on.
    fn read(action: CM_NOTIFY_ACTION, custom: Option<GUID>) -> Option<Self> {
        match action {
            CM_NOTIFY_ACTION_DEVICEQUERYREMOVE => Some(Self::Asked),
            CM_NOTIFY_ACTION_DEVICEQUERYREMOVEFAILED => Some(Self::Refused),
            CM_NOTIFY_ACTION_DEVICEREMOVECOMPLETE => Some(Self::Gone),
            CM_NOTIFY_ACTION_DEVICECUSTOMEVENT => match custom? {
                GUID_IO_VOLUME_LOCK => Some(Self::LockAsked),
                GUID_IO_VOLUME_LOCK_FAILED | GUID_IO_VOLUME_UNLOCK | GUID_IO_VOLUME_MOUNT => Some(Self::LockOver),
                _ => None,
            },
            _ => None,
        }
    }
}

/// How a drive stands, by all that Windows told of it. The question whether it may be removed and a program's wish to
/// have the volume for itself are two things, and one of them can end while the other lasts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Standing {
    asked: bool,
    locked: bool,
    gone: bool,
}

impl Standing {
    /// Takes in what Windows tells.
    pub fn hear(&mut self, removal: Removal) {
        match removal {
            Removal::Asked => self.asked = true,
            Removal::Refused => self.asked = false,
            Removal::LockAsked => self.locked = true,
            Removal::LockOver => self.locked = false,
            Removal::Gone => self.gone = true,
        }
    }

    /// Whether nothing may be open on the drive: somebody wants it, or it is gone.
    #[must_use]
    pub fn is_wanted(self) -> bool {
        self.asked || self.locked || self.gone
    }

    /// Whether the drive is gone. It never comes back as this one.
    #[must_use]
    pub fn is_gone(self) -> bool {
        self.gone
    }

    /// Takes the drive for one that stays, as when nobody said for long how it went. One that is gone stays gone.
    pub fn stays(&mut self) {
        (self.asked, self.locked) = (false, false);
    }
}

type Told = dyn Fn(Removal) + Send + Sync;

/// Windows' word about the drive of one file or folder, as long as this lives. It keeps nothing open.
///
/// Dropping it waits for a call that is under way, so whoever drops it must not hold what that call waits for. The call
/// itself may drop it.
pub struct RemovalNotice {
    registered: HCMNOTIFICATION,
    /// What Windows calls, boxed twice so that one thin pointer names it.
    told: *mut Box<Told>,
}

impl std::fmt::Debug for RemovalNotice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemovalNotice").finish_non_exhaustive()
    }
}

// SAFETY: the registration is a token good on any thread, and what `told` points to is `Send + Sync` and freed only once
// Windows calls it no more.
unsafe impl Send for RemovalNotice {}
// SAFETY: as for `Send`; a shared notice offers nothing.
unsafe impl Sync for RemovalNotice {}

thread_local! {
    /// Whether this thread is in a call of Windows' that tells of a removal.
    static TELLING: Cell<bool> = const { Cell::new(false) };
}

impl RemovalNotice {
    /// Has `told` called, on threads of Windows', with what happens to the drive that the open file or folder `on` is
    /// on. `on` can be closed at once.
    ///
    /// # Errors
    ///
    /// When Windows doesn't tell of that drive, as for one of another computer's.
    pub fn new(on: &impl AsHandle, told: impl Fn(Removal) + Send + Sync + 'static) -> io::Result<Self> {
        let filter = CM_NOTIFY_FILTER {
            cbSize: glint_num::size_u32::<CM_NOTIFY_FILTER>(),
            FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEHANDLE,
            u: CM_NOTIFY_FILTER_0 {
                DeviceHandle: CM_NOTIFY_FILTER_0_1 {
                    hTarget: HANDLE(on.as_handle().as_raw_handle()),
                },
            },
            ..Default::default()
        };
        let told: *mut Box<Told> = Box::into_raw(Box::new(Box::new(told)));
        let mut registered = HCMNOTIFICATION::default();
        // SAFETY: `filter` is a local with its size and kind set, whose handle is open while `on` is borrowed; `told`
        // stays allocated until the registration has ended (`end`); `registered` is a local the call writes.
        let result = unsafe {
            CM_Register_Notification(
                &raw const filter,
                Some(told.cast_const().cast()),
                Some(tell),
                &raw mut registered,
            )
        };
        if let Err(error) = checked(result) {
            // SAFETY: nothing was registered, so this is the only pointer to the box made above.
            drop(unsafe { Box::from_raw(told) });
            return Err(error);
        }
        Ok(Self { registered, told })
    }

    /// [`RemovalNotice::new`] for the folder or file at `path`, which is opened only for the call.
    ///
    /// # Errors
    ///
    /// When nothing can be opened there, or Windows doesn't tell of its drive.
    pub fn of(path: &Path, told: impl Fn(Removal) + Send + Sync + 'static) -> io::Result<Self> {
        let on = std::fs::OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES.0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
            .open(path)?;
        Self::new(&on, told)
    }
}

/// Ends the registration, which waits for a call under way, and frees what it called.
fn end(registered: HCMNOTIFICATION, told: *mut Box<Told>) {
    // SAFETY: `registered` is a registration that is ended only here, once.
    let result = unsafe { CM_Unregister_Notification(registered) };
    // One that couldn't be ended may still be called: what it calls stays.
    if result == CR_SUCCESS {
        // SAFETY: `told` came from `Box::into_raw`, and Windows calls it no more once the registration has ended.
        drop(unsafe { Box::from_raw(told) });
    }
}

impl Drop for RemovalNotice {
    fn drop(&mut self) {
        /// The two parts, on their way to the thread that ends them.
        struct Parts(HCMNOTIFICATION, *mut Box<Told>);
        // SAFETY: as for `RemovalNotice`.
        unsafe impl Send for Parts {}

        let parts = Parts(self.registered, self.told);
        if TELLING.get() {
            // Ending it here would wait for this very call. Without a thread, the registration lasts with the process.
            let _ = std::thread::Builder::new().spawn(move || {
                let Parts(registered, told) = { parts };
                end(registered, told);
            });
        } else {
            end(parts.0, parts.1);
        }
    }
}

/// What Windows calls. Always says yes: a drive that must stay has something open.
///
/// # Safety
/// For Windows to call, with the context that [`RemovalNotice::new`] registered and an event of `size` bytes.
unsafe extern "system" fn tell(
    _registered: HCMNOTIFICATION,
    told: *const c_void,
    action: CM_NOTIFY_ACTION,
    event: *const CM_NOTIFY_EVENT_DATA,
    size: u32,
) -> u32 {
    let custom = (action == CM_NOTIFY_ACTION_DEVICECUSTOMEVENT && size >= EVENT_GUID_END && !event.is_null())
        // SAFETY: the event has at least the bytes up to the end of the GUID, and one of this action holds the part for
        // a handle. It is read in place, as the whole struct may be longer than the event.
        .then(|| unsafe { (&raw const (*event).u.DeviceHandle.EventGuid).read_unaligned() });
    if let Some(removal) = Removal::read(action, custom) {
        // SAFETY: the context is the box that `RemovalNotice::new` made, freed only after the last call.
        let told = unsafe { &*told.cast::<Box<Told>>() };
        TELLING.set(true);
        // A panic must not reach Windows. The panic hook has told of it by now.
        let _ = catch_unwind(AssertUnwindSafe(|| told(removal)));
        TELLING.set(false);
    }
    ERROR_SUCCESS.0
}

/// The result of a call into the configuration manager.
///
/// # Errors
///
/// The error that Windows has for it. [`io::ErrorKind::ResourceBusy`] when something said no to a removal.
fn checked(result: CONFIGRET) -> io::Result<()> {
    match result {
        CR_SUCCESS => Ok(()),
        CR_REMOVE_VETOED => Err(io::ErrorKind::ResourceBusy.into()),
        // SAFETY: both values go by value.
        other => Err(io::Error::from_raw_os_error(
            unsafe { CM_MapCrToWin32Err(other, ERROR_GEN_FAILURE.0) }.cast_signed(),
        )),
    }
}

/// Ejects the device that the volume at `root`, such as `E:\`, is on, with every volume it has: the USB case, for a disk
/// in one. Windows asks every program first ([`RemovalNotice`]) and shows nothing.
///
/// # Errors
///
/// [`io::ErrorKind::ResourceBusy`] when something on the device is still open. [`io::ErrorKind::Unsupported`] when it
/// isn't a device that can be taken out, and others when Windows can't say which device it is.
pub fn eject_disk(root: &Path) -> io::Result<()> {
    let device = removable(disk_device(volumes::disk_number(root)?)?)?;
    let mut veto = PNP_VETO_TYPE::default();
    let mut by = [0u16; 260];
    // SAFETY: the device goes by value, and `veto` and `by` are locals the call writes, `by` with its length. Given a
    // place for its reasons, Windows shows no window of its own.
    checked(unsafe { CM_Request_Device_EjectW(device, Some(&raw mut veto), Some(&mut by), 0) })
}

/// Whether the device with this instance `id` is one that is plugged into USB, and not one of the parts of such a device.
/// Above it are only hubs.
fn is_on_usb(id: &str) -> bool {
    let id = id.to_ascii_uppercase();
    id.starts_with(r"USB\") && !id.contains("&MI_")
}

/// The instance id of `device`. None when Windows can't say.
fn id_of(device: u32) -> Option<String> {
    // The longest there is, with its zero.
    let mut id = [0u16; 201];
    // SAFETY: the device goes by value, and the buffer as a slice, with its length.
    checked(unsafe { CM_Get_Device_IDW(device, &mut id, 0) }).ok()?;
    let len = id.iter().position(|unit| *unit == 0)?;
    String::from_utf16(id.get(..len)?).ok()
}

/// The nearest device from `device` up that can be taken out of the PC, but no hub or dock that others are plugged into.
///
/// # Errors
///
/// [`io::ErrorKind::Unsupported`] when there is none.
fn removable(mut device: u32) -> io::Result<u32> {
    loop {
        let mut can = 0u32;
        let mut size = glint_num::size_u32::<u32>();
        // SAFETY: `can` and `size` are locals the call writes, `size` with the bytes that `can` has.
        let result = unsafe {
            CM_Get_DevNode_Registry_PropertyW(
                device,
                CM_DRP_CAPABILITIES,
                None,
                Some((&raw mut can).cast()),
                &raw mut size,
                0,
            )
        };
        if result == CR_SUCCESS && can & CM_DEVCAP_REMOVABLE.0 != 0 {
            return Ok(device);
        }
        if id_of(device).is_some_and(|id| is_on_usb(&id)) {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let mut parent = 0;
        // SAFETY: `parent` is a local the call writes.
        if unsafe { CM_Get_Parent(&raw mut parent, device, 0) } != CR_SUCCESS {
            return Err(io::ErrorKind::Unsupported.into());
        }
        device = parent;
    }
}

/// The device of the disk with the number `number` ([`volumes::disk_number`]).
///
/// # Errors
///
/// [`io::ErrorKind::NotFound`] when no disk has that number, and others when Windows can't list the disks.
fn disk_device(number: u32) -> io::Result<u32> {
    let interface = disks()?
        .into_iter()
        .find(|name| volumes::number_of(name).is_ok_and(|its| its == number))
        .ok_or(io::ErrorKind::NotFound)?;
    // The longest a device's name is, with its zero.
    let mut id = [0u16; 201];
    let mut size = glint_num::size_u32::<[u16; 201]>();
    let mut kind = DEVPROPTYPE::default();
    // SAFETY: `interface` ends in a zero and outlives the call; `kind`, `id` and `size` are locals the call writes,
    // `size` with the bytes that `id` has.
    checked(unsafe {
        CM_Get_Device_Interface_PropertyW(
            PCWSTR(interface.as_ptr()),
            &DEVPKEY_Device_InstanceId,
            &raw mut kind,
            Some((&raw mut id).cast()),
            &raw mut size,
            0,
        )
    })?;
    let mut device = 0;
    // SAFETY: `device` is a local the call writes, and `id` ends in a zero, as Windows wrote it.
    checked(unsafe { CM_Locate_DevNodeW(&raw mut device, PCWSTR(id.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) })?;
    Ok(device)
}

/// The names that the disks in the PC are opened by, each with its zero.
///
/// # Errors
///
/// When Windows can't list them.
fn disks() -> io::Result<Vec<Vec<u16>>> {
    let mut len = 0;
    // SAFETY: `len` is a local the call writes, and the GUID is a constant.
    checked(unsafe {
        CM_Get_Device_Interface_List_SizeW(
            &raw mut len,
            &GUID_DEVINTERFACE_DISK,
            None,
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        )
    })?;
    let mut names = vec![0u16; len as usize];
    // SAFETY: the GUID is a constant, and the buffer goes as a slice, with its length.
    checked(unsafe {
        CM_Get_Device_Interface_ListW(
            &GUID_DEVINTERFACE_DISK,
            None,
            &mut names,
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        )
    })?;
    Ok(names
        .split_inclusive(|unit| *unit == 0)
        .filter(|name| name.len() > 1)
        .map(<[u16]>::to_vec)
        .collect())
}
