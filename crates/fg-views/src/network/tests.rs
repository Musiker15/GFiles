//! The network's page: devices as they answer, in groups and once each, what a press on them does, and the computers in
//! the sidebar.

use super::page::Opens;
use super::{NetworkPage, add, found, groups, init, is_looking, look, look_if_old, matching, name_of};
use crate::sidebar::model::Section;
use crate::sidebar::{FilesSidebar, id_of, key_of};
use crate::testing::{Asked, FakeSources, Looked, frame, on_explorer, open};
use async_channel::Sender;
use glint_explorer::explorer::fake::{FakeDisk, folder};
use glint_explorer::explorer::{Wider, explorer};
use glint_kit::kit::prelude::{App, Context, ElementId, Window};
use glint_model::location::Location;
use glint_views::testing as glint;
use glint_win::shell::network::{Device, DeviceKind};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::path::PathBuf;
use std::rc::Rc;

fn device(name: &str, kinds: &[DeviceKind], address: &str) -> Device {
    Device {
        name: name.into(),
        kinds: kinds.to_vec(),
        address: Some(address.into()),
        page: None,
        server: None,
    }
}

fn nas() -> Device {
    Device {
        server: Some(PathBuf::from(r"\\nas")),
        ..device("nas", &[DeviceKind::Computer], "192.168.1.5")
    }
}

fn router(kind: DeviceKind) -> Device {
    Device {
        page: Some("http://192.168.1.1".into()),
        ..device("Router", &[kind], "192.168.1.1")
    }
}

/// A look whose devices come when the test sends them.
type Tell = Sender<Result<Device, String>>;

fn looks(count: usize) -> (Vec<Tell>, FakeSources) {
    let (tell, heard): (Vec<Tell>, Vec<Looked>) = (0..count).map(|_| async_channel::unbounded()).unzip();
    let sources = FakeSources::default();
    sources.network.borrow_mut().extend(heard);
    (tell, sources)
}

fn page(cx: &mut TestAppContext, sources: FakeSources) -> VisualTestContext {
    let disk = FakeDisk::new();
    disk.folder("shell:NetworkPlacesFolder", vec![]);
    disk.folder(r"\\nas", vec![folder(r"\\nas", "music")]);
    let build = move |_: &mut Window, cx: &mut Context<NetworkPage>| {
        init(Rc::new(sources), cx);
        NetworkPage::shown(cx);
        NetworkPage::new(0, cx)
    };
    open(cx, &disk, "shell:NetworkPlacesFolder", false, build).0
}

fn send(visual: &mut VisualTestContext, tell: &Tell, device: Device) {
    tell.try_send(Ok(device)).expect("someone listens");
    frame(visual);
}

fn group(kind: DeviceKind) -> ElementId {
    id_of("fg-network-group", &format!("{kind:?}"))
}

fn tile(kind: DeviceKind, device: &Device) -> ElementId {
    let of = |text: &Option<String>| text.clone().unwrap_or_default();
    let key = format!("{kind:?}/{}/{}/{}", device.name, of(&device.address), of(&device.page));
    id_of("fg-network-device", &key)
}

fn state(visual: &mut VisualTestContext) -> String {
    glint::by_id(visual, "fg-network-state")
        .label()
        .unwrap_or_default()
        .to_string()
}

fn names(cx: &App) -> Vec<String> {
    found(cx).iter().map(|device| device.name.clone()).collect()
}

fn count(asked: &Asked) -> usize {
    asked.borrow().iter().filter(|what| *what == "devices").count()
}

#[test]
fn a_device_that_says_several_times_that_it_is_there_is_one() {
    let mut all = Vec::new();
    add(&mut all, router(DeviceKind::Other));
    add(&mut all, router(DeviceKind::Infrastructure));
    add(&mut all, router(DeviceKind::Other));
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].kinds, [DeviceKind::Infrastructure, DeviceKind::Other]);
    // Two that are called the same and aren't the same: another address, or another page.
    add(&mut all, device("Router", &[DeviceKind::Other], "192.168.1.2"));
    add(&mut all, device("Router", &[DeviceKind::Other], "192.168.1.1"));
    assert_eq!(all.len(), 3);
}

