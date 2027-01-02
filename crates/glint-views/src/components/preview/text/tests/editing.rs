//! Changing a text in its preview: what is saved, and what is asked before something is lost.

use super::*;
use crate::components::preview::tests::{Env, setup};
use crate::components::preview::text::unsaved;
use crate::platform::file_dialog;
use crate::platform::file_dialog::testing::{FakeDialog, asked_with};
use crate::testing::Scratch;
use glint_model::file_dialog::Wants;
use glint_model::paths::into_text;
use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// What the file holds, and what is read of it.
const TEXT: &str = "one\r\ntwo\r\n";

fn turned_on(cx: &mut App) {
    state::update(cx, |s| s.texts.edited = true);
}

/// The preview of a real file named `name` with `bytes` in it, which show as [`TEXT`].
fn file_of(
    cx: &mut TestAppContext,
    name: &str,
    bytes: &[u8],
) -> (Scratch, PathBuf, Entity<TextPreview>, VisualTestContext) {
    let folder = Scratch::new("preview-edit");
    let path = folder.join(name);
    fs::write(&path, bytes).expect("the file is written");
    let (view, mut visual) = preview_file(cx, &into_text(&path), TEXT);
    visual.update(|_, cx| turned_on(cx));
    visual.run_until_parked();
    (folder, path, view, visual)
}

/// Types `text` at the start of the text that is changed.
fn type_in(visual: &mut VisualTestContext, text: &str) {
    press(visual, "ctrl-home");
    visual.simulate_input(text);
    visual.run_until_parked();
}

/// What a screen reader is told of whether the text is saved.
fn told(visual: &mut VisualTestContext) -> Option<String> {
    let told = element(visual, "text-saved")?;
    told.label().map(str::to_owned)
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).expect("the file is there")
}

#[gpui_kit::test]
fn the_edit_button_comes_with_the_setting_and_only_for_files_on_the_disk(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (view, mut visual) = preview_file(cx, "C:\\notes\\a.txt", TEXT);
    assert!(element(&mut visual, "text-edit").is_none(), "nobody asked for it");
    visual.update(|_, cx| turned_on(cx));
    visual.run_until_parked();
    let edit = element(&mut visual, "text-edit").expect("it is there now");
    assert_eq!(edit.label(), Some("Edit"));
    view.update(&mut visual, |view, _| {
        view.entry.attrs |= glint_model::entries::attr::IN_ARCHIVE;
    });
    assert!(element(&mut visual, "text-edit").is_none());
}

/// It goes with the answer, and with it what isn't saved.
#[gpui_kit::test]
fn a_text_isnt_edited_in_the_window_that_answers_a_program(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (_view, mut visual) = preview_file(cx, "C:\\notes\\a.txt", TEXT);
    visual.update(|_, cx| turned_on(cx));
    visual.run_until_parked();
    assert!(element(&mut visual, "text-edit").is_some());
    visual.update(|_, cx| {
        let dialog = Arc::new(FakeDialog::default());
        file_dialog::answer(cx, asked_with(&dialog, Wants::Open { several: false }));
        cx.refresh_windows();
    });
    visual.run_until_parked();
    assert!(element(&mut visual, "text-edit").is_none());
}

#[gpui_kit::test]
fn what_is_typed_is_saved_with_ctrl_s_and_the_rest_stays_as_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (_folder, path, view, mut visual) = file_of(cx, "a.txt", TEXT.as_bytes());
    click(&mut visual, "text-edit");
    assert!(element(&mut visual, "text-edit").is_none());
    let save = element(&mut visual, "text-save").expect("it takes its place");
    assert_eq!(save.disabled(), Some(true), "there is nothing to save");

    type_in(&mut visual, "zero ");
    assert_eq!(told(&mut visual).as_deref(), Some("Not saved yet"));
    assert_eq!(read(&path), TEXT, "nothing is saved by itself");
    press(&mut visual, "ctrl-s");
    assert_eq!(told(&mut visual).as_deref(), Some("Saved"));
    assert_eq!(read(&path), "zero one\r\ntwo\r\n", "the lines end as they did");

    // What is undone is a change too, until it is what was saved.
    press(&mut visual, "ctrl-z");
    assert_eq!(told(&mut visual).as_deref(), Some("Not saved yet"));
    press(&mut visual, "ctrl-y");
    assert_eq!(told(&mut visual), None);
    click(&mut visual, "text-stop");
    assert!(view.read_with(&visual, |view, _| view.editing.is_none()));
    assert!(element(&mut visual, "text-edit").is_some());
}

