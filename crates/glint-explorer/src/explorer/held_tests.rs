//! Tests of `held.rs`: items that a program has open are asked about before anything is done with them.

use super::actions_tests::{Harness, harness};
use super::fake::*;
use super::*;
use crate::testing;
use glint_core::held::Going;
use gpui_kit::{Task, TestAppContext};
use std::path::{Path, PathBuf};

const A: &str = "C:\\a";
const ONE: &str = "C:\\a\\one.txt";
const PIC: &str = "C:\\a\\pic.jpg";

/// The question about items that a program has open that was asked since the last look, if one was.
fn asked(h: &Harness) -> Option<HeldAsk> {
    let held = |event: ExplorerEvent| match event {
        ExplorerEvent::Ask(Ask::Held(ask)) => Some(ask),
        _ => None,
    };
    // Taken, as an answer that is still in the log keeps the asker waiting.
    std::mem::take(&mut *h.events.borrow_mut())
        .into_iter()
        .filter_map(held)
        .last()
}

/// Answers the question that is asked now.
fn answer(h: &Harness, cx: &mut TestAppContext, what: OnHeld) {
    asked(h).expect("a question").answer.say(what);
    cx.run_until_parked();
}

fn delete(h: &Harness, cx: &mut TestAppContext, paths: &[&str]) -> Task<()> {
    let paths = paths.iter().map(PathBuf::from).collect();
    h.run(cx, |e, cx| e.delete_paths(paths, Deleting::ToRecycleBin, None, cx))
}

#[gpui_kit::test]
fn a_delete_goes_on_once_the_program_has_let_go(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, A));
    h.disk.open_in(ONE, "Word");
    let deleting = delete(&h, cx, &[ONE]);
    let ask = asked(&h).expect("a question");
    assert_eq!(ask.held.items, [PathBuf::from(ONE)]);
    assert_eq!(ask.held.by[0].name, "Word");
    assert!(!ask.others, "it is the only one");
    assert!(h.disk.ops().is_empty(), "nothing is done before the answer");

    ask.answer.say(OnHeld::Again);
    cx.run_until_parked();
    assert!(h.disk.exists(ONE), "Word still has it open");
    h.disk.closed_in(ONE);
    answer(&h, cx, OnHeld::Again);
    cx.foreground_executor().block_test(deleting);
    assert!(!h.disk.exists(ONE));
    assert_eq!(h.disk.looked_at()[0], (vec![PathBuf::from(ONE)], Going::Deleted));
}

#[gpui_kit::test]
fn what_is_skipped_stays_and_the_rest_goes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, A));
    h.disk.open_in(ONE, "Word");
    let deleting = delete(&h, cx, &[ONE, PIC]);
    let ask = asked(&h).expect("a question");
    assert!(ask.others);
    ask.answer.say(OnHeld::Skip);
    cx.foreground_executor().block_test(deleting);
    assert!(h.disk.exists(ONE) && !h.disk.exists(PIC));

    // With nothing else to do, nothing is done.
    let before = h.disk.ops().len();
    let deleting = delete(&h, cx, &[ONE]);
    answer(&h, cx, OnHeld::Skip);
    cx.foreground_executor().block_test(deleting);
    assert_eq!(h.disk.ops().len(), before);
}

#[gpui_kit::test]
fn without_an_answer_everything_stays(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, A));
    h.disk.open_in(ONE, "Word");
    let deleting = delete(&h, cx, &[ONE, PIC]);
    drop(asked(&h).expect("a question"));
    cx.foreground_executor().block_test(deleting);
    assert!(h.disk.exists(ONE) && h.disk.exists(PIC));
    let said_wrong = |event: &ExplorerEvent| matches!(event, ExplorerEvent::Operation(OpNotice::Failed { .. }));
    assert!(!h.events().iter().any(said_wrong), "that is no failure");
}

#[gpui_kit::test]
fn a_move_and_a_rename_ask_as_well_and_a_copy_doesnt(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, A));
    h.disk.open_in(ONE, "Word");
    let to = |action| {
        let paths = vec![PathBuf::from(ONE)];
        move |_: &mut Explorer, cx: &mut gpui_kit::Context<Explorer>| {
            Explorer::drop_files(paths, Path::new("C:\\b"), action, cx)
        }
    };
    h.task(cx, to(DropAction::Copy));
    assert!(asked(&h).is_none() && h.disk.exists("C:\\b\\one.txt"));

    let moving = h.run(cx, to(DropAction::Move));
    drop(asked(&h).expect("a question about the move"));
    cx.foreground_executor().block_test(moving);
    assert!(h.disk.exists(ONE));

    let renaming = h.run(cx, |e, cx| e.rename_path(Path::new(ONE), "two.txt", cx));
    cx.run_until_parked();
    let ask = asked(&h).expect("a question about the new name");
    assert!(!ask.others);
    h.disk.closed_in(ONE);
    ask.answer.say(OnHeld::Again);
    drop(ask);
    let renamed = cx.foreground_executor().block_test(renaming);
    assert_eq!(renamed, Ok(PathBuf::from("C:\\a\\two.txt")));
    assert_eq!(h.disk.looked_at().last().map(|(_, going)| *going), Some(Going::Moved));
}

/// To another drive a move copies and deletes, which a program that runs is in the way of as well.
#[gpui_kit::test]
fn a_move_to_another_drive_deletes_what_it_leaves(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, A));
    let going = |to: &str| {
        let sources = vec![PathBuf::from(ONE), PathBuf::from(PIC)];
        super::held::leaving(&FileOp::Move {
            sources,
            dest: to.into(),
        })
        .map(|(_, going)| going)
    };
    assert_eq!(going("c:\\b"), Some(Going::Moved));
    assert_eq!(going("D:\\b"), Some(Going::Deleted));
    assert_eq!(going("\\\\nas\\b"), Some(Going::Deleted));
}

#[gpui_kit::test]
fn a_new_name_in_the_list_asks_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, A));
    h.disk.open_in(ONE, "Word");
    h.run(cx, |e, cx| e.begin_rename(Some(Path::new(ONE)), cx));
    let renaming = h.run(cx, |e, cx| e.commit_rename("two.txt", cx));
    cx.run_until_parked();
    drop(asked(&h).expect("a question about the new name"));
    cx.foreground_executor().block_test(renaming);
    assert!(h.disk.exists(ONE), "nobody closed it");
}
