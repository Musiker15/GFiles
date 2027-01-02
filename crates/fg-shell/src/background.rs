//! Running on without a window (after `close_to_tray` in `glint-ui/src/startup.rs` and `startup/tray_settings.rs`), as
//! Files does unless told otherwise (`Services/Settings/GeneralSettingsService.cs`, `LeaveAppRunning`): closing hides the
//! window, and the icon in the notification area, Win+E or another start brings it back.

use crate::{NAME, answering, compact, notices, own_index, quick};
use async_channel::Sender;
use fg_views::closing;
use fg_views::properties::when_saved;
use glint_explorer::explorer::{Explorer, explorer};
use glint_explorer::platform::tray::{self, StartupError};
use glint_explorer::platform::{launch, secondary, window_state};
use glint_explorer::{core_bridge, persistence, state};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_views::components::preview::text::unsaved::{self, Among};
use glint_views::components::quick_search;
use glint_win::window::Hwnd;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

/// The first window, for what the icon asks: that comes from outside GPUI.
static MAIN: OnceLock<Hwnd> = OnceLock::new();

/// The tag of the notification that the app runs on.
const RUNS_ON: &str = "background-running";

/// Says which window is hidden and brought back.
pub(crate) fn set_main(hwnd: Hwnd) {
    MAIN.get_or_init(|| hwnd);
}

/// Shows the window as it was kept, and brings it forward. Only from outside GPUI's callbacks: the icon's own window, a
/// posted job.
pub(crate) fn reveal() {
    if let Some(hwnd) = MAIN.get() {
        window_state::show_hwnd(*hwnd);
    }
    launch::bring_to_front();
}

/// Shows the window where it is hidden: something is asked in it.
pub(crate) fn reveal_hidden(_: &mut App) {
    if is_hidden() {
        core_bridge::post_to_ui(reveal);
    }
}

/// Whether `window` closes for good. Its place is kept either way.
pub(crate) fn may_close(window: &mut Window, cx: &mut App) -> bool {
    if let Some(may) = answering::may_close(window, cx) {
        return may;
    }
    let hwnd = core_bridge::hwnd_of(window);
    if let Some(hwnd) = hwnd {
        compact::save_place(hwnd);
    }
    let hide = |cx: &App| {
        if let Some(hwnd) = hwnd {
            compact::hide(hwnd, cx);
        }
    };
    close_or_hide(window, cx, hide)
}

/// Hides `window` with `hide` where the app runs on without it: what is being copied goes on. Else it closes, asked first
/// while something runs.
pub(crate) fn close_or_hide(window: &mut Window, cx: &mut App, hide: impl FnOnce(&App)) -> bool {
    if !tray::keep_running() {
        return closing::may_close(window, cx);
    }
    // What was typed in it is asked about first: hidden, the window can stay for days. Previews in windows of their own
    // stay as they are.
    let own = Among::In(window.window_handle());
    if unsaved::is_any_among(&own, cx) {
        let again = |window: &mut Window, cx: &mut App| {
            if may_close(window, cx) {
                window.remove_window();
            }
        };
        unsaved::ask_before_leaving(&own, window, cx, Rc::new(again));
        return false;
    }
    explorer(cx).update(cx, Explorer::forget_passwords);
    hide(cx);
    tell_once(cx, crate::stays());
    false
}

/// Says that the app still runs, the first time ever. Only an `installed` one has the identity Windows asks for.
pub(crate) fn tell_once(cx: &mut App, installed: bool) {
    if !installed || !persistence::first_notice(cx, RUNS_ON, "1") {
        return;
    }
    cx.show_system_notification(SystemNotification {
        tag: RUNS_ON.into(),
        title: t!("Where did {app} go?", app = NAME),
        body: t!(
            "{app} is still running in the background, so it opens faster. Quit it from its icon in the notification area.",
            app = NAME
        ),
        actions: Vec::new(),
    });
}

/// Ends the app, asked first in its window while something runs or isn't saved.
pub(crate) fn quit(cx: &mut App) {
    if let Some(hwnd) = MAIN.get() {
        compact::save_place(*hwnd);
    }
    let Some(window) = cx.windows().first().copied() else {
        return cx.quit();
    };
    match window.update(cx, |_, window, cx| closing::may_close(window, cx)) {
        // The question is in the window.
        Ok(false) => core_bridge::post_to_ui(reveal),
        // What a properties window is writing is written to its end.
        _ => when_saved(cx, |cx| cx.quit()),
    }
}

/// Ends the app for an update, which was asked about before (`updates::confirm`).
pub(crate) fn quit_for_update(cx: &mut App) {
    if let Some(hwnd) = MAIN.get() {
        compact::save_place(*hwnd);
    }
    cx.quit();
}

/// What the icon and the key of quick search ask of GPUI, from outside it.
enum Asks {
    Search,
    Quit,
}

