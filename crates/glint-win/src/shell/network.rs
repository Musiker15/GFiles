//! The computers and devices that Windows finds on the network, as File Explorer's Network shows them.

use crate::com::CoTaskString;
use crate::error::{CallError, Named};
use crate::shell::display_name;
use std::ffi::OsStr;
use std::ops::ControlFlow;
use std::path::PathBuf;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::IBindCtx;
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::UI::Shell::{
    BHID_EnumItems, IEnumShellItems, IShellItem, IShellItem2, SHCreateItemFromParsingName,
    SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_NORMALDISPLAY,
};
use windows::core::{GUID, Interface as _, w};

/// What a device is, in the order they are shown. One can be several things at once, such as a printer that scans.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DeviceKind {
    /// A PC or a server with shares.
    Computer,
    /// Plays music, pictures or films, or has them for others.
    Media,
    /// Disks for the network.
    Storage,
    /// Prints.
    Printer,
    /// Scans.
    Scanner,
    /// Prints, scans and copies.
    Multifunction,
    /// A camera.
    Camera,
    /// A screen or a projector.
    Display,
    /// A router, a switch or a repeater.
    Infrastructure,
    /// Anything else.
    Other,
}

impl DeviceKind {
    /// What Windows' word for a kind of device means. The words are the same in every language.
    fn of_word(word: &str) -> Self {
        match word.to_ascii_lowercase().as_str() {
            "computers" => Self::Computer,
            "mediadevices" | "multimediadevices" => Self::Media,
            "storage" => Self::Storage,
            "printers" => Self::Printer,
            "scanners" => Self::Scanner,
            "mfp" => Self::Multifunction,
            "camera" | "cameras" => Self::Camera,
            "displays" => Self::Display,
            "networkinfrastructure" => Self::Infrastructure,
            _ => Self::Other,
        }
    }

    /// The kinds in Windows' list of words (`MFP; Printers; Scanners`), each once. One without any is a computer where it
    /// has shares.
    fn all_in(words: &str, shares: bool) -> Vec<Self> {
        let mut kinds: Vec<Self> = words
            .split(';')
            .map(str::trim)
            .filter(|word| !word.is_empty())
            .map(Self::of_word)
            .collect();
        if kinds.is_empty() {
            kinds.push(if shares { Self::Computer } else { Self::Other });
        }
        kinds.sort_unstable();
        kinds.dedup();
        kinds
    }
}

/// A computer or a device on the network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// What it calls itself.
    pub name: String,
    /// What it is, at least one thing.
    pub kinds: Vec<DeviceKind>,
    /// Its address, where people can do something with it.
    pub address: Option<String>,
    /// The page it has for its settings: `http` or `https`, as it is the device that says it.
    pub page: Option<String>,
    /// `\\computer`, where it has shares.
    pub server: Option<PathBuf>,
}

/// What the network's devices say of themselves, without names in Windows' catalog: the page and the kinds.
const PAGE: PROPERTYKEY = pnpx(8198);
const KINDS: PROPERTYKEY = pnpx(12292);
/// The address, which is `System.Devices.IpAddress`.
const ADDRESS: PROPERTYKEY = pnpx(12297);

const fn pnpx(pid: u32) -> PROPERTYKEY {
    PROPERTYKEY {
        fmtid: GUID::from_u128(0x656A_3BB3_ECC0_43FD_8477_4AE0_404A_96CD),
        pid,
    }
}

/// Gives `found` each device as it answers, until it breaks it off. The first ones come after two seconds, the last ones
/// after half a minute, and the call waits that long.
///
/// # Errors
///
/// When the shell can't look, as on a thread without COM.
pub fn devices(mut found: impl FnMut(Device) -> ControlFlow<()>) -> Result<(), CallError> {
    // SAFETY: the name is a literal, and no bind context is passed.
    let network: IShellItem =
        unsafe { SHCreateItemFromParsingName(w!("shell:NetworkPlacesFolder"), None::<&IBindCtx>) }
            .named("SHCreateItemFromParsingName")?;
    // SAFETY: a method of the item, with no bind context and the handler's ID by reference.
    let items: IEnumShellItems =
        unsafe { network.BindToHandler(None::<&IBindCtx>, &BHID_EnumItems) }.named("IShellItem::BindToHandler")?;
    loop {
        // One at a time: several are given together only once the last of them is there.
        let mut one: [Option<IShellItem>; 1] = [None];
        let mut fetched = 0u32;
        // SAFETY: `one` goes as a slice, so `Next` fills no more than it holds, and `fetched` is a local it writes.
        unsafe { items.Next(&mut one, Some(&raw mut fetched)) }.named("IEnumShellItems::Next")?;
        if fetched == 0 {
            return Ok(());
        }
        let [Some(item)] = one else { continue };
        if let Some(device) = device_of(&item)
            && found(device).is_break()
        {
            return Ok(());
        }
    }
}

