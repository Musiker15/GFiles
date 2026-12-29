//! `GFiles --bench-scroll <folder>` with `GLINT_FRAME_STATS=<file>`: the part of Glint's measured run
//! (`glint-ui/src/selftest/bench.rs`, copied here, as glint-ui is not a dependency) that GFiles can be measured on
//! the same way: the folder opened and left five times, opened again, scrolled with the wheel, then shown as tiles,
//! scrolled and zoomed. The settings come last, opened and closed ten times. The steps have Glint's names (`open`, `leave`, `scroll`, `change view`, `grid scroll`,
//! `grid zoom`), so `scripts/compare.ps1` reads the same measures from both reports.
//! The pointer and the wheel are made up and given to GFiles' own window; the real ones are left alone.

use glint_explorer::core_bridge;
use glint_explorer::explorer::{self, NavOptions};
use glint_kit::kit::prelude::*;
use glint_kit::perf;
use glint_model::location::Location;
use glint_model::store::ViewMode;
use glint_views::components::menus::ask_for_properties;
use glint_views::components::settings::open_at;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// How many notches the wheel turns down; half as many go back up. Glint's run turns as many.
pub const NOTCHES: usize = 120;
/// How many down over the tiles, and half as many back up, as Glint's run.
const GRID_NOTCHES: usize = 60;
/// Lines a notch, as Windows is set unless told otherwise.
const LINES: f32 = 3.;
/// How often the pointer moves and the wheel turns: at each tick of Windows' timers, 64 a second.
const POINTER: Duration = Duration::from_millis(15);
/// What a step is given to come to rest before the next.
const REST: Duration = Duration::from_millis(700);
/// The longest wait for a folder.
const FOLDER: Duration = Duration::from_secs(30);
/// How many times the folder is opened and left before it is scrolled.
const TIMES: usize = 5;
/// And how many times the properties are.
const WINDOWS: usize = 10;

/// Why a run stopped before its end.
type Stopped = &'static str;

/// The wheel's turns, in lines (down when negative): `notches` down, then half as many up.
pub fn turns(notches: usize) -> impl Iterator<Item = f32> {
    (0..notches + notches / 2).map(move |notch| if notch < notches { -LINES } else { LINES })
}

/// Where the wheel turns: over the files, half across and 60% down the window, as in Glint's run.
fn over_files(window: &Window) -> Point<Pixels> {
    let size = window.viewport_size();
    point(size.width * 0.5, size.height * 0.6)
}

/// Turns the wheel by `lines` over the files of `window`, with `modifiers` held.
pub fn wheel(window: &mut Window, cx: &mut App, lines: f32, modifiers: Modifiers) {
    let turned = ScrollEvent {
        position: over_files(window),
        delta: ScrollDelta::Lines(point(0., lines)),
        modifiers,
        ..Default::default()
    };
    window.dispatch_event(PlatformInput::Scroll(turned), cx);
}

/// Moves the pointer over the files of `window`, as a hand does before it turns the wheel.
fn point_at_files(window: &mut Window, cx: &mut App) {
    let moved = MouseMoveEvent {
        position: over_files(window),
        pressed_button: None,
        modifiers: Modifiers::default(),
    };
    window.dispatch_event(PlatformInput::MouseMove(moved), cx);
}

/// Runs the measured run on `folder` in `window`, then quits: with 1 as the exit code when it couldn't finish.
pub fn start(folder: Location, window: AnyWindowHandle, cx: &mut App) {
    cx.spawn(async move |cx| {
        let code = match run(&folder, window, cx).await {
            Ok(()) => 0,
            Err(why) => {
                eprintln!("GFiles: the measured run stopped: {why}");
                1
            }
        };
        cx.update(|cx| cx.global::<core_bridge::Core>().app.exit(code));
    })
    .detach();
}

/// The whole run.
///
/// # Errors
///
/// What the window didn't do when it was asked to: from there on the numbers would be of something else.
async fn run(folder: &Location, window: AnyWindowHandle, cx: &mut AsyncApp) -> Result<(), Stopped> {
    const OPENS: Stopped = "the folder didn't open, or has nothing in it";
    rest(cx).await;
    for _ in 0..TIMES {
        check(open(folder, cx).await, OPENS)?;
        check(leave(folder, cx).await, "the folder above didn't open")?;
    }
    check(open(folder, cx).await, OPENS)?;
    properties(window, cx).await?;
    scroll("scroll", NOTCHES, window, cx).await?;
    show_as(ViewMode::Grid, cx).await;
    scroll("grid scroll", GRID_NOTCHES, window, cx).await?;
    perf::step("grid zoom");
    // A notch toward bigger, and as many back.
    for lines in [LINES, LINES, LINES, -LINES, -LINES, -LINES] {
        check(
            in_window(window, cx, |window, cx| wheel(window, cx, lines, Modifiers::control())),
            GONE,
        )?;
        rest(cx).await;
    }
    show_as(ViewMode::List, cx).await;
    settings(window, cx).await?;
    // Glint has none of them, so they come last and change nothing the two are compared by.
    for (view, step) in [
        (ViewMode::Names, "list scroll"),
        (ViewMode::Cards, "cards scroll"),
        (ViewMode::Photos, "photos scroll"),
    ] {
        show_as(view, cx).await;
        scroll(step, GRID_NOTCHES, window, cx).await?;
    }
    Ok(())
}