#[gpui_kit::test]
fn escape_goes_from_the_text_to_the_button_that_ends_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (_folder, _, view, mut visual) = file_of(cx, "a.txt", TEXT.as_bytes());
    click(&mut visual, "text-edit");
    press(&mut visual, "escape");
    let on_stop = view.update_in(&mut visual, |view, window, _| view.stop_button.is_focused(window));
    assert!(on_stop);
}

#[gpui_kit::test]
fn a_file_that_cant_be_saved_safely_says_why(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (_folder, path, view, mut visual) = file_of(cx, "a.txt", TEXT.as_bytes());
    let mut rights = fs::metadata(&path).expect("it is there").permissions();
    rights.set_readonly(true);
    fs::set_permissions(&path, rights).expect("it is made read-only");
    click(&mut visual, "text-edit");
    assert!(view.read_with(&visual, |view, _| view.editing.is_none()));
    assert_eq!(testing::notices(&mut visual), 1, "it says why");
}

/// The most lines that are shown aren't all of these. The rest would be gone from the file once it is saved.
#[gpui_kit::test]
fn a_file_with_more_lines_than_are_shown_isnt_edited(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (_folder, _, view, mut visual) = file_of(cx, "a.txt", "\n".repeat(128_001).as_bytes());
    click(&mut visual, "text-edit");
    assert!(view.read_with(&visual, |view, _| view.editing.is_none()));
    assert_eq!(testing::notices(&mut visual), 1, "it says why");
}

/// Another app wrote it since: nobody's work goes without a question.
#[gpui_kit::test]
fn a_file_that_another_app_changed_is_asked_about(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (_folder, path, view, mut visual) = file_of(cx, "a.txt", TEXT.as_bytes());
    click(&mut visual, "text-edit");
    type_in(&mut visual, "mine ");
    fs::write(&path, "theirs").expect("the other app writes");
    press(&mut visual, "ctrl-s");
    assert!(has(&mut visual, "Save a.txt anyway?"));
    assert_eq!(read(&path), "theirs");
    click(&mut visual, "unsaved-keep");
    assert_eq!(read(&path), "theirs");
    assert!(view.read_with(&visual, |view, _| view.is_unsaved()));

    press(&mut visual, "ctrl-s");
    click(&mut visual, "unsaved-save");
    assert_eq!(read(&path), "mine one\r\ntwo\r\n");
    assert_eq!(told(&mut visual).as_deref(), Some("Saved"));
}

#[gpui_kit::test]
fn a_letter_that_the_encoding_lacks_offers_utf_8(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (_folder, path, view, mut visual) = file_of(cx, "a.txt", b"caf\xE9 cr\xE8me br\xFBl\xE9e\r\n");
    view.update(&mut visual, |view, _| view.encoding = Some("windows-1252"));
    click(&mut visual, "text-edit");
    type_in(&mut visual, "م");
    press(&mut visual, "ctrl-s");
    assert!(has(&mut visual, "Save a.txt as UTF-8?"));
    click(&mut visual, "unsaved-save");
    assert_eq!(read(&path), "\u{FEFF}مcafé crème brûlée\r\n");
}

/// The file changes on the disk while its text is only looked at in the editor, and while something is typed there.
#[gpui_kit::test]
fn the_text_follows_the_file_until_something_is_typed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (_folder, path, view, mut visual) = file_of(cx, "a.txt", TEXT.as_bytes());
    let written = |visual: &mut VisualTestContext, text: &str| {
        fs::write(&path, text).expect("the other app writes");
        let mut entry = view.read_with(visual, |view, _| view.entry.clone());
        entry.modified += 1000;
        assert!(view.update_in(visual, |view, window, cx| view.renew(&entry, window, cx)));
        visual.run_until_parked();
    };
    click(&mut visual, "text-edit");
    written(&mut visual, "theirs");
    assert_eq!(view.read_with(&visual, TextPreview::shown_text), "theirs");
    type_in(&mut visual, "mine and ");
    written(&mut visual, "theirs again");
    assert_eq!(view.read_with(&visual, TextPreview::shown_text), "mine and theirs");
}

thread_local! {
    /// How often the main window was brought back.
    static REVEALED: Cell<usize> = const { Cell::new(0) };
}

fn revealed(_: &mut App) {
    REVEALED.set(REVEALED.get() + 1);
}

