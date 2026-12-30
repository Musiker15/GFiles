//! The pages of Windows' Settings app that quick search knows, each by its address. Windows has no list of them to ask for;
//! one that a version of Windows doesn't know opens the first page.

use glint_kit::kit::prelude::*;
use glint_kit::t;

/// A page.
pub(super) struct Page {
    /// Its address, which begins with `ms-settings:`.
    pub(super) address: String,
    /// What it is called.
    pub(super) name: SharedString,
    /// What else it is found by.
    pub(super) words: String,
}

/// `words` are separated by spaces. What the address calls the page is one too.
fn page(address: &str, name: SharedString, words: &SharedString) -> Page {
    Page {
        address: format!("ms-settings:{address}"),
        name,
        words: format!("{words} {}", address.replace('-', " ")),
    }
}

/// All of them, in the language of the app.
pub(super) fn pages() -> Vec<Page> {
    [of_the_pc(), of_looks_and_apps(), of_accounts_and_the_rest()]
        .into_iter()
        .flatten()
        .collect()
}

fn of_the_pc() -> Vec<Page> {
    vec![
        // For translators: the second text has words that the page before it is searched by.
        page(
            "display",
            t!("Display"),
            &t!("screen resolution scale brightness monitor"),
        ),
        page("nightlight", t!("Night light"), &t!("blue light warm colors evening")),
        page(
            "sound",
            t!("Sound"),
            &t!("volume speaker microphone audio output input"),
        ),
        page("apps-volume", t!("Volume mixer"), &t!("sound per app")),
        page("notifications", t!("Notifications"), &t!("banners do not disturb")),
        page("powersleep", t!("Power"), &t!("sleep battery energy screen off")),
        page("batterysaver", t!("Battery"), &t!("energy saver charge")),
        page(
            "storagesense",
            t!("Storage"),
            &t!("disk space clean up storage sense temporary"),
        ),
        page(
            "multitasking",
            t!("Multitasking"),
            &t!("snap windows virtual desktops alt tab"),
        ),
        page("project", t!("Projecting to this PC"), &t!("wireless display miracast")),
        page("remotedesktop", t!("Remote Desktop"), &t!("rdp remote access")),
        page("clipboard", t!("Clipboard"), &t!("history copy paste sync")),
        page(
            "about",
            t!("About this PC"),
            &t!("windows version processor memory computer name rename"),
        ),
        page(
            "bluetooth",
            t!("Bluetooth and devices"),
            &t!("headphones pair add device"),
        ),
        page("printers", t!("Printers and scanners"), &t!("print scan add printer")),
        page("mousetouchpad", t!("Mouse"), &t!("pointer speed scroll wheel")),
        page("devices-touchpad", t!("Touchpad"), &t!("gestures taps scroll")),
        page("pen", t!("Pen and Windows Ink"), &t!("stylus handwriting")),
        page("autoplay", t!("AutoPlay"), &t!("usb stick memory card")),
        page("usb", t!("USB"), &t!("connection notifications")),
        page(
            "network-status",
            t!("Network and internet"),
            &t!("connection status data usage"),
        ),
        page("network-wifi", t!("Wi-Fi"), &t!("wlan wireless networks password")),
        page("network-ethernet", t!("Ethernet"), &t!("lan cable ip address")),
        page("network-vpn", t!("VPN"), &t!("tunnel company network")),
        page(
            "network-mobilehotspot",
            t!("Mobile hotspot"),
            &t!("share internet connection tethering"),
        ),
        page("network-airplanemode", t!("Airplane mode"), &t!("wireless off flight")),
        page("network-proxy", t!("Proxy"), &t!("server script")),
    ]
}

fn of_looks_and_apps() -> Vec<Page> {
    vec![
        // For translators: the second text has words that the page before it is searched by.
        page(
            "personalization-background",
            t!("Background"),
            &t!("wallpaper desktop picture slideshow"),
        ),
        page(
            "personalization-colors",
            t!("Colors"),
            &t!("accent color dark light mode transparency"),
        ),
        page("themes", t!("Windows themes"), &t!("sounds mouse cursor desktop icons")),
        page("lockscreen", t!("Lock screen"), &t!("picture screen saver")),
        page("personalization-start", t!("Start menu"), &t!("start pinned recent")),
        page("taskbar", t!("Taskbar"), &t!("icons alignment system tray hide")),
        page("fonts", t!("Fonts"), &t!("typeface install font")),
        page("appsfeatures", t!("Installed apps"), &t!("uninstall remove program")),
        page(
            "defaultapps",
            t!("Default apps"),
            &t!("standard browser file types open with"),
        ),
        page(
            "optionalfeatures",
            t!("Optional features"),
            &t!("windows features add component"),
        ),
        page("startupapps", t!("Startup apps"), &t!("autostart sign in launch")),
    ]
}

fn of_accounts_and_the_rest() -> Vec<Page> {
    vec![
        // For translators: the second text has words that the page before it is searched by.
        page("yourinfo", t!("Your info"), &t!("account picture microsoft account")),
        page(
            "signinoptions",
            t!("Sign-in options"),
            &t!("password pin windows hello fingerprint face"),
        ),
        page("otherusers", t!("Other users"), &t!("family add account")),
        page("emailandaccounts", t!("Email and accounts"), &t!("mail calendar")),
        page("workplace", t!("Access work or school"), &t!("company domain")),
        page("backup", t!("Windows Backup"), &t!("sync settings onedrive")),
        page("dateandtime", t!("Date and time"), &t!("clock time zone")),
        page(
            "regionlanguage",
            t!("Language and region"),
            &t!("add language keyboard layout format"),
        ),
        page("typing", t!("Typing"), &t!("autocorrect suggestions keyboard")),
        page("gaming-gamemode", t!("Game mode"), &t!("games performance")),
        page("gaming-gamebar", t!("Game Bar"), &t!("xbox controller record")),
        page(
            "easeofaccess-display",
            t!("Text size"),
            &t!("larger letters accessibility"),
        ),
        page("easeofaccess-magnifier", t!("Magnifier"), &t!("zoom accessibility")),
        page(
            "easeofaccess-narrator",
            t!("Narrator"),
            &t!("screen reader accessibility"),
        ),
        page(
            "easeofaccess-highcontrast",
            t!("Contrast themes"),
            &t!("high contrast accessibility"),
        ),
        page(
            "easeofaccess-keyboard",
            t!("Accessibility keyboard"),
            &t!("sticky keys on-screen keyboard filter keys"),
        ),
        page("privacy", t!("Privacy and security"), &t!("permissions")),
        page(
            "privacy-location",
            t!("Location access"),
            &t!("position gps permission"),
        ),
        page("privacy-webcam", t!("Camera"), &t!("webcam permission")),
        page("privacy-microphone", t!("Microphone"), &t!("recording permission")),
        page(
            "windowsdefender",
            t!("Windows Security"),
            &t!("virus threat antivirus firewall defender"),
        ),
        page("windowsupdate", t!("Windows Update"), &t!("check for updates restart")),
        page(
            "delivery-optimization",
            t!("Delivery optimization"),
            &t!("updates from other pcs bandwidth"),
        ),
        page("recovery", t!("Recovery"), &t!("reset this pc advanced startup")),
        page("activation", t!("Activation"), &t!("product key license")),
        page("troubleshoot", t!("Troubleshoot"), &t!("fix problems")),
        page("developers", t!("For developers"), &t!("developer mode sudo terminal")),
        page("windowsinsider", t!("Windows Insider Program"), &t!("preview builds")),
    ]
}
