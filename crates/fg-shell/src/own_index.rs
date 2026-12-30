//! The index that a portable copy makes for itself, started and ended as the settings say (`glint_core::index::own`).

use crate::notices;
use fg_views::choices::{Chosen, choices};
use glint_core::index::own::{self, Wanted};
use glint_explorer::core_bridge;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_views::components::status_bar::index::{IndexModel, IndexState, shared_model};

/// Of a copy that has its own index: what was asked for last, and where a change is asked for.
struct Asked {
    /// Nothing yet, right after the start.
    last: Option<Wanted>,
    asks: async_channel::Sender<Wanted>,
    /// Whether the service of an installed copy answered when the index was asked last.
    service: Option<bool>,
}

impl Global for Asked {}

/// Has the index run while the settings want it, now and whenever they change. Another copy than a portable one has none.
pub(crate) fn follow(cx: &mut App) {
    if own::can_run() {
        follow_with(cx, |wanted| core_bridge::call(own::set(wanted)));
    }
}

/// [`follow`], with `set` to start and end it. That is called once at a time, and of several changes waiting only the last
/// is made.
pub(crate) fn follow_with<F>(cx: &mut App, set: impl Fn(Wanted) -> F + 'static)
where
    F: Future<Output = Result<(), own::Error>> + 'static,
{
    let (asks, heard) = async_channel::unbounded::<Wanted>();
    cx.spawn(async move |cx| {
        while let Ok(mut wanted) = heard.recv().await {
            while let Ok(later) = heard.try_recv() {
                wanted = later;
            }
            let done = set(wanted).await;
            cx.update(|cx| {
                if let Err(why) = done {
                    let what = if wanted.on {
                        t!("Couldn't read the drives")
                    } else {
                        t!("Couldn't delete the kept index")
                    };
                    notices::say(Notification::error(why.to_string()).title(what), cx);
                }
                // Every view that shows how far the index is asks it again.
                shared_model(cx).update(cx, IndexModel::refresh);
            });
        }
    })
    .detach();
    // It is asked for at the start in any case: what an earlier run couldn't delete goes then.
    cx.set_global(Asked {
        last: None,
        asks,
        service: None,
    });
    ask(cx);
    cx.observe_global::<Chosen>(ask).detach();
    let model = shared_model(cx);
    cx.observe(&model, |model, cx| {
        let Some(service) = model
            .read(cx)
            .info()
            .map(|index| index.state == IndexState::On && !index.own)
        else {
            return;
        };
        let asked = cx.global_mut::<Asked>();
        let before = asked.service.replace(service);
        // The service has come or gone, which takes the place of the own index or leaves the drives to that.
        if before.is_some_and(|before| before != service)
            && let Some(wanted) = asked.last.filter(|wanted| wanted.on)
        {
            asked.asks.try_send(wanted).ok();
        }
    })
    .detach();
}

fn ask(cx: &mut App) {
    let chosen = choices(cx);
    let wanted = Wanted {
        on: chosen.own_index,
        keep: chosen.own_index_kept,
    };
    if cx.global::<Asked>().last == Some(wanted) {
        return;
    }
    let asked = cx.global_mut::<Asked>();
    asked.last = Some(wanted);
    asked.asks.try_send(wanted).ok();
}
