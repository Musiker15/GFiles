//! The index that a portable copy makes for itself, started and ended as the settings say (`glint_core::index::own`).

use crate::notices;
use fg_views::choices::{Chosen, choices};
use glint_core::index::own::{self, Wanted};
use glint_explorer::core_bridge;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_views::components::status_bar::index::{IndexModel, shared_model};

/// Of a copy that has its own index: what was asked for last, and where a change is asked for.
struct Asked {
    last: Wanted,
    asks: async_channel::Sender<Wanted>,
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
    // Without one that is wanted there is none yet.
    cx.set_global(Asked {
        last: Wanted::default(),
        asks,
    });
    ask(cx);
    cx.observe_global::<Chosen>(ask).detach();
}

fn ask(cx: &mut App) {
    let chosen = choices(cx);
    let wanted = Wanted {
        on: chosen.own_index,
        keep: chosen.own_index_kept,
    };
    if cx.global::<Asked>().last == wanted {
        return;
    }
    let asked = cx.global_mut::<Asked>();
    asked.last = wanted;
    asked.asks.try_send(wanted).ok();
}
