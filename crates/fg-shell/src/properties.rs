//! The properties windows: one for each item or selection asked about, beside the main window.

use fg_properties::{Compatibility, Layers, Page, Sid, SignedIn, Subject};
use fg_views::properties::{Host, PropertiesWindow};
use glint_explorer::core_bridge;
use glint_explorer::explorer::{self, LaunchTarget};
use glint_explorer::platform::pickers::{self, Options};
use glint_kit::kit::prelude::*;
use glint_kit::{interface_size, t, theme};
use glint_model::file_types;
use glint_model::location::Location;
use glint_model::paths::into_text;
use glint_views::components::menus;
use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Component, Path, PathBuf, Prefix};
use std::rc::Rc;
use std::time::Instant;
use windows_registry::CURRENT_USER;

/// The window's size (`FilePropertiesHelpers.cs:28-29`), and the least one that shows a page.
const SIZE: Size<Pixels> = size(px(800.), px(500.));
const LEAST: Size<Pixels> = size(px(460.), px(500.));

/// A window that is open.
struct Open {
    window: AnyWindowHandle,
    view: WeakEntity<PropertiesWindow>,
}

/// The windows that are open.
#[derive(Default)]
struct Windows(Vec<Open>);

impl Global for Windows {}

/// Has every "Properties" in the menus open the window.
pub(crate) fn init(cx: &mut App) {
    menus::use_properties(cx, Rc::new(open));
}

/// Shows the properties of the items at `paths`, all of them in one window. What only Windows knows is shown by Windows.
pub(crate) fn open(paths: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    if !paths.iter().all(|path| is_known(path)) {
        if let Some(path) = paths.first() {
            menus::show_properties(path, window, cx);
        }
        return;
    }
    let Some(subject) = fg_properties::subject(paths) else {
        return;
    };
    if let Some(shown) = window_of(&subject, cx)
        && shown.update(cx, |_, window, _| window.activate_window()).is_ok()
    {
        return;
    }
    show(subject, window, cx);
}

/// Shows the page on which the folder at `path` gets an icon from a file.
pub(crate) fn open_icons(path: &Path, window: &mut Window, cx: &mut App) {
    open(vec![path.to_path_buf()], window, cx);
    let Some(subject) = fg_properties::subject(vec![path.to_path_buf()]) else {
        return;
    };
    let views: Vec<_> = cx
        .default_global::<Windows>()
        .0
        .iter()
        .map(|open| open.view.clone())
        .collect();
    for view in views.iter().filter_map(WeakEntity::upgrade) {
        view.update(cx, |view, cx| {
            if *view.subject() == subject {
                view.turn_to(Page::Customization, cx);
            }
        });
    }
}

/// What each open window is about, an item renamed there with its new path.
fn all_open(cx: &mut App) -> Vec<(Subject, AnyWindowHandle)> {
    let open: Vec<_> = cx
        .default_global::<Windows>()
        .0
        .iter()
        .map(|open| (open.view.clone(), open.window))
        .collect();
    open.into_iter()
        .filter_map(|(view, window)| Some((view.upgrade()?.read(cx).subject().clone(), window)))
        .collect()
}

/// The window that shows `subject` already.
fn window_of(subject: &Subject, cx: &mut App) -> Option<AnyWindowHandle> {
    let mut open = all_open(cx).into_iter();
    open.find(|(about, _)| about == subject).map(|(_, window)| window)
}

