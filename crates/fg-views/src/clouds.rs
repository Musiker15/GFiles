//! The folders of the cloud providers, whether `OneDrive` takes care of its own, and starting it.

use crate::sources::{CloudFolder, Sources, Turns};
use fg_theme::palette;
use glint_explorer::explorer::{self, CloudIsOff};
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
/// How long File Explorer may take to start it, and `OneDrive`'s folders to say how they are.
const PATIENCE: Duration = Duration::from_secs(15);
/// How often it is looked how a folder is that is shown and off.
const FOLLOW_EVERY: Duration = Duration::from_secs(5);

/// What `OneDrive` is started for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Account {
    /// The folders of those who are signed in.
    SignedIn,
    /// To sign in.
    Missing,
}

impl Account {
    /// That of `folder`.
    pub(crate) fn of(folder: &CloudFolder) -> Self {
        if folder.path.is_some() {
            Self::SignedIn
        } else {
            Self::Missing
        }
    }
}

/// The cloud folders, in every window of the app.
pub(crate) struct Clouds {
    sources: Rc<dyn Sources>,
    folders: Vec<CloudFolder>,
    turns: Turns,
    /// `OneDrive` was started for these, and it isn't seen yet that it runs.
    starting: Vec<Account>,
}

impl Global for Clouds {}

/// Reads them from `sources` from now on.
pub(crate) fn init(sources: Rc<dyn Sources>, cx: &mut App) {
    cx.set_global(CloudIsOff(is_off_now));
    // Another window of this app: what is known, and whether it starts, stays.
    if cx.has_global::<Clouds>() {
        cx.global_mut::<Clouds>().sources = sources;
        return;
    }
    cx.set_global(Clouds {
        sources,
        folders: Vec::new(),
        turns: Turns::default(),
        starting: Vec::new(),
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

/// Whether `OneDrive` was just started for `account`.
#[must_use]
pub(crate) fn is_starting(account: Account, cx: &App) -> bool {
    cx.try_global::<Clouds>()
        .is_some_and(|clouds| clouds.starting.contains(&account))
}

/// Whether nothing brings the files here that are only online, at `path`. What was read last may be over: where that says
/// so, it is asked again. A folder that doesn't answer isn't a reason to leave a file closed.
fn is_off_now(path: &Path, cx: &mut App) -> Option<Task<bool>> {
    let place = Location::from_path(path);
    if !is_off(&place, cx) {
        return None;
    }
    let reading = cx.global::<Clouds>().sources.cloud();
    Some(cx.spawn(async move |cx| {
        let Ok(folders) = reading.with_timeout(PATIENCE, cx.background_executor()).await else {
            return false;
        };
        cx.update(|cx| {
            cx.global_mut::<Clouds>().folders = folders;
            is_off(&place, cx)
        })
    }))
}

/// Whether `place` is in a folder that `OneDrive` should take care of and didn't when it was read last.
fn is_off(place: &Location, cx: &App) -> bool {
    let off = folders(cx).iter().filter(|folder| folder.off);
    off.filter_map(|folder| folder.path.as_ref())
        .any(|root| place.is_in(&Location::from_path(root).text()))
}

/// Starts `OneDrive` for `account`: it goes to its folders without a window, or asks for the sign-in.
pub fn start(account: Account, cx: &mut App) {
    if is_starting(account, cx) || !cx.has_global::<Clouds>() {
        return;
    }
    let signed_in = account == Account::SignedIn;
    let clouds = cx.global_mut::<Clouds>();
    clouds.starting.push(account);
    let starting = clouds.sources.start_one_drive(signed_in);
    cx.spawn(async move |cx| {
        let started = starting.with_timeout(PATIENCE, cx.background_executor()).await;
        let started = started.unwrap_or_else(|_| Err(t!("File Explorer doesn't answer").into()));
        let mut runs = false;
        if started.is_ok() {
            for _ in 0..if signed_in { LOOKS } else { LOOKS_SIGNED_OUT } {
                cx.background_executor().timer(LOOK_EVERY).await;
                cx.update(read);
                runs = cx.update(|cx| {
                    let mut asked = folders(cx).iter().filter(|folder| Account::of(folder) == account);
                    !asked.any(|folder| folder.off)
                });
                if runs {
                    break;
                }
            }
        }
        cx.update(|cx| {
            cx.global_mut::<Clouds>().starting.retain(|one| *one != account);
            match started {
                Err(why) => say(Notification::error(why).title(t!("Couldn't start OneDrive")), cx),
                Ok(()) if signed_in && !runs => {
                    let look = t!("Its icon in the notification area may say why.");
                    say(Notification::info(look).title(t!("OneDrive isn't connected yet")), cx);
                }
                Ok(()) => {}
            }
        });
    })
    .detach();
}

fn say(note: Notification, cx: &mut App) {
    if let Some(window) = cx.windows().first() {
        window
            .update(cx, |_, window, cx| window.push_notification(note, cx))
            .ok();
    }
}

/// The bar over a folder of `OneDrive`'s while it doesn't run.
pub struct CloudBar {
    pane: usize,
    /// Looks how the folder is while it is off: it may have been started elsewhere.
    following: Option<Task<()>>,
    _subscriptions: [Subscription; 2],
}

impl CloudBar {
    /// For what `pane` shows (`explorer::init` must have run).
    pub fn new(pane: usize, cx: &mut Context<Self>) -> Self {
        let explorer = explorer::explorer(cx);
        Self {
            pane,
            following: None,
            _subscriptions: [
                cx.observe(&explorer, |this, _, cx| this.follow(cx)),
                cx.observe_global::<Clouds>(Self::follow),
            ],
        }
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        if !self.shows(cx) {
            self.following = None;
        } else if self.following.is_none() {
            self.following = Some(cx.spawn(async move |_, cx| {
                loop {
                    cx.background_executor().timer(FOLLOW_EVERY).await;
                    cx.update(read);
                }
            }));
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
        let starting = is_starting(Account::SignedIn, cx);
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
                    .on_click(|_, _, cx| start(Account::SignedIn, cx)),
            )
            .into_any_element()
    }
}