/// The pane on `a.txt`, beside `b.txt`, with "mine " typed in it.
fn typed_in_the_pane(cx: &mut TestAppContext) -> Env {
    let mut env = setup(cx);
    env.visual.update(|_, cx| {
        turned_on(cx);
        unsaved::ask_in(cx.active_window().unwrap_or_else(|| cx.windows()[0]), revealed, cx);
        fake::texts_of(cx, |bytes, _| Ok(first(TEXT, bytes)));
    });
    env.open_files("texts", &[("a.txt", TEXT.as_bytes()), ("b.txt", TEXT.as_bytes())]);
    env.select("a.txt");
    click(&mut env.visual, "text-edit");
    type_in(&mut env.visual, "mine ");
    env
}

/// Goes on to the other file, presses `answer`, and answers what is in the first one then.
fn left_with(answer: &'static str, cx: &mut TestAppContext) -> String {
    let mut env = typed_in_the_pane(cx);
    let path = PathBuf::from(env.path("a.txt"));
    env.select("b.txt");
    assert!(env.has("Save the changes to a.txt?"));
    assert_eq!(read(&path), TEXT);
    click(&mut env.visual, answer);
    assert!(!env.visual.update(|_, cx| unsaved::is_any(cx)));
    read(&path)
}

#[gpui_kit::test]
fn a_text_that_is_left_is_saved_when_the_person_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    assert_eq!(left_with("unsaved-save", cx), "mine one\r\ntwo\r\n");
}

#[gpui_kit::test]
fn a_text_that_is_left_stays_as_it_was_when_the_person_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    assert_eq!(left_with("unsaved-discard", cx), TEXT);
}

#[gpui_kit::test]
fn a_text_that_was_left_is_gone_on_with(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = typed_in_the_pane(cx);
    env.select("b.txt");
    click(&mut env.visual, "unsaved-keep");
    env.settle();
    assert_eq!(env.header().as_deref(), Some("a.txt"));
    assert_eq!(told(&mut env.visual).as_deref(), Some("Not saved yet"));

    // A question closed without an answer lets go of nothing either.
    env.select("b.txt");
    env.press("escape");
    assert!(!env.dialog_open());
    assert!(env.visual.update(|_, cx| unsaved::is_any(cx)));
    env.select("a.txt");
    assert_eq!(told(&mut env.visual).as_deref(), Some("Not saved yet"));
}

#[gpui_kit::test]
fn glint_asks_before_it_closes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = typed_in_the_pane(cx);
    let path = PathBuf::from(env.path("a.txt"));
    let closed = Rc::new(Cell::new(0));
    let ask = |env: &mut Env| {
        let closed = closed.clone();
        env.visual.update(|window, cx| {
            unsaved::ask_before(window, cx, Rc::new(move |_, _| closed.set(closed.get() + 1)));
        });
        env.visual.run_until_parked();
    };
    ask(&mut env);
    assert!(env.has("Save your changes first?"));
    click(&mut env.visual, "unsaved-cancel");
    assert_eq!((closed.get(), read(&path).as_str()), (0, TEXT));
    ask(&mut env);
    click(&mut env.visual, "unsaved-save-all");
    assert_eq!((closed.get(), read(&path).as_str()), (1, "mine one\r\ntwo\r\n"));
    ask(&mut env);
    assert_eq!(closed.get(), 2, "there is nothing to ask");
}

/// A session that ends asks nobody in Glint, so Windows has to know.
#[gpui_kit::test]
fn windows_waits_with_a_shutdown_while_a_text_is_unsaved(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = typed_in_the_pane(cx);
    let held = |env: &mut Env| {
        let why = |cx: &App| Some(cx.try_global::<unsaved::Held>()?.0.first()?.1.clone());
        env.visual.update(|_, cx| why(cx))
    };
    let because = Some("Changed in the preview and not saved: a.txt".into());
    assert_eq!(held(&mut env), because);
    // Its preview is gone, and nobody said yet what to do with it.
    env.select("b.txt");
    assert_eq!(held(&mut env), because);
    click(&mut env.visual, "unsaved-save");
    assert_eq!(held(&mut env), None);
}

/// Over it they would hide the end of the first line, where somebody types.
#[gpui_kit::test]
fn the_buttons_are_above_a_text_that_is_changed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (_folder, _, view, mut visual) = file_of(cx, "a.txt", TEXT.as_bytes());
    let top = |visual: &mut VisualTestContext| view.read_with(visual, |v, cx| v.editor.read(cx).input_bounds().top());
    assert!(top(&mut visual) <= testing::bounds_of(&mut visual, "text-toolbar").top());
    click(&mut visual, "text-edit");
    assert!(top(&mut visual) >= testing::bounds_of(&mut visual, "text-toolbar").bottom());
}

/// Lets the time go by in which the preview of a renamed file begins anew.
fn later(env: &mut Env) {
    env.visual.executor().advance_clock(Duration::from_secs(1));
    env.visual.run_until_parked();
}