/// Opens the window of `subject`, in the middle of the window it is asked for in.
fn show(subject: Subject, over: &Window, cx: &mut App) {
    let asked = Instant::now();
    let grown = interface_size::times();
    let size = size(SIZE.width * grown, SIZE.height * grown);
    let screen = over.display(cx);
    let at = Bounds::centered_at(over.bounds().center(), size).origin;
    let bounds = match &screen {
        Some(screen) => placed(at, size, screen.visible_bounds()),
        None => Bounds::new(at, size),
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(t!("Properties")),
            ..TitleBar::title_bar_options()
        }),
        window_background: theme::window_background(cx),
        window_min_size: Some(LEAST),
        display_id: screen.map(|screen| screen.id()),
        is_minimizable: false,
        ..TitleBar::window_options()
    };
    let opened = crate::open_clear(options, cx, move |window, cx| {
        interface_size::apply(window, cx);
        cx.new(|cx| {
            let mut view = PropertiesWindow::new(subject, Rc::new(Shell), window, cx);
            view.asked_at(asked);
            view
        })
    });
    let (window, view) = match opened {
        Ok(opened) => opened,
        Err(error) => {
            glint_core::crash::note(format_args!("couldn't open the properties: {error:#}"));
            return;
        }
    };
    if let Ok(Some(hwnd)) = window.update(cx, |_, window, _| core_bridge::hwnd_of(window)) {
        fg_properties::never_maximized(hwnd.raw());
    }
    let id = view.entity_id();
    cx.observe_release(&view, move |_, cx| {
        cx.default_global::<Windows>()
            .0
            .retain(|open| open.view.entity_id() != id);
    })
    .detach();
    let view = view.downgrade();
    cx.default_global::<Windows>().0.push(Open { window, view });
}

/// Shows Windows' window that formats the drive `letter`, until it is closed.
pub(crate) fn format_window(letter: char, window: &mut Window, cx: &mut App) -> Task<()> {
    let owner = core_bridge::hwnd_of(window).map_or(0, glint_win::window::Hwnd::raw);
    let (closed, waits) = async_channel::bounded::<()>(1);
    // Windows' window runs until it is closed, on the thread that showed it.
    let shown = std::thread::Builder::new().name("format".into()).spawn(move || {
        fg_properties::format_dialog(owner, letter);
        drop(closed);
    });
    if let Err(error) = shown {
        glint_core::crash::note(format_args!("couldn't show the window that formats: {error}"));
    }
    cx.background_spawn(async move {
        waits.recv().await.ok();
    })
}

/// A window of `size` with its corner at `at`, moved so far that all of it is in `area`.
pub(crate) fn placed(at: Point<Pixels>, size: Size<Pixels>, area: Bounds<Pixels>) -> Bounds<Pixels> {
    let last = area.bottom_right() - point(size.width, size.height);
    let origin = point(at.x.min(last.x).max(area.origin.x), at.y.min(last.y).max(area.origin.y));
    Bounds::new(origin, size)
}

/// Whether the window can show the item at `path`: one on a drive or a share. What is on a phone or in an
/// archive has no path that files are opened by, and a computer isn't a file.
fn is_known(path: &Path) -> bool {
    let on_a_disk = match path.components().next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(_) | Prefix::VerbatimDisk(_) => true,
            Prefix::UNC(_, share) | Prefix::VerbatimUNC(_, share) => !share.is_empty(),
            Prefix::Verbatim(_) | Prefix::DeviceNS(_) => false,
        },
        _ => false,
    };
    let archived = matches!(Location::from_path(path), Location::Archive { inside, .. } if !inside.is_empty());
    on_a_disk && !archived
}

/// The main window is gone: these go with it, those that are saving once that is done.
pub(crate) fn close_all(cx: &mut App) {
    let open: Vec<_> = cx
        .default_global::<Windows>()
        .0
        .iter()
        .map(|open| (open.window, open.view.clone()))
        .collect();
    for (window, view) in open {
        window
            .update(cx, |_, window, cx| view.update(cx, |view, cx| view.go(window, cx)).ok())
            .ok();
    }
}

/// What each open window is about.
#[cfg(test)]
pub(crate) fn shown(cx: &mut App) -> Vec<Vec<PathBuf>> {
    let open = all_open(cx).into_iter();
    open.map(|(subject, _)| match subject {
        Subject::Items(paths) => paths,
        Subject::Drive(root) => vec![root],
    })
    .collect()
}

/// The app, as its properties windows see it.
struct Shell;

impl Host for Shell {
    fn rename(&self, path: &Path, name: &str, cx: &mut App) -> Task<Result<PathBuf, String>> {
        let from = path.to_path_buf();
        let renaming = explorer::explorer(cx).update(cx, |explorer, cx| explorer.rename_path(path, name, cx));
        let is_program = fg_properties::is_program(path);
        cx.background_spawn(async move {
            let to = renaming.await?;
            let stays = fg_properties::is_program(&to);
            if is_program
                && stays
                && let Err(why) = fg_properties::copy_layers(CURRENT_USER, &from, &to)
            {
                // The name is what was asked for, and that is done.
                glint_core::crash::note(format_args!(
                    "a program's compatibility settings weren't taken along: {why}"
                ));
            }
            Ok(to)
        })
    }

