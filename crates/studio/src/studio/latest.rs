//! Single consumer with one replaceable job. Only control threads use
//! this. The lock never covers a job, a drop, or a wait for a reply.

use std::{
    sync::{
        Arc, Mutex, PoisonError,
        mpsc::{SyncSender, TrySendError, sync_channel},
    },
    thread,
};

type Job = Box<dyn FnOnce() + Send>;

#[derive(Default)]
pub(super) struct Latest(Option<Worker>);

struct Worker {
    next: Arc<Mutex<Option<Job>>>,
    wake: SyncSender<()>,
}

impl Worker {
    fn new(name: &'static str) -> Result<Self, String> {
        let (wake, bell) = sync_channel(1);
        let next = Arc::new(Mutex::new(None::<Job>));
        let slot = Arc::clone(&next);
        thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || {
                while bell.recv().is_ok() {
                    let job = slot.lock().unwrap_or_else(PoisonError::into_inner).take();
                    if let Some(job) = job {
                        job();
                    }
                }
            })
            .map_err(|why| format!("{name} could not start ({why})"))?;
        Ok(Self { next, wake })
    }
}

impl Latest {
    pub(super) fn ask(
        &mut self,
        name: &'static str,
        job: impl FnOnce() + Send + 'static,
    ) -> Result<(), String> {
        if self.0.is_none() {
            self.0 = Some(Worker::new(name)?);
        }
        if let Some(worker) = &self.0 {
            let replaced = worker
                .next
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .replace(Box::new(job));
            drop(replaced);
            if matches!(
                worker.wake.try_send(()),
                Ok(()) | Err(TrySendError::Full(()))
            ) {
                return Ok(());
            }
        }
        self.0 = None;
        Err(format!("{name} stopped before it finished"))
    }
}
