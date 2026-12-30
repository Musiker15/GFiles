//! The index that a portable copy makes for itself: when it is started and ended, and what is said when that fails.

use super::*;
use crate::own_index;
use fg_views::choices;
use glint_core::index::own::{Error, Wanted};

const OFF: Wanted = Wanted { on: false, keep: false };
const ON: Wanted = Wanted { on: true, keep: false };
const KEPT: Wanted = Wanted { on: true, keep: true };

type Asked = Arc<Mutex<Vec<Wanted>>>;

/// Follows the settings with an index that takes until `held` lets it, and that can't be kept.
fn follow(visual: &VisualTestContext, held: Option<async_channel::Receiver<()>>) -> Asked {
    let asked = Asked::default();
    let hears = asked.clone();
    TestAppContext::update(visual, |cx| {
        own_index::follow_with(cx, move |wanted| {
            hears.lock().unwrap().push(wanted);
            let held = held.clone();
            async move {
                if let Some(held) = held {
                    held.recv().await.ok();
                }
                if wanted.keep { Err(Error::Busy) } else { Ok(()) }
            }
        });
    });
    visual.run_until_parked();
    asked
}

fn choose(visual: &VisualTestContext, wanted: Wanted) {
    TestAppContext::update(visual, |cx| {
        choices::change(cx, |choices| {
            choices.own_index = wanted.on;
            choices.own_index_kept = wanted.keep;
        });
    });
    visual.run_until_parked();
}

#[gpui_kit::test]
fn the_index_runs_while_the_settings_want_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let asked = follow(&visual, None);
    assert!(asked.lock().unwrap().is_empty(), "nobody wants it yet");
    // Another setting has nothing to do with it.
    TestAppContext::update(&visual, |cx| {
        choices::change(cx, |choices| choices.shelf = !choices.shelf)
    });
    visual.run_until_parked();
    assert!(asked.lock().unwrap().is_empty());
    choose(&visual, ON);
    assert_eq!(testing::notices(&mut visual), 0);
    choose(&visual, KEPT);
    assert_eq!(testing::notices(&mut visual), 1, "what went wrong is said");
    choose(&visual, OFF);
    assert_eq!(*asked.lock().unwrap(), [ON, KEPT, OFF]);
}

#[gpui_kit::test]
fn an_index_wanted_before_is_started_with_the_app(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let visual = open(cx, &disk(), "C:\\x");
    choose(&visual, ON);
    assert_eq!(*follow(&visual, None).lock().unwrap(), [ON]);
}

#[gpui_kit::test]
fn of_several_changes_only_the_last_is_made(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let visual = open(cx, &disk(), "C:\\x");
    let (release, held) = async_channel::unbounded();
    let asked = follow(&visual, Some(held));
    choose(&visual, ON);
    choose(&visual, OFF);
    choose(&visual, ON);
    choose(&visual, OFF);
    assert_eq!(*asked.lock().unwrap(), [ON], "one at a time");
    for _ in 0..4 {
        release.try_send(()).unwrap();
    }
    visual.run_until_parked();
    assert_eq!(*asked.lock().unwrap(), [ON, OFF]);
}