    /// Reads the folders again that show them, and the icons of those among them: Windows says nothing of a changed
    /// attribute.
    fn changed(&self, paths: &[PathBuf], cx: &mut App) {
        file_types::folder_icons_changed();
        let folders: BTreeSet<String> = paths.iter().filter_map(|path| path.parent().map(into_text)).collect();
        explorer::explorer(cx).update(cx, |explorer, cx| {
            for folder in folders {
                explorer.reload_folder(&folder, cx);
            }
            for drive in paths.iter().filter(|path| path.parent().is_none()) {
                explorer.reload_folder(&into_text(drive), cx);
                explorer.refresh_drives(cx).detach();
            }
        });
    }

    fn windows_dialog(&self, path: &Path, window: &mut Window, cx: &mut App) {
        menus::show_properties(path, window, cx);
    }

    fn reveal(&self, path: &Path, cx: &mut App) {
        let Some(folder) = path.parent() else { return };
        let target = LaunchTarget {
            path: Location::from_path(folder),
            select: Some(path.to_path_buf()),
        };
        explorer::explorer(cx).update(cx, |explorer, cx| {
            explorer.open_requested(&[target], cx);
        });
        crate::background::reveal();
    }

    fn set_label(&self, root: &Path, label: &str, cx: &mut App) -> Task<io::Result<()>> {
        let (root, label) = (root.to_path_buf(), label.to_owned());
        cx.background_spawn(async move { fg_properties::set_label(&root, &label) })
    }

    fn format(&self, letter: char, window: &mut Window, cx: &mut App) -> Task<()> {
        format_window(letter, window, cx)
    }

    fn open_stream(&self, path: &Path, name: &OsStr, cx: &mut App) {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":");
        stream.push(name);
        // Only Windows' editor is sure to take a path like that.
        let opening = cx.background_spawn(async move { fg_actions::notepad(&[PathBuf::from(stream)]) });
        cx.spawn(async move |_| {
            if let Err(error) = opening.await {
                glint_core::crash::note(format_args!("couldn't open a data stream: {error}"));
            }
        })
        .detach();
    }

    fn show_certificate(&self, path: &Path, place: SignedIn, window: &mut Window, _: &mut App) {
        let owner = core_bridge::hwnd_of(window).map_or(0, glint_win::window::Hwnd::raw);
        let path = path.to_path_buf();
        // As in `format`.
        let shown = std::thread::Builder::new().name("certificate".into()).spawn(move || {
            if let Err(error) = fg_properties::show_certificate(owner, &path, place) {
                glint_core::crash::note(format_args!("couldn't show a certificate: {error}"));
            }
        });
        if let Err(error) = shown {
            glint_core::crash::note(format_args!("couldn't show a certificate: {error}"));
        }
    }

    fn pick_account(&self, window: &mut Window, cx: &mut App) -> Task<io::Result<Option<Sid>>> {
        let owner = core_bridge::hwnd_of(window).map_or(0, glint_win::window::Hwnd::raw);
        let (picked, waits) = async_channel::bounded(1);
        // As in `format`.
        let shown = std::thread::Builder::new().name("accounts".into()).spawn(move || {
            picked.try_send(fg_properties::pick_account(owner)).ok();
        });
        if let Err(error) = shown {
            return Task::ready(Err(error));
        }
        cx.background_spawn(async move { waits.recv().await.unwrap_or(Ok(None)) })
    }

    fn set_owner(&self, path: &Path, owner: &Sid, window: &mut Window, cx: &mut App) -> Task<io::Result<()>> {
        let (path, owner) = (path.to_path_buf(), owner.clone());
        asks_for_administrator("owner", window, cx, move |over| {
            fg_properties::change_owner(over, &path, &owner)
        })
    }

    fn pick_folder(&self, window: &mut Window, cx: &mut App) -> Task<Option<PathBuf>> {
        let options = Options::new()
            .title(t!("Add a folder to the library"))
            .owner(core_bridge::hwnd_of(window));
        let picked = pickers::open_folder(options);
        window.spawn(cx, async move |cx| pickers::chosen(picked, cx).await.map(PathBuf::from))
    }

    fn compatibility(&self, program: &Path, cx: &mut App) -> Task<io::Result<Compatibility>> {
        let program = program.to_path_buf();
        cx.background_spawn(async move { fg_properties::compatibility(CURRENT_USER, &program) })
    }

    fn set_layers(&self, program: &Path, layers: &Layers, cx: &mut App) -> Task<io::Result<()>> {
        let (program, layers) = (program.to_path_buf(), layers.clone());
        cx.background_spawn(async move { fg_properties::set_layers(CURRENT_USER, &program, &layers) })
    }

    fn set_layers_for_everyone(
        &self,
        program: &Path,
        before: &Layers,
        layers: &Layers,
        window: &mut Window,
        cx: &mut App,
    ) -> Task<io::Result<()>> {
        let (program, before, layers) = (program.to_path_buf(), before.clone(), layers.clone());
        asks_for_administrator("compatibility", window, cx, move |over| {
            fg_properties::set_layers_for_everyone(over, &program, &before, &layers)
        })
    }

    fn troubleshoot(&self, program: &Path, _: &mut App) {
        let mut quoted = OsString::from("\"");
        quoted.push(program);
        quoted.push("\"");
        // Windows may ask for an administrator first.
        let started = std::thread::Builder::new()
            .name("troubleshooter".into())
            .spawn(move || {
                let Some(troubleshooter) = fg_properties::troubleshooter() else {
                    return;
                };
                if let Err(error) = glint_win::shell::open::program(&troubleshooter, &quoted, None) {
                    glint_core::crash::note(format_args!("couldn't start the troubleshooter: {error}"));
                }
            });
        if let Err(error) = started {
            glint_core::crash::note(format_args!("couldn't start the troubleshooter: {error}"));
        }
    }

    fn clean_up(&self, cx: &mut App) {
        crate::drives::clean_up(cx);
    }
}

