use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::backend::{CreateRequest, ProgressSink, SpaceBackend, SpaceLogs, SpaceRuntime};
use pasokon_core::{Backend, CoreError, DockerMemory, SpaceId};
use tokio::sync::Notify;

pub mod chaos;
mod setup;
mod yielding;
pub use setup::*;
pub use yielding::YieldingListBackend;

struct HoldState {
    entered: Arc<Notify>,
    release: Arc<Notify>,
}

pub struct Hold {
    entered: Arc<Notify>,
    release: Arc<Notify>,
}

impl Hold {
    pub async fn entered(&self) {
        self.entered.notified().await;
    }

    pub fn release(&self) {
        self.release.notify_one();
    }
}

pub struct TestBackend {
    inner: FakeBackend,
    half_made: Mutex<Vec<SpaceRuntime>>,
    holds: Mutex<BTreeMap<Op, VecDeque<HoldState>>>,
    panic_on: Mutex<Option<(Op, Duration)>>,
    refuse_start: Mutex<Option<CoreError>>,
    ignore_cancels: Mutex<usize>,
    leak_create_error: Mutex<Option<CoreError>>,
    list_panic_after_create: Mutex<Option<Duration>>,
    start_attempts: AtomicUsize,
    cancel_attempts: AtomicUsize,
    list_attempts: AtomicUsize,
    after_stop: Mutex<VecDeque<Arc<Notify>>>,
}

impl TestBackend {
    pub fn new(inner: FakeBackend) -> Self {
        Self {
            inner,
            half_made: Mutex::new(Vec::new()),
            holds: Mutex::new(BTreeMap::new()),
            panic_on: Mutex::new(None),
            refuse_start: Mutex::new(None),
            ignore_cancels: Mutex::new(0),
            leak_create_error: Mutex::new(None),
            list_panic_after_create: Mutex::new(None),
            start_attempts: AtomicUsize::new(0),
            cancel_attempts: AtomicUsize::new(0),
            list_attempts: AtomicUsize::new(0),
            after_stop: Mutex::new(VecDeque::new()),
        }
    }

    pub fn add_half_made(&self, space: SpaceRuntime) {
        self.half_made.lock().unwrap().push(space);
    }

    pub fn clear_half_made(&self) {
        self.half_made.lock().unwrap().clear();
    }

    pub fn hold_next(&self, op: Op) -> Hold {
        let entered = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let state = HoldState {
            entered: Arc::clone(&entered),
            release: Arc::clone(&release),
        };
        self.holds
            .lock()
            .unwrap()
            .entry(op)
            .or_default()
            .push_back(state);
        Hold { entered, release }
    }

    pub fn panic_next(&self, op: Op) {
        self.panic_next_after(op, Duration::ZERO);
    }

    pub fn panic_next_after(&self, op: Op, delay: Duration) {
        *self.panic_on.lock().unwrap() = Some((op, delay));
    }

    pub fn leak_next_create_error(&self, error: CoreError) {
        *self.leak_create_error.lock().unwrap() = Some(error);
    }

    pub fn panic_list_after_next_create(&self, delay: Duration) {
        *self.list_panic_after_create.lock().unwrap() = Some(delay);
    }

    pub fn list_attempts(&self) -> usize {
        self.list_attempts.load(Ordering::SeqCst)
    }

    pub fn refuse_starts(&self, error: CoreError) {
        *self.refuse_start.lock().unwrap() = Some(error);
    }

    pub fn start_attempts(&self) -> usize {
        self.start_attempts.load(Ordering::SeqCst)
    }

    pub fn ignore_next_cancels(&self, count: usize) {
        *self.ignore_cancels.lock().unwrap() = count;
    }

    pub fn cancel_attempts(&self) -> usize {
        self.cancel_attempts.load(Ordering::SeqCst)
    }

    pub fn release_after_next_stop(&self, hold: &Hold) {
        self.after_stop
            .lock()
            .unwrap()
            .push_back(Arc::clone(&hold.release));
    }

    async fn maybe_panic(&self, op: Op) {
        let delay = {
            let mut guard = self.panic_on.lock().unwrap();
            match *guard {
                Some((panic_op, delay)) if panic_op == op => {
                    *guard = None;
                    Some(delay)
                }
                _ => None,
            }
        };
        if let Some(delay) = delay {
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            panic!("test backend panics on {op:?}");
        }
    }