#[gpui_kit::test]
fn a_text_goes_along_with_its_file_that_is_renamed_meanwhile(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = typed_in_the_pane(cx);
    let (path, other) = (PathBuf::from(env.path("a.txt")), PathBuf::from(env.path("c.txt")));
    fs::rename(&path, &other).expect("it gets another name");
    env.select("b.txt");
    assert!(!env.dialog_open(), "its preview may begin anew");
    later(&mut env);
    assert!(env.has("Save the changes to c.txt?"));
    click(&mut env.visual, "unsaved-save");
    assert_eq!(read(&other), "mine one\r\ntwo\r\n");
    assert!(!path.exists(), "no second file is made");
}

/// Nothing shows it any more, and nothing can be saved where its drive is gone.
#[gpui_kit::test]
fn a_text_whose_file_is_gone_can_be_copied(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = typed_in_the_pane(cx);
    fs::remove_file(env.path("a.txt")).expect("it goes");
    env.select("b.txt");
    later(&mut env);
    assert!(env.has("Save a.txt anyway?"));
    assert!(!testing::has_id(&mut env.visual, "unsaved-keep"));
    click(&mut env.visual, "unsaved-copy");
    let copied = env
        .visual
        .update(|_, cx| cx.read_from_clipboard())
        .and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("mine one\ntwo\n"));
    assert!(env.has("Save a.txt anyway?"), "nothing is let go of yet");
    click(&mut env.visual, "unsaved-discard");
    assert!(!env.visual.update(|_, cx| unsaved::is_any(cx)));
}

#[gpui_kit::test]
fn a_question_about_a_preview_that_is_gone_brings_the_main_window_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = typed_in_the_pane(cx);
    let before = REVEALED.get();
    env.select("b.txt");
    assert_eq!(REVEALED.get(), before + 1);
}

#[gpui_kit::test]
fn escape_on_the_question_goes_on_with_the_text(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (_folder, path, view, mut visual) = file_of(cx, "a.txt", TEXT.as_bytes());
    click(&mut visual, "text-edit");
    type_in(&mut visual, "mine ");
    click(&mut visual, "text-stop");
    assert!(has(&mut visual, "Save the changes to a.txt?"));
    press(&mut visual, "escape");
    press(&mut visual, "ctrl-s");
    assert_eq!(read(&path), "mine one\r\ntwo\r\n");
    assert!(
        view.read_with(&visual, |view, _| view.editing.is_some()),
        "nobody ended it"
    );
}

/// Ends what [`TextPreview::begin_to_save`] began: `text` is in the file.
fn has_saved(
    view: &Entity<TextPreview>,
    visual: &mut VisualTestContext,
    (file, text): (glint_core::text_edit::Edited, SharedString),
) {
    let how = glint_core::text_edit::Saving::default();
    let saving = glint_core::text_edit::save(file, text.to_string(), how);
    let saved = glint_core::host::async_runtime::block_on(saving).expect("it is saved");
    view.update_in(visual, |view, window, cx| {
        view.has_saved(Some((saved, text.as_ref().into())), how, window, cx);
    });
    visual.run_until_parked();
}

#[gpui_kit::test]
fn what_is_typed_while_it_is_saved_is_not_taken_for_saved(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (_folder, path, view, mut visual) = file_of(cx, "a.txt", TEXT.as_bytes());
    click(&mut visual, "text-edit");
    type_in(&mut visual, "mine ");
    let begun = view.update(&mut visual, TextPreview::begin_to_save).expect("it begins");
    type_in(&mut visual, "more ");
    click(&mut visual, "text-stop");
    assert!(view.read_with(&visual, |view, _| view.is_unsaved()));
    has_saved(&view, &mut visual, begun);
    assert_eq!(read(&path), "mine one\r\ntwo\r\n");
    assert!(
        has(&mut visual, "Save the changes to a.txt?"),
        "the rest is asked about"
    );
    click(&mut visual, "unsaved-save");
    assert_eq!(read(&path), "more mine one\r\ntwo\r\n");
    assert!(
        view.read_with(&visual, |view, _| view.editing.is_none()),
        "it was to end"
    );
}