/// Does what Windows may ask for an administrator for, over `window`, on a thread of its own called `name`: that takes as
/// long as the user does to answer.
fn asks_for_administrator(
    name: &str,
    window: &mut Window,
    cx: &App,
    what: impl FnOnce(isize) -> io::Result<()> + Send + 'static,
) -> Task<io::Result<()>> {
    let over = core_bridge::hwnd_of(window).map_or(0, glint_win::window::Hwnd::raw);
    let (done, waits) = async_channel::bounded(1);
    // As in `format`.
    let started = std::thread::Builder::new().name(name.into()).spawn(move || {
        done.try_send(what(over)).ok();
    });
    if let Err(error) = started {
        return Task::ready(Err(error));
    }
    cx.background_spawn(async move {
        let gone = || Err(io::Error::other("the thread that asks for an administrator is gone"));
        waits.recv().await.unwrap_or_else(|_| gone())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_is_all_on_the_screen() {
        let area = Bounds::new(point(px(100.), px(0.)), size(px(1000.), px(700.)));
        let place = |x: f32, y: f32| placed(point(px(x), px(y)), SIZE, area).origin;
        assert_eq!(place(150., 50.), point(px(150.), px(50.)));
        assert_eq!(place(900., 650.), point(px(300.), px(200.)));
        assert_eq!(place(0., -20.), point(px(100.), px(0.)));
    }

    #[test]
    fn what_is_no_file_goes_to_windows() {
        for known in [
            r"C:\x\a.txt",
            r"C:\",
            r"\\nas\music\a.mp3",
            r"\\?\C:\x",
            r"C:\x\a.zip",
            r"C:\u\Music.library-ms",
        ] {
            assert!(is_known(Path::new(known)), "{known}");
        }
        for other in [
            r"\\nas",
            r"\\nas\",
            "::{645FF040-5081-101B-9F08-00AA002F954E}",
            "shell:Libraries",
            r"shell:Devices\Pixel 8\Storage\DCIM\photo.jpg",
            r"C:\x\a.zip\in\b.txt",
            "a.txt",
        ] {
            assert!(!is_known(Path::new(other)), "{other}");
        }
    }
}
