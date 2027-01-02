//! Tests of the dialog that gives a folder an icon of its own, over scratch folders.

use super::*;
use crate::testing::{self, Host, Scratch, by_id, click, has, has_id, press, settle};
use glint_core::thumbs::folder_icon::Place;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::cell::RefCell;
use std::fs;
use std::rc::Rc;

/// The folders that were to get an icon from a file.
type FromFiles = Rc<RefCell<Vec<PathBuf>>>;

/// A window with the dialog for a new folder in `scratch`, which was looked at. Beside it are the folder, and those that were
/// to get an icon from a file.
fn opened(cx: &mut TestAppContext, scratch: &Scratch) -> (VisualTestContext, PathBuf, FromFiles) {
    cx.update(testing::init);
    cx.executor().allow_parking();
    let folder = scratch.join("Trip");
    fs::create_dir(&folder).expect("the folder is made");
    let (mut visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| Host));
    let asked = FromFiles::default();
    again(&mut visual, &folder, &asked);
    (visual, folder, asked)
}

/// Opens the dialog for `folder`, and waits until that was looked at.
fn again(cx: &mut VisualTestContext, folder: &Path, asked: &FromFiles) {
    let (folder, asked) = (folder.to_path_buf(), asked.clone());
    cx.update(|window, cx| {
        open(folder, window, cx, move |folder, _, _| {
            asked.borrow_mut().push(folder.to_owned());
        });
    });
    settle(cx, "the folder was looked at", |cx| {
        has_id(cx, "folder-icon-file") && is_offered(cx, "folder-icon-file")
    });
}

/// Whether the button `id` can be pressed.
fn is_offered(cx: &mut VisualTestContext, id: &'static str) -> bool {
    by_id(cx, id).disabled() != Some(true)
}

/// Waits until the dialog is gone, which it is once the folder looks another way.
fn is_done(cx: &mut VisualTestContext) {
    settle(cx, "the dialog closes", |cx| !has_id(cx, "folder-icon-save"));
    testing::settle_notifications(cx);
}

fn drawn(folder: &Path) -> Option<Drawn> {
    folder_icon::of(folder).and_then(|folder| folder.drawn())
}

/// What is in the folder, but for the `desktop.ini`.
fn icons_in(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).expect("the folder is there");
    let names = entries.map(|entry| entry.expect("an item").file_name().into_string().expect("a text"));
    names.filter(|name| name != "desktop.ini").collect()
}

#[gpui_kit::test]
fn a_folder_gets_the_color_and_the_sign_that_were_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let scratch = Scratch::new("folder-icon-drawn");
    let (mut cx, folder, asked) = opened(cx, &scratch);
    // One is offered from the start, and there is nothing to remove.
    assert!(is_offered(&mut cx, "folder-icon-save") && !is_offered(&mut cx, "folder-icon-remove"));
    click(&mut cx, ("folder-icon-ground", 3_usize));
    click(&mut cx, "folder-icon-sign-music");
    click(&mut cx, "folder-icon-save");
    is_done(&mut cx);
    let green = |sign: Option<&str>| Drawn {
        color: PALETTE[3],
        sign: sign.map(str::to_owned),
    };
    assert_eq!(drawn(&folder), Some(green(Some("music"))));
    assert_eq!(icons_in(&folder), [green(Some("music")).file_name()]);
    // The next time it begins with that, and to save it again would change nothing.
    again(&mut cx, &folder, &asked);
    assert_eq!(by_id(&mut cx, "folder-icon-sign-music").checked(), Some(true));
    assert!(!is_offered(&mut cx, "folder-icon-save"));
    // Somebody who copied only what can be seen can have it again.
    press(&mut cx, "escape");
    is_done(&mut cx);
    fs::remove_file(folder.join(green(Some("music")).file_name())).expect("it was there");
    again(&mut cx, &folder, &asked);
    assert!(is_offered(&mut cx, "folder-icon-save"));
    // Enter does what the button does. The file of the last one goes with it.
    click(&mut cx, "folder-icon-no-sign");
    press(&mut cx, "enter");
    is_done(&mut cx);
    assert_eq!(drawn(&folder), Some(green(None)));
    assert_eq!(icons_in(&folder), [green(None).file_name()]);
    // And it is a folder like every other one again.
    again(&mut cx, &folder, &asked);
    click(&mut cx, "folder-icon-remove");
    is_done(&mut cx);
    assert_eq!(folder_icon::of(&folder), Some(Folder { icon: None }));
    assert_eq!(icons_in(&folder), Vec::<String>::new());
}

#[gpui_kit::test]
fn an_icon_of_a_file_is_asked_for_elsewhere_and_removed_here(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let scratch = Scratch::new("folder-icon-file");
    let (mut cx, folder, asked) = opened(cx, &scratch);
    click(&mut cx, "folder-icon-file");
    is_done(&mut cx);
    assert_eq!(*asked.borrow(), std::slice::from_ref(&folder));
    assert_eq!(folder_icon::of(&folder), Some(Folder { icon: None }));
    let icon = Place {
        file: "own, blue.ico".into(),
        index: 0,
    };
    folder_icon::give(&folder, Some(&icon)).expect("the folder gets it");
    // Escape leaves everything as it is.
    again(&mut cx, &folder, &asked);
    assert!(is_offered(&mut cx, "folder-icon-remove"));
    press(&mut cx, "escape");
    is_done(&mut cx);
    assert_eq!(folder_icon::of(&folder), Some(Folder { icon: Some(icon) }));
    again(&mut cx, &folder, &asked);
    click(&mut cx, "folder-icon-remove");
    is_done(&mut cx);
    assert_eq!(folder_icon::of(&folder), Some(Folder { icon: None }));
}

#[gpui_kit::test]
fn a_folder_that_is_gone_keeps_the_dialog_open_and_says_why(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let scratch = Scratch::new("folder-icon-gone");
    let (mut cx, folder, _) = opened(cx, &scratch);
    fs::remove_dir(&folder).expect("it was empty");
    click(&mut cx, "folder-icon-save");
    settle(&mut cx, "it is said", |cx| {
        cx.update(|window, cx| window.notifications(cx).len()) == 1
    });
    assert!(is_offered(&mut cx, "folder-icon-save"), "it can be tried again");
    assert!(!folder.exists());
}

#[gpui_kit::test]
fn a_folder_that_windows_names_itself_keeps_its_icon(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    cx.executor().allow_parking();
    let scratch = Scratch::new("folder-icon-windows");
    let folder = scratch.join("Music");
    fs::create_dir(&folder).expect("the folder is made");
    let ini = "[.ShellClassInfo]\r\nLocalizedResourceName=@%SystemRoot%\\system32\\windows.storage.dll,-21790\r\n";
    fs::write(folder.join("desktop.ini"), ini).expect("the file is written");
    let (mut cx, _) = testing::open_window(cx, |_, cx| cx.new(|_| Host));
    cx.update(|window, cx| open(folder, window, cx, |_, _, _| {}));
    settle(&mut cx, "it is said", |cx| {
        has(cx, "This folder can't have an icon of its own.")
    });
    for button in ["folder-icon-save", "folder-icon-file", "folder-icon-remove"] {
        assert!(!is_offered(&mut cx, button), "{button}");
    }
}
