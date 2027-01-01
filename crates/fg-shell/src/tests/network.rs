//! The network's page in the window: where it stands, what it reads again, and what can't be done there.

use super::pairs::act;
use super::*;
use glint_views::components::shown::{Shown, shown_in};
use glint_win::shell::network::DeviceKind;

const NETWORK: &str = "shell:NetworkPlacesFolder";

fn looks() -> usize {
    NETWORK_LOOKS.with(std::cell::Cell::get)
}

fn on_page(visual: &mut VisualTestContext) -> bool {
    visual.update(|_, cx| shown_in(0, cx)) == Some(Shown::Network) && testing::has_id(visual, "fg-network")
}

fn nas() -> Device {
    Device {
        name: "nas".into(),
        kinds: vec![DeviceKind::Computer],
        address: None,
        page: None,
        server: Some(r"\\nas".into()),
    }
}

#[gpui_kit::test]
fn the_network_is_looked_through_when_its_page_opens_and_again_when_asked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    NETWORK_LOOKS.with(|looks| looks.set(0));
    DEVICES.with_borrow_mut(|devices| *devices = vec![nas()]);
    let disk = disk();
    disk.folder(NETWORK, vec![]);
    disk.folder(r"\\nas", vec![]);
    let mut visual = open(cx, &disk, "C:\\x");
    assert_eq!(looks(), 0, "nobody asked");
    act(&mut visual, |e, cx| {
        e.navigate(Location::parse(NETWORK), NavOptions::default(), cx);
    });
    frame(&mut visual);
    assert!(on_page(&mut visual));
    assert_eq!(looks(), 1);
    assert!(
        !testing::has_id(&mut visual, "fg-status"),
        "there are no files to count"
    );
    // Somewhere else and back: it was just done.
    press(&mut visual, "alt-left");
    assert!(!on_page(&mut visual));
    press(&mut visual, "alt-right");
    assert!(on_page(&mut visual));
    assert_eq!(looks(), 1);
    press(&mut visual, "f5");
    assert_eq!(looks(), 2);
    // Above it is the home page, as it is above a drive.
    press(&mut visual, "alt-up");
    assert_eq!(shown(&mut visual), "");
    DEVICES.with_borrow_mut(Vec::clear);
}

#[gpui_kit::test]
fn nothing_is_made_or_put_into_the_network(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    disk.folder(NETWORK, vec![]);
    let mut visual = open(cx, &disk, NETWORK);
    assert!(on_page(&mut visual));
    let folder = read(&mut visual, |e| {
        let tab = e.active_tab().expect("a tab");
        crate::file_actions::is_on_disk(tab)
    });
    assert!(!folder, "no tool is started there");
    for keys in ["ctrl-shift-n", "ctrl-v", "delete", "f2"] {
        press(&mut visual, keys);
        assert!(on_page(&mut visual), "{keys}");
    }
}
