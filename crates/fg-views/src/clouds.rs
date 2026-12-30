//! The folders of the cloud providers, whether `OneDrive` takes care of its own, and starting it.

use crate::sources::{CloudFolder, Sources, Turns};
use fg_theme::palette;
use glint_explorer::explorer;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_kit::theme::{self, Tone};
use glint_model::location::Location;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

/// The one read there is, for [`Turns`].
const READ: &str = "clouds";
/// How often it is looked whether `OneDrive` runs, once it was started, and how many times at most.
const LOOK_EVERY: Duration = Duration::from_secs(1);
const LOOKS: u32 = 30;
/// The same while someone signs in, which goes on in a window of its own: a press starts it again soon.
const LOOKS_SIGNED_OUT: u32 = 3;

/// The cloud folders, in every window of the app.
pub(crate) struct Clouds {
    sources: Rc<dyn Sources>,
    folders: Vec<CloudFolder>,
    turns: Turns,
    /// `OneDrive` was started, and it isn't seen yet that it runs.
    starting: bool,
}

impl Global for Clouds {}

/// Reads them from `sources` from now on.
pub(crate) fn init(sources: Rc<dyn Sources>, cx: &mut App) {
    // Another window of this app: what is known, and whether it starts, stays.
    if cx.has_global::<Clouds>() {
        cx.global_mut::<Clouds>().sources = sources;
        return;
    }
    cx.set_global(Clouds {
        sources,
        folders: Vec::new(),
        turns: Turns::default(),
        starting: false,
    });
}

/// Reads them again.
pub(crate) fn read(cx: &mut App) {
    if !cx.has_global::<Clouds>() {
        return;
    }
    if !cx.global_mut::<Clouds>().turns.begin(READ) {
        return;
    }
    let reading = cx.global::<Clouds>().sources.cloud();
    cx.spawn(async move |cx| {
        let folders = reading.await;
        cx.update(|cx| {
            let clouds = cx.global_mut::<Clouds>();
            clouds.folders = folders;
            if clouds.turns.end(READ) {
                read(cx);
            }
        });
    })
    .detach();
}

/// The folders there are.
#[must_use]
pub(crate) fn folders(cx: &App) -> &[CloudFolder] {
    cx.try_global::<Clouds>().map_or(&[], |clouds| &clouds.folders)
}

/// Whether `OneDrive` was just started.
#[must_use]
pub(crate) fn is_starting(cx: &App) -> bool {
    cx.try_global::<Clouds>().is_some_and(|clouds| clouds.starting)
}

/// Whether `path` is in a folder that `OneDrive` should take care of and doesn't, because it doesn't run.
#[must_use]
pub fn is_off_at(path: &Path, cx: &App) -> bool {
    is_off(&Location::from_path(path), cx)
}

fn is_off(place: &Location, cx: &App) -> bool {
    let off = folders(cx).iter().filter(|folder| folder.off);
    off.filter_map(|folder| folder.path.as_ref())
        .any(|root| place.is_in(&Location::from_path(root).text()))
}

/// Starts `OneDrive`, which goes to its folders without a window. Where nobody is signed in it asks for that.
pub fn start(cx: &mut App) {
    if is_starting(cx) || !cx.has_global::<Clouds>() {
        return;
    }
    let signed_in = folders(cx).iter().any(|folder| folder.off && folder.path.is_some());
    let clouds = cx.global_mut::<Clouds>();
    clouds.starting = true;
    let starting = clouds.sources.start_one_drive(signed_in);
    cx.spawn(async move |cx| {
        let started = starting.await;
        if started.is_ok() {
            for _ in 0..if signed_in { LOOKS } else { LOOKS_SIGNED_OUT } {
                cx.background_executor().timer(LOOK_EVERY).await;
                cx.update(read);
                if cx.update(|cx| !folders(cx).iter().any(|folder| folder.off)) {
                    break;
                }
            }
        }
        cx.update(|cx| {
            cx.global_mut::<Clouds>().starting = false;
            if let Err(why) = started {
                let note = Notification::error(why).title(t!("Couldn't start OneDrive"));
                if let Some(window) = cx.windows().first() {
                    window
                        .update(cx, |_, window, cx| window.push_notification(note, cx))
                        .ok();
                }
            }
        });
    })
    .detach();
}

/// The bar over a folder of `OneDrive`'s while it doesn't run.
pub struct CloudBar {
    pane: usize,
    _subscriptions: [Subscription; 2],
}

impl CloudBar {
    /// For what `pane` shows (`explorer::init` must have run).
    pub fn new(pane: usize, cx: &mut Context<Self>) -> Self {
        let explorer = explorer::explorer(cx);
        Self {
            pane,
            _subscriptions: [
                cx.observe(&explorer, |_, _, cx| cx.notify()),
                cx.observe_global::<Clouds>(|_, cx| cx.notify()),
            ],
        }
    }

    fn shows(&self, cx: &App) -> bool {
        let tab = explorer::explorer(cx).read(cx).pane_tab(self.pane);
        tab.is_some_and(|tab| is_off(&tab.location, cx))
    }
}

impl Render for CloudBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.shows(cx) {
            return div().into_any_element();
        }
        let (p, t) = (palette(cx), theme::tokens(cx));
        let said = t!("OneDrive isn't running. Nothing here is synced, and files that are only online don't open.");
        let starting = is_starting(cx);
        row_start()
            .id(("fg-cloud-bar", self.pane))
            .role(Role::Group)
            .aria_label(said.clone())
            .test_support()
            .flex_none()
            .w_full()
            .min_h(px(36.))
            .gap(px(8.))
            .px(px(12.))
            .py(px(4.))
            .border_b_1()
            .border_color(p.divider)
            .bg(Tone::Amber.tint(0.10))
            .text_size(theme::size::SM)
            .child(
                icon(IconName::CloudOff)
                    .size_4()
                    .flex_none()
                    .text_color(Tone::Amber.bar_text(t.dark)),
            )
            .child(div().flex_1().min_w_0().child(said))
            .child(
                Button::new(("fg-cloud-start", self.pane))
                    .small()
                    .label(if starting {
                        t!("Starting OneDrive…")
                    } else {
                        t!("Start OneDrive")
                    })
                    .loading(starting)
                    .disabled(starting)
                    .on_click(|_, _, cx| start(cx)),
            )
            .into_any_element()
    }
}
