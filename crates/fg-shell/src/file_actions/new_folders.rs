//! The dialog that makes many folders at once: one for each line, with those that a line has in it.

use super::{failed, said};
use glint_core::batch_rename::validate_filename;
use glint_explorer::explorer::{self, Explorer, PlaceForNew};
use glint_kit::kit::prelude::*;
use glint_kit::kit::{Textarea, TextareaState};
use glint_kit::{t, theme};
use glint_model::format::plural_sentence;
use glint_views::dialogs::{self, cancel_button, last_line, main_action};
use std::collections::HashSet;
use std::path::PathBuf;

/// How many lines the box has room for before it scrolls.
const LINES: usize = 12;

/// Why a line makes no folder.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Wrong {
    /// It leads out of the folder shown.
    Outside,
    /// Windows takes no such name, for this reason.
    Name(String),
}

/// The folders that `list` has a line for, and those they are in, each once and after the one it is in. A line is a name,
/// or a path below the folder shown.
///
/// # Errors
///
/// The first line that is wrong, counted from 1.
fn read(list: &str) -> Result<Vec<PathBuf>, (usize, Wrong)> {
    let mut folders = Vec::new();
    let mut known = HashSet::new();
    for (at, line) in list.lines().enumerate() {
        let line = line.trim().replace('/', "\\");
        if line.is_empty() {
            continue;
        }
        let wrong = |why| (at + 1, why);
        // One at the end changes nothing.
        let line = line.strip_suffix('\\').unwrap_or(&line);
        let on_a_drive = line.chars().nth(1) == Some(':');
        let mut path = PathBuf::new();
        let mut low = String::new();
        for name in line.split('\\').map(str::trim) {
            if on_a_drive || matches!(name, "" | "." | "..") {
                return Err(wrong(Wrong::Outside));
            }
            validate_filename(name).map_err(|error| wrong(Wrong::Name(error.to_string())))?;
            path.push(name);
            // Windows makes no difference between small letters and capitals.
            low.push('\\');
            low.push_str(&name.to_lowercase());
            if known.insert(low.clone()) {
                folders.push(path.clone());
            }
        }
    }
    Ok(folders)
}

struct NewFolders {
    /// Another tab can come to the front while the dialog is open.
    place: PlaceForNew,
    list: Entity<TextareaState>,
    _typed: Subscription,
}

pub(super) fn open(window: &mut Window, cx: &mut App) {
    let Some(place) = explorer::explorer(cx).update(cx, Explorer::place_for_new) else {
        return;
    };
    let view = cx.new(|cx| {
        let list = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(6, LINES)
                .placeholder(t!("2026\\January"))
        });
        let typed = cx.subscribe(&list, |_, _, _: &InputEvent, cx| cx.notify());
        NewFolders {
            place,
            list,
            _typed: typed,
        }
    });
    dialogs::show(window, cx, t!("New folders from a list"), px(460.), view.clone());
    let list = view.read(cx).list.clone();
    list.update(cx, |list, cx| list.focus(window, cx));
}

impl NewFolders {
    /// What [`read`] makes of the text in the box.
    ///
    /// # Errors
    ///
    /// As [`read`].
    fn read(&self, cx: &App) -> Result<Vec<PathBuf>, (usize, Wrong)> {
        read(&self.list.read(cx).value())
    }

    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(folders) = self.read(cx) else { return };
        if folders.is_empty() {
            return;
        }
        window.close_dialog(cx);
        let place = self.place.clone();
        let making = explorer::explorer(cx).update(cx, |e, cx| e.new_folders(place, &folders, cx));
        window
            .spawn(cx, async move |cx| {
                let made = making.await;
                cx.update(|window, cx| match made {
                    Ok(made) if made < folders.len() => {
                        let there = plural_sentence(
                            folders.len() - made,
                            "{n} folder was there already",
                            "{n} folders were there already",
                            &[],
                        );
                        said(there.into(), window, cx);
                    }
                    Ok(_) => {}
                    Err(reason) => failed(&t!("New folders from a list"), reason, window, cx),
                })
                .ok();
            })
            .detach();
    }
}

impl Render for NewFolders {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let folders = self.read(cx);
        let can = folders.as_ref().is_ok_and(|folders| !folders.is_empty());
        main_action(cx, can, Self::make);
        let wrong = folders.is_err();
        let hint: SharedString = match folders {
            Err((line, Wrong::Outside)) => {
                t!(
                    "Line {line}: only folders below the one shown can be made",
                    line = line.to_string()
                )
            }
            Err((line, Wrong::Name(reason))) => {
                t!("Line {line}: {reason}", line = line.to_string(), reason = reason)
            }
            Ok(folders) if folders.is_empty() => {
                t!("One folder for each line. A \\ makes a folder in a folder.")
            }
            Ok(folders) => plural_sentence(folders.len(), "Makes {n} folder", "Makes {n} folders", &[]).into(),
        };
        col()
            .id("fg-new-folders")
            .role(Role::Group)
            .aria_label(t!("New folders from a list"))
            .test_support()
            .gap(px(12.))
            .text_size(theme::size::SM)
            .text_start()
            .child(Textarea::new(&self.list).aria_label(t!("Names of the folders")))
            .child(
                div()
                    .id("fg-new-folders-says")
                    .role(Role::Status)
                    .aria_label(hint.clone())
                    .test_support()
                    .text_size(theme::size::XS)
                    .text_color(if wrong { t.destructive } else { t.muted_foreground })
                    .child(hint),
            )
            .child(last_line([
                cancel_button("fg-new-folders-cancel"),
                Button::new("fg-new-folders-make")
                    .primary()
                    .label(t!("Create"))
                    .disabled(!can)
                    .on_click(cx.listener(|this, _, window, cx| this.make(window, cx))),
            ]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(list: &str) -> Vec<String> {
        let read = read(list).unwrap();
        read.iter().map(|path| path.to_str().unwrap().to_owned()).collect()
    }

    #[test]
    fn each_line_is_a_folder_and_those_it_is_in() {
        assert_eq!(paths("a\r\n\r\n  b c  \n"), ["a", "b c"]);
        assert_eq!(
            paths("2026\\January\n2026/February\\\n2026"),
            ["2026", "2026\\January", "2026\\February"]
        );
        // Windows takes these for one.
        assert_eq!(paths("Photos\nphotos\nPHOTOS\\x"), ["Photos", "PHOTOS\\x"]);
        assert_eq!(paths("a \\ b"), ["a", "a\\b"]);
        assert_eq!(paths("\n  \n"), [] as [String; 0]);
    }

    #[test]
    fn a_line_that_leads_elsewhere_or_is_no_name_is_told_with_its_number() {
        for outside in [
            "..",
            "a\\..\\..\\b",
            "\\a",
            "\\\\nas\\share",
            "C:\\a",
            "c:a",
            "a\\\\b",
            ".",
        ] {
            assert_eq!(
                read(&format!("ok\n\n{outside}\n")),
                Err((3, Wrong::Outside)),
                "{outside}"
            );
        }
        for name in ["what?", "a\\nul", "con.txt", "dot.", "ab:c", "a\tb"] {
            assert!(matches!(read(name), Err((1, Wrong::Name(_)))), "{name}");
        }
    }
}