const GONE: Stopped = "the window is gone";

/// Turns the wheel `notches` down and half as many back up, over the files.
///
/// # Errors
///
/// When the window went away meanwhile.
async fn scroll(step: &'static str, notches: usize, window: AnyWindowHandle, cx: &mut AsyncApp) -> Result<(), Stopped> {
    perf::step(step);
    check(in_window(window, cx, point_at_files), GONE)?;
    for lines in turns(notches) {
        check(
            in_window(window, cx, |window, cx| {
                wheel(window, cx, lines, Modifiers::default());
            }),
            GONE,
        )?;
        pause(POINTER, cx).await;
    }
    rest(cx).await;
    Ok(())
}

/// Opens the properties of the first item and closes them, ten times (`properties shown`).
///
/// # Errors
///
/// When the window went away meanwhile.
async fn properties(window: AnyWindowHandle, cx: &mut AsyncApp) -> Result<(), Stopped> {
    perf::step("properties");
    let first = cx.update(|cx| {
        let tab = explorer::explorer(cx).read(cx).active_tab()?;
        tab.rows.get(0).map(|entry| PathBuf::from(&entry.path))
    });
    let Some(path) = first else { return Ok(()) };
    for _ in 0..WINDOWS {
        let asked = path.clone();
        check(
            in_window(window, cx, |window, cx| ask_for_properties(vec![asked], window, cx)),
            GONE,
        )?;
        rest(cx).await;
        cx.update(|cx| {
            for other in cx.windows().into_iter().filter(|other| *other != window) {
                other.update(cx, |_, window, _| window.remove_window()).ok();
            }
        });
        rest(cx).await;
    }
    Ok(())
}

/// A section of each page of the settings.
const PAGES: [&str; 9] = [
    "files",
    "appearance",
    "grid",
    "copying",
    "instant-search",
    "context-menu",
    "labels",
    "tools",
    "about",
];

/// Opens the settings, goes through their pages and closes them, ten times. The memory after the first time and after
/// the last says whether something of them stays.
///
/// # Errors
///
/// When the window is gone.
async fn settings(window: AnyWindowHandle, cx: &mut AsyncApp) -> Result<(), Stopped> {
    perf::step("settings");
    for time in 1..=WINDOWS {
        for page in PAGES {
            check(
                in_window(window, cx, |window, cx| {
                    open_at(window, cx, Some(page));
                }),
                GONE,
            )?;
            rest(cx).await;
        }
        cx.update(|cx| explorer::explorer(cx).update(cx, |e, cx| e.close_tab(None, cx)));
        rest(cx).await;
        match time {
            1 => perf::note_memory("settings once"),
            WINDOWS => perf::note_memory("settings ten times"),
            _ => {}
        }
    }
    Ok(())
}

async fn show_as(view: ViewMode, cx: &mut AsyncApp) {
    perf::step("change view");
    cx.update(|cx| explorer::explorer(cx).update(cx, |e, cx| e.set_view(view, None, cx)));
    rest(cx).await;
}

/// # Errors
///
/// `why`, unless the window `did` as it was asked.
fn check(did: bool, why: Stopped) -> Result<(), Stopped> {
    did.then_some(()).ok_or(why)
}

/// Runs `act` on `window`: whether it was still there.
fn in_window(window: AnyWindowHandle, cx: &mut AsyncApp, act: impl FnOnce(&mut Window, &mut App)) -> bool {
    window.update(cx, |_, window, cx| act(window, cx)).is_ok()
}

/// Opens the folder, as Enter on it would: whether it did.
async fn open(folder: &Location, cx: &mut AsyncApp) -> bool {
    perf::step("open");
    let target = folder.clone();
    cx.update(|cx| explorer::explorer(cx).update(cx, |e, cx| e.navigate(target, NavOptions::default(), cx)));
    let opened = until(cx, |tab| {
        !tab.loading && tab.location == *folder && !tab.rows.is_empty()
    })
    .await;
    rest(cx).await;
    opened
}

/// Goes to the folder above: whether it did.
async fn leave(folder: &Location, cx: &mut AsyncApp) -> bool {
    perf::step("leave");
    cx.update(|cx| explorer::explorer(cx).update(cx, |e, cx| e.go_up(cx).detach()));
    let left = until(cx, |tab| !tab.loading && tab.location != *folder).await;
    rest(cx).await;
    left
}

/// Waits until `ready` holds of the tab shown, or [`FOLDER`] passes: whether it held.
async fn until(cx: &mut AsyncApp, ready: impl Fn(&explorer::Tab) -> bool) -> bool {
    let from = Instant::now();
    while from.elapsed() < FOLDER {
        if cx.update(|cx| explorer::explorer(cx).read(cx).active_tab().is_some_and(&ready)) {
            return true;
        }
        pause(POINTER, cx).await;
    }
    false
}

async fn rest(cx: &mut AsyncApp) {
    let from = Instant::now();
    while from.elapsed() < REST {
        pause(POINTER, cx).await;
    }
}

/// Waits `time`, and keeps how late the UI thread was to go on after it, as Glint's run does.
async fn pause(time: Duration, cx: &mut AsyncApp) {
    let timer = cx.background_executor().timer(time);
    let due = cx.background_spawn(async move {
        timer.await;
        Instant::now()
    });
    perf::note("ui thread late", perf::ms(due.await));
}
