//! Work off the UI thread, answered back into an entity. The backend blocks
//! on D-Bus, SQLite, `/proc` and the clipboard, so every call to it goes
//! through here; the clipboard in particular would deadlock on the main
//! loop, which has to answer the ownership request the write makes.

use gpui::Context;

/// Blocking work on a thread of its own. On gpui's executor pool, slow
/// network calls held every thread and the search queued behind them.
pub fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Blocking<T> {
    let (tx, rx) = async_channel::bounded(1);
    std::thread::Builder::new()
        .name("look-blocking".into())
        .spawn(move || {
            let _ = tx.send_blocking(work());
        })
        .expect("spawn a blocking worker");
    Blocking(rx)
}

pub struct Blocking<T>(async_channel::Receiver<T>);

impl<T> Blocking<T> {
    pub async fn get(self) -> T {
        self.0.recv().await.expect("blocking work panicked")
    }
}

/// One long-lived thread for work that arrives faster than it runs and where
/// only the newest arrival matters: at most one job runs, at most one waits,
/// and a job that has not started is replaced by the next one.
///
/// Typing outruns the index: a keystroke's search is worthless the moment the
/// next keystroke lands, so a queue of them burns CPU on answers nobody will
/// see. A thread per keystroke made that worse, and a scan mid-flight could
/// only be waited out, never called off.
pub struct Latest<J> {
    tx: async_channel::Sender<J>,
    /// Kept to drop a superseded job the worker has not picked up yet.
    rx: async_channel::Receiver<J>,
}

impl<J: Send + 'static> Latest<J> {
    /// Starts the worker. `run` sees each job in turn; jobs replaced by
    /// `submit` never reach it, and dropping one closes whatever its caller
    /// was waiting on, which is how that caller learns to give up.
    pub fn spawn(name: &str, mut run: impl FnMut(J) + Send + 'static) -> Self {
        let (tx, rx) = async_channel::bounded::<J>(1);
        let worker = rx.clone();
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                while let Ok(mut job) = worker.recv_blocking() {
                    // The newest queued job wins. Anything dropped here was
                    // already superseded by whoever queued the newer one.
                    while let Ok(newer) = worker.try_recv() {
                        job = newer;
                    }
                    // A panicking job must not take the worker with it: every
                    // later search would find a closed channel and the
                    // launcher would stop answering for the rest of the
                    // session.
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(job)));
                }
            })
            .expect("spawn a latest-job worker");
        Self { tx, rx }
    }

    /// Hands `job` to the worker, replacing one that has not started yet.
    ///
    /// The queue holds one job, so a new one only collides when the worker is
    /// busy: the waiting job is dropped and this one takes its place. The
    /// worker racing for the same message is harmless - it either runs the
    /// older job (whose result the caller's own version check drops) or finds
    /// the queue empty and picks this one up.
    pub fn submit(&self, job: J) {
        let mut job = job;
        loop {
            match self.tx.try_send(job) {
                Ok(()) => return,
                Err(async_channel::TrySendError::Full(returned)) => {
                    job = returned;
                    let _ = self.rx.try_recv();
                }
                // The worker is gone, so nothing can run it.
                Err(async_channel::TrySendError::Closed(_)) => return,
            }
        }
    }
}

/// Run `work` on its own thread and hand its answer to `apply` on the
/// entity, if the entity is still alive.
pub fn fetch<V: 'static, T: Send + 'static>(
    cx: &mut Context<V>,
    work: impl FnOnce() -> T + Send + 'static,
    apply: impl FnOnce(&mut V, T, &mut Context<V>) + 'static,
) {
    cx.spawn(async move |this, cx| {
        let value = blocking(work).get().await;
        let _ = this.update(cx, |this, cx| {
            apply(this, value, cx);
            cx.notify();
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    /// The queue holds one waiting job, so a burst collapses to the newest
    /// one: typing must never run a scan per keystroke, and a job replaced
    /// before it starts has to release the caller waiting on it.
    #[test]
    fn a_burst_collapses_to_the_newest_job() {
        let ran = Arc::new(Mutex::new(Vec::<u32>::new()));
        let seen = Arc::clone(&ran);
        let worker = Latest::spawn(
            "latest-test",
            move |(value, reply): (u32, async_channel::Sender<u32>)| {
                std::thread::sleep(Duration::from_millis(5));
                seen.lock().unwrap().push(value);
                let _ = reply.send_blocking(value);
            },
        );

        let mut answers = Vec::new();
        for value in 0..20 {
            let (reply, answer) = async_channel::bounded::<u32>(1);
            worker.submit((value, reply));
            answers.push(answer);
        }

        let delivered: Vec<u32> = answers
            .iter()
            .filter_map(|answer| answer.recv_blocking().ok())
            .collect();
        let order = ran.lock().unwrap().clone();
        assert!(
            order.len() < 20,
            "a burst must not run every job: ran {order:?}"
        );
        assert_eq!(
            delivered.last(),
            order.last(),
            "the newest job runs last and answers"
        );
    }
}