/// "Save" in the question before Glint closes, while the text is being saved already.
#[gpui_kit::test]
fn saving_again_waits_for_the_first_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (_folder, path, view, mut visual) = file_of(cx, "a.txt", TEXT.as_bytes());
    click(&mut visual, "text-edit");
    type_in(&mut visual, "mine ");
    let begun = view.update(&mut visual, TextPreview::begin_to_save).expect("it begins");
    type_in(&mut visual, "more ");
    let closed = Rc::new(Cell::new(false));
    let then = closed.clone();
    visual.update(|window, cx| {
        unsaved::ask_before(window, cx, Rc::new(move |_, _| then.set(true)));
    });
    visual.run_until_parked();
    click(&mut visual, "unsaved-save-all");
    assert!(!closed.get(), "the first one isn't done");
    has_saved(&view, &mut visual, begun);
    visual.executor().advance_clock(Duration::from_secs(1));
    visual.run_until_parked();
    assert!(closed.get());
    assert_eq!(read(&path), "more mine one\r\ntwo\r\n");
}

/// It can be where nobody looks, as in the folder that a program keeps old versions in.
#[gpui_kit::test]
fn a_file_that_was_moved_is_saved_only_after_a_question(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = typed_in_the_pane(cx);
    let path = PathBuf::from(env.path("a.txt"));
    let folder = path.parent().expect("a folder").join("old versions");
    fs::create_dir_all(&folder).expect("a folder");
    let moved = folder.join("a.txt");
    fs::rename(&path, &moved).expect("it is moved");
    env.press("ctrl-s");
    assert!(env.has("Save a.txt anyway?"));
    assert_eq!(read(&moved), TEXT);
    env.press("escape");
    env.select("b.txt");
    later(&mut env);
    assert!(env.has("Save the changes to a.txt?"));
    let named = env.visual.update(|_, cx| unsaved::moved_to(cx));
    // The folder for temporary files can be known by a short name, and the file is found by its long one.
    let [named] = named.as_slice() else { panic!("{named:?}") };
    let long = |path: &str| fs::canonicalize(path).expect("it is there");
    assert_eq!(long(named), long(&into_text(&folder)), "the question names the folder");
    click(&mut env.visual, "unsaved-save");
    assert_eq!(read(&moved), "mine one\r\ntwo\r\n");
}

/// Presses `answer` in a question that stayed open while a preview of the file came and went on with the text. Answers
/// what is in the file then.
fn answered_late(answer: &'static str, cx: &mut TestAppContext) -> String {
    let mut env = typed_in_the_pane(cx);
    let path = PathBuf::from(env.path("a.txt"));
    env.select("b.txt");
    assert!(env.has("Save the changes to a.txt?"));
    env.select("a.txt");
    assert_eq!(told(&mut env.visual).as_deref(), Some("Not saved yet"));
    click(&mut env.visual, answer);
    assert!(!env.visual.update(|_, cx| unsaved::is_any(cx)));
    read(&path)
}

#[gpui_kit::test]
fn a_question_saves_the_text_wherever_it_is_now(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    assert_eq!(answered_late("unsaved-save", cx), "mine one\r\ntwo\r\n");
}

#[gpui_kit::test]
fn a_question_lets_go_of_the_text_wherever_it_is_now(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    assert_eq!(answered_late("unsaved-discard", cx), TEXT);
}

/// Somebody wants to go on, and no preview comes that could.
#[gpui_kit::test]
fn a_text_that_nothing_shows_is_asked_about_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = typed_in_the_pane(cx);
    env.select("b.txt");
    fs::remove_file(env.path("a.txt")).expect("it goes");
    click(&mut env.visual, "unsaved-keep");
    env.settle();
    assert!(env.has("Save a.txt anyway?"));
}

/// A folder can have several paths: one with short names, or one through a link.
#[test]
fn a_file_that_is_renamed_stays_in_the_folder_it_was_opened_in() {
    let root = std::env::temp_dir().join(format!("glint-text-renamed-{}", std::process::id()));
    fs::remove_dir_all(&root).ok();
    let (real, link) = (root.join("real"), root.join("link"));
    fs::create_dir_all(&real).expect("a folder");
    glint_win::files::make_junction(&link, &real).expect("a link");
    fs::write(real.join("a.txt"), TEXT).expect("a file");
    let opened = glint_core::text_edit::open(link.join("a.txt"), None);
    let (_, file) = glint_core::host::async_runtime::block_on(opened).expect("it is opened");
    fs::rename(real.join("a.txt"), real.join("b.txt")).expect("it gets another name");
    let found = unsaved::where_it_is(file.clone()).expect("it is found");
    assert_eq!(found.path(), link.join("b.txt"));
    fs::create_dir(root.join("other")).expect("a folder");
    fs::rename(real.join("b.txt"), root.join("other").join("b.txt")).expect("it is moved");
    let found = unsaved::where_it_is(file).expect("it is found");
    assert!(found.path().ends_with(r"other\b.txt"), "{found:?}");
    fs::remove_dir(&link).ok();
    fs::remove_dir_all(&root).ok();
}