    async fn wait_hold(&self, op: Op) {
        let state = {
            let mut holds = self.holds.lock().unwrap();
            match holds.get_mut(&op) {
                Some(queue) => queue.pop_front(),
                None => None,
            }
        };
        if let Some(state) = state {
            state.entered.notify_one();
            state.release.notified().await;
        }
    }
}

#[async_trait]
impl SpaceBackend for TestBackend {
    fn kind(&self) -> Backend {
        self.inner.kind()
    }

    async fn list(&self) -> Result<Vec<SpaceRuntime>, CoreError> {
        self.list_attempts.fetch_add(1, Ordering::SeqCst);
        self.maybe_panic(Op::List).await;
        let mut found = self.inner.list().await?;
        found.extend(self.half_made.lock().unwrap().iter().cloned());
        self.wait_hold(Op::List).await;
        Ok(found)
    }

    async fn memory(&self) -> Result<Option<DockerMemory>, CoreError> {
        self.maybe_panic(Op::Memory).await;
        self.wait_hold(Op::Memory).await;
        self.inner.memory().await
    }

    async fn create(
        &self,
        request: CreateRequest,
        progress: ProgressSink,
    ) -> Result<SpaceRuntime, CoreError> {
        self.maybe_panic(Op::Create).await;
        self.wait_hold(Op::Create).await;
        let result = self.inner.create(request, progress).await;
        if let Some(delay) = self.list_panic_after_create.lock().unwrap().take() {
            *self.panic_on.lock().unwrap() = Some((Op::List, delay));
        }
        if result.is_ok()
            && let Some(error) = self.leak_create_error.lock().unwrap().take()
        {
            return Err(error);
        }
        result
    }

    async fn cancel_create(&self, id: SpaceId) -> Result<(), CoreError> {
        self.cancel_attempts.fetch_add(1, Ordering::SeqCst);
        self.maybe_panic(Op::CancelCreate).await;
        self.wait_hold(Op::CancelCreate).await;
        let ignore = {
            let mut count = self.ignore_cancels.lock().unwrap();
            if *count > 0 {
                *count -= 1;
                true
            } else {
                false
            }
        };
        if ignore {
            return Ok(());
        }
        self.inner.cancel_create(id).await
    }

    async fn start(&self, id: SpaceId) -> Result<(), CoreError> {
        self.start_attempts.fetch_add(1, Ordering::SeqCst);
        self.maybe_panic(Op::Start).await;
        self.wait_hold(Op::Start).await;
        if let Some(error) = self.refuse_start.lock().unwrap().clone() {
            return Err(error);
        }
        self.inner.start(id).await
    }

    async fn pause(&self, id: SpaceId) -> Result<(), CoreError> {
        self.maybe_panic(Op::Pause).await;
        self.wait_hold(Op::Pause).await;
        self.inner.pause(id).await
    }

    async fn stop(&self, id: SpaceId) -> Result<(), CoreError> {
        self.maybe_panic(Op::Stop).await;
        self.wait_hold(Op::Stop).await;
        let result = self.inner.stop(id).await;
        let releases: Vec<_> = self.after_stop.lock().unwrap().drain(..).collect();
        for notify in releases {
            notify.notify_one();
        }
        result
    }

    async fn delete(&self, id: SpaceId) -> Result<(), CoreError> {
        self.maybe_panic(Op::Delete).await;
        self.wait_hold(Op::Delete).await;
        self.inner.delete(id).await
    }

    async fn connect(&self, id: SpaceId) -> Result<cua_spacesd_client::SpacesdClient, CoreError> {
        self.maybe_panic(Op::Connect).await;
        self.wait_hold(Op::Connect).await;
        self.inner.connect(id).await
    }

    async fn logs(&self, id: SpaceId) -> Result<SpaceLogs, CoreError> {
        self.inner.logs(id).await
    }

    async fn set_host_port(&self, id: SpaceId, port: Option<u16>) -> Result<(), CoreError> {
        self.wait_hold(Op::SetHostPort).await;
        self.inner.set_host_port(id, port).await
    }
}
