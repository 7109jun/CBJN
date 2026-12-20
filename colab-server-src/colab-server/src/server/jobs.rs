//! Background job registry (downloads, copies, cross-device moves).

use crate::common::{JobInfo, JobState};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tokio_util::sync::CancellationToken;

const KEEP_FINISHED: usize = 100;

struct Mutable {
    state: JobState,
    message: Option<String>,
    error: Option<String>,
    finished: Option<(Instant, u64)>,
}

pub struct Job {
    pub id: u64,
    pub kind: String,
    pub label: String,
    pub dest: String,
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub cancel: CancellationToken,
    started: Instant,
    started_unix: u64,
    inner: Mutex<Mutable>,
}

fn now_unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Job {
    pub fn add_done(&self, n: u64) {
        self.done.fetch_add(n, Ordering::Relaxed);
    }

    pub fn set_message(&self, m: impl Into<String>) {
        self.inner.lock().unwrap().message = Some(m.into());
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    fn finish(&self, state: JobState, error: Option<String>) {
        let mut g = self.inner.lock().unwrap();
        if g.state.is_finished() {
            return;
        }
        g.state = state;
        g.error = error;
        g.finished = Some((Instant::now(), now_unix()));
    }

    pub fn snapshot(&self) -> JobInfo {
        let g = self.inner.lock().unwrap();
        let end = g.finished.map(|f| f.0).unwrap_or_else(Instant::now);
        let secs = end.duration_since(self.started).as_secs_f64().max(0.001);
        let done = self.done.load(Ordering::Relaxed);
        JobInfo {
            id: self.id,
            kind: self.kind.clone(),
            state: g.state,
            label: self.label.clone(),
            dest: self.dest.clone(),
            done,
            total: self.total.load(Ordering::Relaxed),
            speed_bps: (done as f64 / secs) as u64,
            message: g.message.clone(),
            error: g.error.clone(),
            started: self.started_unix,
            finished: g.finished.map(|f| f.1),
        }
    }
}

#[derive(Default)]
pub struct Jobs {
    next: AtomicU64,
    map: Mutex<BTreeMap<u64, Arc<Job>>>,
}

impl Jobs {
    pub fn create(&self, kind: &str, label: &str, dest: &str) -> Arc<Job> {
        let id = self.next.fetch_add(1, Ordering::SeqCst) + 1;
        let job = Arc::new(Job {
            id,
            kind: kind.into(),
            label: label.into(),
            dest: dest.into(),
            done: AtomicU64::new(0),
            total: AtomicU64::new(0),
            cancel: CancellationToken::new(),
            started: Instant::now(),
            started_unix: now_unix(),
            inner: Mutex::new(Mutable { state: JobState::Running, message: None, error: None, finished: None }),
        });
        let mut map = self.map.lock().unwrap();
        map.insert(id, job.clone());
        // Drop the oldest finished jobs beyond the retention limit.
        let finished: Vec<u64> = map.iter().filter(|(_, j)| j.snapshot().state.is_finished()).map(|(id, _)| *id).collect();
        if finished.len() > KEEP_FINISHED {
            for id in &finished[..finished.len() - KEEP_FINISHED] {
                map.remove(id);
            }
        }
        job
    }

    pub fn get(&self, id: u64) -> Option<Arc<Job>> {
        self.map.lock().unwrap().get(&id).cloned()
    }

    pub fn list(&self) -> Vec<JobInfo> {
        self.map.lock().unwrap().values().map(|j| j.snapshot()).collect()
    }

    /// Run an async job body; its result decides the final state.
    pub fn spawn_async<F, Fut>(&self, job: Arc<Job>, f: F)
    where
        F: FnOnce(Arc<Job>) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        tokio::spawn(async move {
            let result = tokio::select! {
                r = f(job.clone()) => r,
                _ = job.cancel.cancelled() => Err(anyhow::anyhow!("cancelled")),
            };
            conclude(&job, result);
        });
    }

    /// Run a blocking job body on the blocking pool.
    pub fn spawn_blocking<F>(&self, job: Arc<Job>, f: F)
    where
        F: FnOnce(&Arc<Job>) -> std::io::Result<()> + Send + 'static,
    {
        tokio::task::spawn_blocking(move || {
            let result = f(&job).map_err(anyhow::Error::from);
            conclude(&job, result);
        });
    }
}

fn conclude(job: &Arc<Job>, result: anyhow::Result<()>) {
    match result {
        Ok(()) => job.finish(JobState::Done, None),
        Err(_) if job.is_cancelled() => job.finish(JobState::Cancelled, None),
        Err(e) => job.finish(JobState::Failed, Some(format!("{e:#}"))),
    }
}
