//! Who reads the window's items, and who needs them alone. Windows renames no folder while something in it is read, and
//! changes the properties of no file that is open, even where this window has it open itself.

use async_channel::{Receiver, Sender, bounded};
use glint_kit::kit::prelude::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
pub(crate) struct Readers {
    /// Set once what is being read has to let go of the items.
    stop: Arc<AtomicBool>,
    /// Each closes when a reading or a turn is over.
    running: Vec<Receiver<()>>,
    /// How many have the items alone, or wait for that.
    turns: usize,
}

/// Something that reads the items, for as long as this is there.
pub(crate) struct Reading {
    /// Set once it has to end.
    pub(crate) stop: Arc<AtomicBool>,
    _over: Sender<()>,
}

/// The items are read by nobody else until this [ends](Turn::end).
pub(crate) struct Turn {
    readers: Entity<Readers>,
    over: Sender<()>,
}

impl Readers {
    /// Begins to read the items. None while someone has them alone; the readers are notified when that is over.
    pub(crate) fn begin(&mut self) -> Option<Reading> {
        (self.turns == 0).then(|| Reading {
            stop: self.stop.clone(),
            _over: self.track(),
        })
    }

    fn track(&mut self) -> Sender<()> {
        let (over, waits) = bounded(1);
        self.running.retain(|running| !running.is_closed());
        self.running.push(waits);
        over
    }

    /// Stops what is being read, and answers once all of it is over and the turns before this one too.
    pub(crate) fn turn(readers: &Entity<Self>, cx: &mut App) -> Task<Turn> {
        let (before, over) = readers.update(cx, |this, _| {
            this.turns += 1;
            std::mem::take(&mut this.stop).store(true, Ordering::Relaxed);
            let before = this.running.clone();
            (before, this.track())
        });
        let readers = readers.clone();
        cx.spawn(async move |_| {
            for running in before {
                // Nothing is ever sent.
                running.recv().await.ok();
            }
            Turn { readers, over }
        })
    }

    /// Set once what is being read now has to end.
    #[cfg(test)]
    pub(crate) fn stop(&self) -> Arc<AtomicBool> {
        self.stop.clone()
    }
}

impl Drop for Readers {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Turn {
    /// The items can be read again.
    pub(crate) fn end(self, cx: &mut App) {
        drop(self.over);
        self.readers.update(cx, |readers, cx| {
            readers.turns = readers.turns.saturating_sub(1);
            if readers.turns == 0 {
                cx.notify();
            }
        });
    }
}
