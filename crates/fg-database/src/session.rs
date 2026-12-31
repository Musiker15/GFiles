//! The thread that a database is open on, and the questions it is asked.

use crate::{Kind, Open, Refused};
use glint_win::sqlite::Interrupter;
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::task::{Context, Poll};

/// Something for the thread to do.
struct Job {
    /// Whether nobody waits for it any more.
    is_dropped: Arc<AtomicBool>,
    work: Box<dyn FnOnce(&mut Open) + Send>,
}

/// What the thread is at, which others may end.
#[derive(Default)]
struct Now {
    /// The job that runs, by what says that it was dropped.
    running: Option<Arc<AtomicBool>>,
}

/// A database that is open on a thread of its own, until this and every question to it are gone.
#[derive(Clone)]
pub struct Session {
    jobs: mpsc::Sender<Job>,
    now: Arc<Mutex<Now>>,
    interrupter: Interrupter,
}

fn locked(now: &Mutex<Now>) -> MutexGuard<'_, Now> {
    now.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Session {
    /// Opens the database at `path` ([`Open::new`]), with nothing of it in a file elsewhere if it `is_private`
    /// ([`Open::keep_private`]).
    ///
    /// # Errors
    ///
    /// When that fails.
    pub async fn open(path: &Path, is_private: bool) -> Result<Self, Refused> {
        Self::open_with(path, Open::new).await?.private(is_private).await
    }

    /// The same for what someone writes themselves ([`Open::for_sql`]).
    ///
    /// # Errors
    ///
    /// When that fails.
    pub async fn for_sql(path: &Path, is_private: bool) -> Result<Self, Refused> {
        Self::open_with(path, Open::for_sql).await?.private(is_private).await
    }

    /// # Errors
    ///
    /// When that can't be set.
    async fn private(self, is_private: bool) -> Result<Self, Refused> {
        if is_private {
            self.ask(|open| open.keep_private()).await?;
        }
        Ok(self)
    }

    /// # Errors
    ///
    /// When `opens` fails, or there can be no thread.
    async fn open_with(path: &Path, opens: fn(&Path) -> Result<Open, Refused>) -> Result<Self, Refused> {
        let path = path.to_path_buf();
        let (says, opened) = async_channel::bounded(1);
        let (jobs, waiting) = mpsc::channel::<Job>();
        let now = Arc::new(Mutex::new(Now::default()));
        let for_thread = now.clone();
        let started = std::thread::Builder::new().name("database".into()).spawn(move || {
            let mut open = match opens(&path) {
                Ok(open) => open,
                Err(refused) => {
                    says.send_blocking(Err(refused)).ok();
                    return;
                }
            };
            if says.send_blocking(Ok(open.connection.interrupter())).is_err() {
                return;
            }
            drop(says);
            for job in waiting {
                {
                    let mut now = locked(&for_thread);
                    if job.is_dropped.load(Ordering::Relaxed) {
                        continue;
                    }
                    open.stop_with(job.is_dropped.clone());
                    now.running = Some(job.is_dropped);
                }
                (job.work)(&mut open);
                locked(&for_thread).running = None;
            }
        });
        let failed = |why: String| Refused {
            kind: Kind::Other,
            says: why,
        };
        started.map_err(|error| failed(error.to_string()))?;
        let interrupter = opened
            .recv()
            .await
            .unwrap_or_else(|_| Err(failed("the database's thread ended".into())))?;
        Ok(Self { jobs, now, interrupter })
    }

    /// Asks the database, after what it was asked before. Where the answer is dropped, `asks` isn't begun any more, or ends with
    /// [`Kind::Stopped`].
    pub fn ask<R: Send + 'static>(
        &self,
        asks: impl FnOnce(&mut Open) -> Result<R, Refused> + Send + 'static,
    ) -> Answer<R> {
        let (says, answer) = async_channel::bounded(1);
        let is_dropped = Arc::new(AtomicBool::new(false));
        let job = Job {
            is_dropped: is_dropped.clone(),
            work: Box::new(move |open| {
                says.send_blocking(asks(open)).ok();
            }),
        };
        // Without a thread there is no answer, which is what the answer says then.
        self.jobs.send(job).ok();
        Answer {
            answer: Box::pin(async move { answer.recv().await.ok() }),
            stops: Stops {
                is_on: true,
                stopper: Stopper {
                    is_dropped,
                    now: self.now.clone(),
                    interrupter: self.interrupter.clone(),
                },
            },
        }
    }
}

/// Ends a question before it is answered.
#[derive(Clone)]
pub struct Stopper {
    is_dropped: Arc<AtomicBool>,
    now: Arc<Mutex<Now>>,
    interrupter: Interrupter,
}

impl Stopper {
    /// Has the question end as soon as it can, with [`Kind::Stopped`]. One that is as good as done may still be answered.
    pub fn stop(&self) {
        // The thread can't go on to the next question meanwhile, which would be ended in the place of this one.
        let now = locked(&self.now);
        self.is_dropped.store(true, Ordering::Relaxed);
        if now
            .running
            .as_ref()
            .is_some_and(|running| Arc::ptr_eq(running, &self.is_dropped))
        {
            self.interrupter.interrupt();
        }
    }
}

/// Ends a question whose answer nobody wants any more.
struct Stops {
    /// Whether it does.
    is_on: bool,
    stopper: Stopper,
}

impl Drop for Stops {
    fn drop(&mut self) {
        if self.is_on {
            self.stopper.stop();
        }
    }
}

/// What comes of a question, or nothing if the thread is gone.
type Coming<R> = Pin<Box<dyn Future<Output = Option<Result<R, Refused>>> + Send>>;

/// What a database answers.
pub struct Answer<R> {
    answer: Coming<R>,
    stops: Stops,
}

impl<R> Answer<R> {
    /// Has the question go on to its end, even if nobody waits for the answer. It is for one that writes.
    #[must_use]
    pub fn to_the_end(mut self) -> Self {
        self.stops.is_on = false;
        self
    }

    /// What ends the question while its answer is still waited for.
    #[must_use]
    pub fn stopper(&self) -> Stopper {
        self.stops.stopper.clone()
    }
}

impl<R> Future for Answer<R> {
    type Output = Result<R, Refused>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let answered = self.answer.as_mut().poll(cx);
        answered.map(|answer| {
            answer.unwrap_or_else(|| {
                // One that was ended before its turn isn't begun.
                let is_stopped = self.stops.stopper.is_dropped.load(Ordering::Relaxed);
                Err(Refused {
                    kind: if is_stopped { Kind::Stopped } else { Kind::Other },
                    says: "the database gave no answer".into(),
                })
            })
        })
    }
}
