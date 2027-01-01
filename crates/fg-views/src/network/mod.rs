//! The computers and devices on the network: looked for when someone wants to see them, and known to every window of the
//! app from then on.

mod page;
#[cfg(test)]
mod tests;

pub use page::NetworkPage;

use crate::sources::Sources;
use glint_kit::kit::prelude::*;
use glint_win::shell::network::{Device, DeviceKind};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How long what was found counts as all there is: whoever comes back to the page within it isn't made to wait.
const FRESH: Duration = Duration::from_secs(60);

/// What was found, in every window of the app.
pub(crate) struct Network {
    sources: Rc<dyn Sources>,
    found: Vec<Device>,
    /// The search that runs. It is stopped when this goes.
    looking: Option<Task<()>>,
    /// When the last one ended.
    looked: Option<Instant>,
    /// Why Windows couldn't look.
    failed: Option<String>,
}

impl Global for Network {}

/// Looks with `sources` from now on.
pub(crate) fn init(sources: Rc<dyn Sources>, cx: &mut App) {
    // Another window of this app: what was found stays.
    if cx.has_global::<Network>() {
        cx.global_mut::<Network>().sources = sources;
        return;
    }
    cx.set_global(Network {
        sources,
        found: Vec::new(),
        looking: None,
        looked: None,
        failed: None,
    });
}

/// What was found so far.
#[must_use]
pub(crate) fn found(cx: &App) -> &[Device] {
    cx.try_global::<Network>().map_or(&[], |network| &network.found)
}

/// Whether more may still come.
#[must_use]
pub(crate) fn is_looking(cx: &App) -> bool {
    cx.try_global::<Network>()
        .is_some_and(|network| network.looking.is_some())
}

/// Why the last search didn't work.
#[must_use]
pub(crate) fn why_not(cx: &App) -> Option<&str> {
    cx.try_global::<Network>()?.failed.as_deref()
}

/// Looks for what is there, unless that was done just now.
pub(crate) fn look_if_old(cx: &mut App) {
    let network = cx.try_global::<Network>();
    let is_old = network.is_some_and(|network| network.looked.is_none_or(|ended| ended.elapsed() >= FRESH));
    if is_old {
        look(cx);
    }
}

/// Looks for what is there. What was found before stays until it is known that it has gone.
pub(crate) fn look(cx: &mut App) {
    if !cx.has_global::<Network>() || is_looking(cx) {
        return;
    }
    let heard = cx.global::<Network>().sources.devices();
    let looking = cx.spawn(async move |cx| {
        let (mut now, mut failed) = (Vec::new(), None);
        while let Ok(one) = heard.recv().await {
            match one {
                Ok(device) => {
                    add(&mut now, device.clone());
                    cx.update(|cx| add(&mut cx.global_mut::<Network>().found, device));
                }
                Err(error) => failed = Some(error),
            }
        }
        cx.update(|cx| {
            let network = cx.global_mut::<Network>();
            // One that broke off says nothing of those it didn't come to.
            if failed.is_none() {
                network.found = now;
            }
            network.looked = Some(Instant::now());
            network.looking = None;
            network.failed = failed;
        });
    });
    let network = cx.global_mut::<Network>();
    network.looking = Some(looking);
    network.failed = None;
}

/// Puts `device` among `all`, which are in the order of their names. Routers and the like say several times that they are
/// there, once for each of their services: what is called the same and leads to the same is one device, which is all that
/// they say.
fn add(all: &mut Vec<Device>, device: Device) {
    let is_same = |one: &&mut Device| {
        one.name == device.name
            && one.address == device.address
            && one.page == device.page
            && one.server == device.server
    };
    if let Some(one) = all.iter_mut().find(is_same) {
        one.kinds.extend(device.kinds);
        one.kinds.sort_unstable();
        one.kinds.dedup();
        return;
    }
    let name = device.name.to_lowercase();
    let at = all.partition_point(|one| one.name.to_lowercase() <= name);
    all.insert(at, device);
}

/// What `device` among `all` is shown as. A router that shares folders is a computer too, and calls itself by its address
/// there: it gets the name that the router at this address has.
pub(crate) fn name_of<'a>(device: &'a Device, all: &'a [Device]) -> &'a str {
    if device.address.as_ref() != Some(&device.name) {
        return &device.name;
    }
    let is_it = |one: &&Device| one.address == device.address && one.kinds.contains(&DeviceKind::Infrastructure);
    all.iter().find(is_it).map_or(&device.name, |router| &router.name)
}

/// Those of `all` that have every word of `filter` in their name or their address, each with the name it is shown as.
fn matching(all: &[Device], filter: &str) -> Vec<Device> {
    let filter = filter.to_lowercase();
    let has = |device: &Device, word: &str| {
        let address = device.address.as_deref().unwrap_or_default();
        name_of(device, all).to_lowercase().contains(word) || address.to_lowercase().contains(word)
    };
    let fits = |device: &&Device| filter.split_whitespace().all(|word| has(device, word));
    let named = |device: &Device| Device {
        name: name_of(device, all).to_owned(),
        ..device.clone()
    };
    all.iter().filter(fits).map(named).collect()
}

/// The kinds there are among `all`, in order, each with its devices.
fn groups(all: &[Device]) -> Vec<(DeviceKind, Vec<&Device>)> {
    let mut kinds: Vec<DeviceKind> = all.iter().flat_map(|device| device.kinds.iter().copied()).collect();
    kinds.sort_unstable();
    kinds.dedup();
    let of = |kind: DeviceKind| all.iter().filter(move |device| device.kinds.contains(&kind)).collect();
    kinds.into_iter().map(|kind| (kind, of(kind))).collect()
}