/// The device that `item` stands for. None for one without a name.
fn device_of(item: &IShellItem) -> Option<Device> {
    let name = plain(&display_name(item, SIGDN_NORMALDISPLAY)?);
    if name.trim().is_empty() {
        return None;
    }
    let server = display_name(item, SIGDN_DESKTOPABSOLUTEPARSING).and_then(|name| server_in(&plain(&name)));
    let more = item.cast::<IShellItem2>().ok();
    let says = |key: PROPERTYKEY| more.as_ref().and_then(|item| text_of(item, key));
    Some(Device {
        kinds: DeviceKind::all_in(&says(KINDS).unwrap_or_default(), server.is_some()),
        address: says(ADDRESS).filter(|address| is_for_people(address)),
        page: says(PAGE).filter(|page| is_page(page)),
        name,
        server,
    })
}

/// What `item` says at `key`, as text. None where it says nothing.
fn text_of(item: &IShellItem2, key: PROPERTYKEY) -> Option<String> {
    // SAFETY: a method of a live item, with the key by reference.
    let value = unsafe { item.GetProperty(&raw const key) }.ok()?;
    // SAFETY: the value is a local that lives through the call. The text it gives ends in a zero, was allocated by
    // `CoTaskMemAlloc` and is handed over, and `CoTaskString` frees it once.
    let text = unsafe { CoTaskString::new(PropVariantToStringAlloc(&raw const value).ok()?) };
    let text = plain(&text.to_os_string());
    (!text.is_empty()).then_some(text)
}

/// `text` with U+FFFD for each unpaired surrogate: what devices say is shown, and names nothing on a disk.
#[expect(
    clippy::disallowed_methods,
    reason = "what a device says of itself, shown with U+FFFD as its doc says"
)]
fn plain(text: &OsStr) -> String {
    text.to_string_lossy().into_owned()
}

/// The server in the shell's name `\\server`. None for the name of anything else.
fn server_in(name: &str) -> Option<PathBuf> {
    let server = name.strip_prefix(r"\\")?;
    (!server.is_empty() && !server.contains(['\\', '/'])).then(|| PathBuf::from(name))
}

/// Whether `page` is a web page's address. It comes from the device, and anything else could start a program.
fn is_page(page: &str) -> bool {
    let is = |scheme: &str| {
        page.get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    };
    (is("http://") || is("https://")) && !page.contains(|c: char| c.is_control() || c.is_whitespace())
}

/// Whether `address` says something: one that only counts on the cable it is on does not.
fn is_for_people(address: &str) -> bool {
    !address
        .get(..5)
        .is_some_and(|start| start.eq_ignore_ascii_case("fe80:"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::Sta;

    #[test]
    fn a_device_is_all_that_windows_calls_it() {
        use DeviceKind::{Computer, Infrastructure, Multifunction, Other, Printer, Scanner};
        let all = DeviceKind::all_in;
        assert_eq!(all("MFP; Printers; Scanners", false), [Printer, Scanner, Multifunction]);
        assert_eq!(all("NetworkInfrastructure", false), [Infrastructure]);
        assert_eq!(
            all("Toasters; Other", false),
            [Other],
            "one that is unknown is another device, once"
        );
        assert_eq!(all("", true), [Computer], "a computer says nothing of itself");
        assert_eq!(all(" ; ", false), [Other]);
    }

    #[test]
    fn only_a_web_page_is_opened_for_a_device() {
        for page in [
            "http://192.168.178.1",
            "HTTPS://printer.local/",
            "http://[FE80::96DD]:80/",
        ] {
            assert!(is_page(page), "{page}");
        }
        for other in [
            "",
            "file:///C:/Windows/System32/calc.exe",
            r"C:\Windows\System32\calc.exe",
            "ms-settings:network",
            "httpx://a",
            "http://a b",
            "http://a\n",
            "ähttp://a",
        ] {
            assert!(!is_page(other), "{other}");
        }
    }

    #[test]
    fn only_a_server_alone_is_one() {
        assert_eq!(server_in(r"\\192.168.178.1"), Some(PathBuf::from(r"\\192.168.178.1")));
        for other in [
            r"\\",
            r"\\nas\share",
            r"\\nas\",
            "nas",
            r"::{F02C1A0D}\Provider\uuid:1",
            "",
        ] {
            assert_eq!(server_in(other), None, "{other}");
        }
    }

    #[test]
    fn an_address_that_only_counts_on_its_cable_isnt_shown() {
        assert!(is_for_people("192.168.178.1") && is_for_people("2001:db8::1") && is_for_people("ä"));
        assert!(!is_for_people("fe80::96dd:f8ff:fe04:4786%20") && !is_for_people("FE80::1"));
    }

    /// Whatever is on the network here, perhaps nothing. The first one ends it, as all of them take half a minute.
    #[test]
    #[ignore = "waits half a minute where nothing answers"]
    fn what_answers_first_has_a_name_and_a_kind() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        devices(|device| {
            assert!(!device.name.is_empty() && !device.kinds.is_empty(), "{device:?}");
            ControlFlow::Break(())
        })
        .expect("the network is looked through");
    }
}