#[test]
fn a_device_is_in_every_group_it_belongs_to() {
    use DeviceKind::{Computer, Printer, Scanner};
    let mut all = Vec::new();
    add(&mut all, device("printer", &[Printer, Scanner], "192.168.1.7"));
    add(&mut all, device("Old printer", &[Printer], "192.168.1.8"));
    add(&mut all, nas());
    let shown: Vec<(DeviceKind, Vec<&str>)> = groups(&all)
        .into_iter()
        .map(|(kind, devices)| (kind, devices.iter().map(|device| device.name.as_str()).collect()))
        .collect();
    assert_eq!(
        shown,
        [
            (Computer, vec!["nas"]),
            (Printer, vec!["Old printer", "printer"]),
            (Scanner, vec!["printer"]),
        ]
    );
}

#[test]
fn shares_come_before_a_page_and_a_device_may_have_neither() {
    let both = Device {
        page: Some("http://nas".into()),
        ..nas()
    };
    assert_eq!(Opens::of(&both), Opens::Shares(Location::parse(r"\\nas")));
    assert_eq!(
        Opens::of(&router(DeviceKind::Other)),
        Opens::Page("http://192.168.1.1".into())
    );
    assert_eq!(
        Opens::of(&device("TV", &[DeviceKind::Other], "192.168.1.9")),
        Opens::Nothing
    );
}

#[gpui_kit::test]
fn devices_are_shown_as_they_answer(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (tell, sources) = looks(1);
    let mut visual = page(cx, sources);
    assert!(state(&mut visual).starts_with("Looking"), "{}", state(&mut visual));
    assert!(!glint::has_id(&mut visual, "fg-network-nothing"), "more may still come");
    assert!(!glint::has_id(&mut visual, "fg-network-again"));
    send(&mut visual, &tell[0], nas());
    assert!(glint::has_id(&mut visual, group(DeviceKind::Computer)));
    assert!(glint::has_id(&mut visual, tile(DeviceKind::Computer, &nas())));
    send(&mut visual, &tell[0], router(DeviceKind::Infrastructure));
    assert!(glint::has_id(&mut visual, group(DeviceKind::Infrastructure)));
    drop(tell);
    frame(&mut visual);
    assert_eq!(state(&mut visual), "2 devices");
    assert!(glint::has_id(&mut visual, "fg-network-again"));
}

#[gpui_kit::test]
fn a_network_without_devices_says_so(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (tell, sources) = looks(1);
    let mut visual = page(cx, sources);
    drop(tell);
    frame(&mut visual);
    assert!(glint::has_id(&mut visual, "fg-network-nothing"));
    assert!(glint::has_id(&mut visual, "fg-network-settings"));
}

#[gpui_kit::test]
fn a_computer_opens_its_shares(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (tell, sources) = looks(1);
    let mut visual = page(cx, sources);
    send(&mut visual, &tell[0], nas());
    visual.update(|window, cx| window.click(tile(DeviceKind::Computer, &nas()), cx));
    frame(&mut visual);
    let shown = visual.update(|_, cx| explorer(cx).read(cx).current_location().clone());
    assert_eq!(shown, Location::parse(r"\\nas"));
}

/// A press on a printer doesn't leave the page: the browser opens.
#[gpui_kit::test]
fn a_device_with_a_page_opens_it_in_the_browser(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (tell, sources) = looks(1);
    let mut visual = page(cx, sources);
    let router = router(DeviceKind::Infrastructure);
    send(&mut visual, &tell[0], router.clone());
    visual.update(|window, cx| window.click(tile(DeviceKind::Infrastructure, &router), cx));
    frame(&mut visual);
    assert_eq!(visual.opened_url().as_deref(), Some("http://192.168.1.1"));
    let shown = visual.update(|_, cx| explorer(cx).read(cx).current_location().clone());
    assert!(shown.is_network());
}

#[test]
fn a_router_that_shares_folders_has_its_name_and_not_its_address() {
    let shares = |name: &str| Device {
        name: name.into(),
        server: Some(PathBuf::from(r"\\192.168.1.1")),
        ..device("", &[DeviceKind::Computer], "192.168.1.1")
    };
    let all = [shares("192.168.1.1"), router(DeviceKind::Infrastructure), nas()];
    assert_eq!(name_of(&all[0], &all), "Router");
    assert_eq!(matching(&all, "router").len(), 2, "it is found by it");
    assert_eq!(name_of(&all[2], &all), "nas");
    // One with a name of its own keeps it, and so does one at an address where no router is.
    assert_eq!(name_of(&shares("box"), &all), "box");
    let other = [shares("192.168.1.1"), router(DeviceKind::Media)];
    assert_eq!(name_of(&other[0], &other), "192.168.1.1");
}

