use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::backend::{CreateRequest, ProgressSink, SpaceBackend, SpaceRuntime};
use pasokon_core::{Backend, CoreError, DockerMemory, SpaceId};
use tokio::sync::Notify;

mod setup;
pub use setup::*;

/// A FakeBackend wrapper whose `list` yields once, exposing start-gate races.
pub struct YieldingListBackend {
    inner: FakeBackend,
}

impl YieldingListBackend {
    pub fn new(inner: FakeBackend) -> Self {
        Self { inner }
    }
}

#[async_trait]
impl SpaceBackend for YieldingListBackend {
    fn kind(&self) -> Backend {
        self.inner.kind()
    }

    async fn list(&self) -> Result<Vec<SpaceRuntime>, CoreError> {
        let listed = self.inner.list().await;
        tokio::task::yield_now().await;
        listed
    }

    async fn memory(&self) -> Result<Option<DockerMemory>, CoreError> {
        self.inner.memory().await
    }

    async fn create(
        &self,
        request: CreateRequest,
        progress: ProgressSink,
    ) -> Result<SpaceRuntime, CoreError> {
        self.inner.create(request, progress).await
    }

    async fn cancel_create(&self, id: SpaceId) -> Result<(), CoreError> {
        self.inner.cancel_create(id).await
    }

    async fn start(&self, id: SpaceId) -> Result<(), CoreError> {
        self.inner.start(id).await
    }

    async fn pause(&self, id: SpaceId) -> Result<(), CoreError> {
        self.inner.pause(id).await
    }

    async fn stop(&self, id: SpaceId) -> Result<(), CoreError> {
        self.inner.stop(id).await
    }

    async fn delete(&self, id: SpaceId) -> Result<(), CoreError> {
        self.inner.delete(id).await
    }

    async fn connect(&self, id: SpaceId) -> Result<cua_spacesd_client::SpacesdClient, CoreError> {
        self.inner.connect(id).await
    }
}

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
    panic_on: Mutex<Option<Op>>,
    refuse_start: Mutex<Option<CoreError>>,
    ignore_cancels: Mutex<usize>,
    start_attempts: AtomicUsize,
    cancel_attempts: AtomicUsize,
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
            start_attempts: AtomicUsize::new(0),
            cancel_attempts: AtomicUsize::new(0),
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
        *self.panic_on.lock().unwrap() = Some(op);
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

    fn maybe_panic(&self, op: Op) {
        let should_panic = {
            let mut guard = self.panic_on.lock().unwrap();
            if *guard == Some(op) {
                *guard = None;
                true
            } else {
                false
            }
        };
        if should_panic {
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
        self.maybe_panic(Op::List);
        let mut found = self.inner.list().await?;
        found.extend(self.half_made.lock().unwrap().iter().cloned());
        self.wait_hold(Op::List).await;
        Ok(found)
    }

    async fn memory(&self) -> Result<Option<DockerMemory>, CoreError> {
        self.maybe_panic(Op::Memory);
        self.wait_hold(Op::Memory).await;
        self.inner.memory().await
    }

    async fn create(
        &self,
        request: CreateRequest,
        progress: ProgressSink,
    ) -> Result<SpaceRuntime, CoreError> {
        self.maybe_panic(Op::Create);
        self.wait_hold(Op::Create).await;
        self.inner.create(request, progress).await
    }

    async fn cancel_create(&self, id: SpaceId) -> Result<(), CoreError> {
        self.cancel_attempts.fetch_add(1, Ordering::SeqCst);
        self.maybe_panic(Op::CancelCreate);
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
        self.maybe_panic(Op::Start);
        self.wait_hold(Op::Start).await;
        if let Some(error) = self.refuse_start.lock().unwrap().clone() {
            return Err(error);
        }
        self.inner.start(id).await
    }

    async fn pause(&self, id: SpaceId) -> Result<(), CoreError> {
        self.maybe_panic(Op::Pause);
        self.wait_hold(Op::Pause).await;
        self.inner.pause(id).await
    }

    async fn stop(&self, id: SpaceId) -> Result<(), CoreError> {
        self.maybe_panic(Op::Stop);
        self.wait_hold(Op::Stop).await;
        let result = self.inner.stop(id).await;
        let releases: Vec<_> = self.after_stop.lock().unwrap().drain(..).collect();
        for notify in releases {
            notify.notify_one();
        }
        result
    }

    async fn delete(&self, id: SpaceId) -> Result<(), CoreError> {
        self.maybe_panic(Op::Delete);
        self.wait_hold(Op::Delete).await;
        self.inner.delete(id).await
    }

    async fn connect(&self, id: SpaceId) -> Result<cua_spacesd_client::SpacesdClient, CoreError> {
        self.maybe_panic(Op::Connect);
        self.wait_hold(Op::Connect).await;
        self.inner.connect(id).await
    }
}
