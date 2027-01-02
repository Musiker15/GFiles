//! The index that a portable copy makes for itself: when it is started and ended, and what is said when that fails.

use super::*;
use crate::own_index;
use fg_views::choices;
use glint_core::index::own::{Error, Wanted};
use glint_views::components::status_bar::index::{self, Index, IndexModel, IndexState, Source, Volume, VolumeState};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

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
    assert_eq!(*asked.lock().unwrap(), [OFF], "what an earlier run left goes");
    // Another setting has nothing to do with it.
    TestAppContext::update(&visual, |cx| {
        choices::change(cx, |choices| choices.shelf = !choices.shelf);
    });
    visual.run_until_parked();
    assert_eq!(asked.lock().unwrap().len(), 1);
    choose(&visual, ON);
    assert_eq!(testing::notices(&mut visual), 0);
    choose(&visual, KEPT);
    assert_eq!(testing::notices(&mut visual), 1, "what went wrong is said");
    choose(&visual, OFF);
    assert_eq!(*asked.lock().unwrap(), [OFF, ON, KEPT, OFF]);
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
    assert_eq!(*asked.lock().unwrap(), [OFF], "one at a time");
    for _ in 0..4 {
        release.try_send(()).unwrap();
    }
    visual.run_until_parked();
    assert_eq!(*asked.lock().unwrap(), [OFF, ON]);
}

/// The service of an installed copy is started or removed while this one runs.
#[gpui_kit::test]
fn the_index_makes_way_for_the_service_and_takes_over_from_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let is_there = Arc::new(AtomicBool::new(false));
    let answers = |visual: &mut VisualTestContext, service: bool| {
        is_there.store(service, Ordering::SeqCst);
        let model = TestAppContext::update(visual, index::shared_model);
        TestAppContext::update(visual, |cx| model.update(cx, IndexModel::refresh));
        testing::settle(visual, "the answer", |cx| {
            let own = model.read_with(cx, |model, _| model.info().map(|index| index.own));
            own == Some(!service)
        });
        visual.run_until_parked();
    };
    TestAppContext::update(&visual, |cx| {
        let service = is_there.clone();
        let status = move || -> index::Fut {
            let index = Index {
                state: IndexState::On,
                version: None,
                volumes: Vec::new(),
                error: None,
                own: !service.load(Ordering::SeqCst),
            };
            Box::pin(async move { Ok(index) })
        };
        let source = Source {
            enable: Arc::new(status.clone()),
            status: Arc::new(status),
        };
        index::init_with(cx, source);
    });
    choose(&visual, ON);
    let asked = follow(&visual, None);
    answers(&mut visual, false);
    assert_eq!(*asked.lock().unwrap(), [ON]);
    answers(&mut visual, true);
    assert_eq!(*asked.lock().unwrap(), [ON, ON]);
    answers(&mut visual, true);
    assert_eq!(asked.lock().unwrap().len(), 2, "nothing has changed");
    answers(&mut visual, false);
    assert_eq!(asked.lock().unwrap().len(), 3);
    choose(&visual, OFF);
    answers(&mut visual, true);
    assert_eq!(asked.lock().unwrap().len(), 4, "nobody wants it any more");
}

/// Bug: with instant search on, no folder showed its subfolders' sizes until someone had searched for the first time.
#[gpui_kit::test]
fn folders_show_their_sizes_without_a_search_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = disk();
    fake.set_indexed("C:\\x");
    let mut visual = open(cx, &fake, "C:\\x");
    let asked = Arc::new(AtomicUsize::new(0));
    TestAppContext::update(&visual, |cx| {
        let count = asked.clone();
        let status = move || -> index::Fut {
            count.fetch_add(1, Ordering::SeqCst);
            let index = Index {
                state: IndexState::On,
                version: Some(env!("CARGO_PKG_VERSION").into()),
                volumes: vec![Volume {
                    drive: "C:".into(),
                    state: VolumeState::Ready,
                    progress: 0,
                    progress_total: 0,
                }],
                error: None,
                own: false,
            };
            Box::pin(async move { Ok(index) })
        };
        index::init_with(
            cx,
            Source {
                enable: Arc::new(status.clone()),
                status: Arc::new(status),
            },
        );
    });
    follow(&visual, None);
    TestAppContext::update(&visual, |cx| index::shared_model(cx).update(cx, IndexModel::refresh));
    testing::settle(&mut visual, "the folder's sizes", |_| !fake.size_calls().is_empty());
    let shown = TestAppContext::update(&visual, |cx| {
        explorer::explorer(cx)
            .read(cx)
            .size_run(&Location::parse("C:\\x"))
            .is_some()
    });
    assert!(shown);
}