#[test]
fn a_filter_goes_by_name_and_address_in_any_case() {
    let all = [nas(), router(DeviceKind::Other)];
    let names = |filter: &str| -> Vec<String> { matching(&all, filter).into_iter().map(|one| one.name).collect() };
    assert_eq!(names(" "), ["nas", "Router"]);
    assert_eq!(names("ROUT"), ["Router"]);
    assert_eq!(names("192.168 nas"), ["nas"], "every word");
    assert_eq!(names("nas router"), Vec::<String>::new());
}

#[gpui_kit::test]
fn the_search_box_filters_the_devices_and_enter_searches_nothing(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (tell, sources) = looks(1);
    let mut visual = page(cx, sources);
    send(&mut visual, &tell[0], nas());
    send(&mut visual, &tell[0], router(DeviceKind::Infrastructure));
    on_explorer(&mut visual, |e, cx| {
        e.set_filter("nas", None, cx);
        e.run_find("nas", &Wider::default(), cx).detach();
    });
    assert!(glint::has_id(&mut visual, tile(DeviceKind::Computer, &nas())));
    assert!(!glint::has_id(&mut visual, group(DeviceKind::Infrastructure)));
    assert!(!glint::has_id(&mut visual, "fg-network-nothing"));
    let searches = visual.update(|_, cx| explorer(cx).read(cx).active_tab().is_some_and(|tab| tab.find.is_some()));
    assert!(!searches, "the page stays");
}

#[gpui_kit::test]
fn what_has_gone_goes_with_the_next_look_and_only_when_it_ends_well(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut tell, sources) = looks(3);
    let mut visual = page(cx, sources);
    send(&mut visual, &tell[0], nas());
    send(&mut visual, &tell[0], router(DeviceKind::Other));
    tell.remove(0);
    frame(&mut visual);
    // It broke off: what it didn't come to may still be there.
    visual.update(|_, cx| look(cx));
    send(&mut visual, &tell[0], nas());
    tell.remove(0).try_send(Err("no".into())).expect("someone listens");
    frame(&mut visual);
    assert_eq!(visual.update(|_, cx| names(cx)), ["nas", "Router"]);
    visual.update(|_, cx| look(cx));
    send(&mut visual, &tell[0], nas());
    assert_eq!(
        visual.update(|_, cx| names(cx)),
        ["nas", "Router"],
        "it may still answer"
    );
    tell.remove(0);
    frame(&mut visual);
    assert_eq!(visual.update(|_, cx| names(cx)), ["nas"]);
}

#[gpui_kit::test]
fn one_look_at_a_time_and_none_again_at_once(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut tell, sources) = looks(1);
    let asked = sources.asked.clone();
    let mut visual = page(cx, sources);
    visual.update(|_, cx| look(cx));
    assert_eq!(count(&asked), 1, "one runs");
    tell.clear();
    frame(&mut visual);
    assert!(!visual.update(|_, cx| is_looking(cx)));
    visual.update(|_, cx| look_if_old(cx));
    assert_eq!(count(&asked), 1, "it was just done");
    visual.update(|window, cx| window.click("fg-network-again", cx));
    frame(&mut visual);
    assert_eq!(count(&asked), 2, "asked for, it is done");
}

#[gpui_kit::test]
fn the_sidebar_has_the_page_and_the_computers_that_were_found(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let disk = FakeDisk::new();
    disk.folder("shell:NetworkPlacesFolder", vec![]);
    disk.folder(r"\\nas", vec![folder(r"\\nas", "music")]);
    let (tell, sources) = looks(1);
    let asked = sources.asked.clone();
    let build = move |window: &mut Window, cx: &mut Context<FilesSidebar>| {
        FilesSidebar::with_sources(Rc::new(sources), window, cx)
    };
    let (mut visual, _) = open(cx, &disk, "", false, build);
    let row = |path: &str| id_of("fg-side", &key_of(Section::Network, &Location::parse(path)));
    assert!(glint::has_id(&mut visual, row("shell:NetworkPlacesFolder")));
    assert_eq!(
        count(&asked),
        0,
        "nothing is sent into the network before someone asks for it"
    );
    visual.update(|_, cx| look(cx));
    send(&mut visual, &tell[0], nas());
    send(&mut visual, &tell[0], router(DeviceKind::Infrastructure));
    assert!(glint::has_id(&mut visual, row(r"\\nas")));
    visual.update(|window, cx| window.click(row("shell:NetworkPlacesFolder"), cx));
    frame(&mut visual);
    let shown = visual.update(|_, cx| explorer(cx).read(cx).current_location().clone());
    assert!(shown.is_network());
}