/// Puts the icon there and follows the settings about it. `in_tray` is a start with `--tray`: it keeps the icon for this
/// run even if the settings say otherwise, as nothing else shows that the app runs.
pub(crate) fn start(cx: &mut App, in_tray: bool) {
    let (asks, heard) = async_channel::unbounded::<Asks>();
    let search = asks.clone();
    let ready = tray::init(tray::Callbacks {
        open_main: Arc::new(reveal),
        quick_search: Some(Arc::new(move || {
            // Nothing listens any more only as the app quits.
            search.try_send(Asks::Search).ok();
        })),
        quit: Arc::new(move || {
            asks.try_send(Asks::Quit).ok();
        }),
    });
    if !ready {
        glint_core::crash::note(format_args!("Windows refused the window of {NAME}'s icon"));
    }
    cx.spawn(async move |cx| {
        while let Ok(ask) = heard.recv().await {
            cx.update(|cx| match ask {
                Asks::Search => quick_search::toggle(cx),
                Asks::Quit => quit(cx),
            });
        }
    })
    .detach();
    cx.on_system_notification_response(|response, _| {
        if response.tag == RUNS_ON {
            core_bridge::post_to_ui(reveal);
        }
    });
    apply(cx, in_tray, tray::set_tray);
    cx.observe_global::<state::UiState>(move |cx| apply(cx, in_tray, tray::set_tray))
        .detach();
    // The first profile alone says what Windows starts.
    let decides = crate::stays() && glint_core::profile::id().is_none();
    follow_start_with_windows(cx, decides, tray::set_start_with_windows);
    quick::init(cx);
    // Of several copies that run at once, one has the key.
    let shares = glint_core::portable::is_portable() || fg_views::profiles::mine(cx).is_some();
    quick::follow_key(cx, shares, tray::set_hotkey);
    own_index::follow(cx);
}

/// What the icon's settings came to when they were last applied.
#[derive(PartialEq)]
struct Applied {
    keep: bool,
    icon: bool,
}

impl Global for Applied {}

/// Does what the settings say about running on and the icon, if that changed. `set_icon` shows it or takes it away.
pub(crate) fn apply<E: std::fmt::Display>(cx: &mut App, in_tray: bool, set_icon: impl FnOnce(bool) -> Result<(), E>) {
    let settings = state::settings(cx);
    let hidden = settings.startup.keep_in_tray && settings.tray.hide_icon;
    let keep = settings.startup.keep_in_tray || in_tray;
    let wanted = Applied {
        keep,
        icon: keep && !hidden,
    };
    if cx.try_global::<Applied>() == Some(&wanted) {
        return;
    }
    let icon = wanted.icon;
    cx.set_global(wanted);
    tray::set_keep_running(keep);
    if let Err(error) = set_icon(icon) {
        // Without the icon a hidden window couldn't be found again: closing it quits.
        tray::set_keep_running(false);
        glint_core::crash::note(format_args!("the icon in the notification area wasn't made: {error}"));
        notices::say(
            Notification::error(error.to_string()).title(t!("Couldn't show Glint in the tray")),
            cx,
        );
    }
}

/// Starting with Windows as it was last asked for, and where a change is asked for.
struct Asked {
    last: Option<bool>,
    asks: Sender<bool>,
}

impl Global for Asked {}

/// Has Windows start the app at sign-in as the settings say, now and whenever they change, through `set`. That is called
/// off the UI thread, once at a time, and of several changes waiting only the last is made. A copy that isn't
/// `installed` leaves what Windows starts as it is, and says so when it is asked for more.
pub(crate) fn follow_start_with_windows(
    cx: &mut App,
    installed: bool,
    set: impl Fn(bool) -> Result<(), StartupError> + Send + Sync + 'static,
) {
    let (asks, heard) = async_channel::unbounded::<bool>();
    let set = Arc::new(set);
    cx.spawn(async move |cx| {
        while let Ok(mut wanted) = heard.recv().await {
            while let Ok(later) = heard.try_recv() {
                wanted = later;
            }
            let set = set.clone();
            let done = match (installed, wanted) {
                (true, _) => cx.background_spawn(async move { set(wanted) }).await,
                (false, true) => Err(not_installed()),
                (false, false) => Ok(()),
            };
            if let Err(error) = done
                && heard.is_empty()
            {
                cx.update(|cx| refused(wanted, &error, cx));
            }
        }
    })
    .detach();
    let last = (!installed).then(|| starts_with_windows(cx));
    cx.set_global(Asked { last, asks });
    ask(cx);
    cx.observe_global::<state::UiState>(ask).detach();
}

/// Whether the settings have Windows start the app. Not without running on: it would start where nothing shows it.
fn starts_with_windows(cx: &App) -> bool {
    let startup = &state::settings(cx).startup;
    startup.start_with_windows && startup.keep_in_tray
}

/// Why a copy run from anywhere can't start with Windows: it may be gone by then, or in the place of the installed one.
fn not_installed() -> StartupError {
    let why = if glint_core::profile::id().is_some() {
        t!("Only the first profile can start with Windows.")
    } else {
        t!("Only an installed {app} can start with Windows.", app = NAME)
    };
    StartupError::Registry(std::io::Error::other(why.to_string()))
}

/// Asks for what the settings say, unless that is what was asked last.
fn ask(cx: &mut App) {
    let wanted = starts_with_windows(cx);
    let asked = cx.global_mut::<Asked>();
    if asked.last != Some(wanted) {
        asked.last = Some(wanted);
        // The loop that takes it ends with the app.
        asked.asks.try_send(wanted).ok();
    }
}

/// Windows refused: that is said, and the switch goes back to what Windows does.
fn refused(wanted: bool, error: &StartupError, cx: &mut App) {
    let title = if wanted {
        t!("Couldn't start Glint with Windows")
    } else {
        t!("Couldn't stop Glint starting with Windows")
    };
    notices::say(Notification::error(error.to_string()).title(title), cx);
    let startup = &state::settings(cx).startup;
    // Turned off by the switch for running on, this one stays as it is.
    if startup.start_with_windows == wanted && (wanted || startup.keep_in_tray) {
        cx.global_mut::<Asked>().last = Some(!wanted);
        state::update(cx, |s| s.startup.start_with_windows = !wanted);
    }
}

/// Whether the window is out of sight while the app runs on.
pub(crate) fn is_hidden() -> bool {
    MAIN.get().is_some_and(|hwnd| !hwnd.is_visible())
}

/// Whether this process has an icon at all: the first window's has, unless it is measured.
pub(crate) fn has_icon(cx: &App) -> bool {
    crate::keeps(cx) && !secondary::is_secondary()
}
