//! Chaos backend and helpers for the fixed-seed random hub sessions.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use pasokon::backend::fake::FakeBackend;
use pasokon::backend::{CreateRequest, ProgressSink, SpaceBackend, SpaceLogs, SpaceRuntime};
use pasokon::daemon::Clock;
use pasokon_core::{Backend, CoreError, DockerMemory, ErrorCode, Power, SpaceId};

type Result<T> = std::result::Result<T, CoreError>;

fn boom() -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, "BOOM")
}

pub struct Rng(pub Mutex<u32>);

impl Rng {
    pub fn next(&self, bound: u32) -> u32 {
        let mut guard = self.0.lock().unwrap();
        *guard = guard.wrapping_add(0x6D2B_79F5);
        let mut value = (*guard ^ (*guard >> 15)).wrapping_mul(1 | *guard);
        value = value.wrapping_add((value ^ (value >> 7)).wrapping_mul(61 | value)) ^ value;
        (value ^ (value >> 14)) % bound
    }
}

pub struct TestClock(pub tokio::time::Instant);

impl Clock for TestClock {
    fn now(&self) -> u64 {
        1_000_000 + self.0.elapsed().as_millis() as u64
    }
}

#[derive(Default)]
pub struct Log(pub Mutex<BTreeMap<String, u32>>);

impl Log {
    pub fn bad(&self, text: &str) {
        *self.0.lock().unwrap().entry(text.to_string()).or_insert(0) += 1;
    }

    pub fn take(&self) -> BTreeMap<String, u32> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

pub struct Chaos {
    pub inner: FakeBackend,
    pub rng: Arc<Rng>,
    pub on: AtomicBool,
    pub busy: Mutex<BTreeMap<SpaceId, u32>>,
    pub log: Arc<Log>,
    pub max: u32,
}

struct Busy<'a>(&'a Chaos, SpaceId, bool);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        *self.0.busy.lock().unwrap().entry(self.1).or_insert(1) -= 1;
        if self.2 && !std::thread::panicking() {
            self.0.log.bad("a create future was dropped");
        }
    }
}

impl Chaos {
    fn enter(&self, id: SpaceId, create: bool) -> Busy<'_> {
        let mut busy = self.busy.lock().unwrap();
        let count = busy.entry(id).or_insert(0);
        *count += 1;
        if *count > 1 {
            self.log.bad("two backend operations on one Space at once");
        }
        Busy(self, id, create)
    }

    async fn before(&self) -> Result<bool> {
        if !self.on.load(SeqCst) {
            return Ok(false);
        }
        let millis = u64::from(self.rng.next(6) * self.rng.next(400));
        tokio::time::sleep(Duration::from_millis(millis)).await;
        match self.rng.next(100) {
            0..=6 => Err(boom()),
            7..=8 => panic!("chaos"),
            9..=13 => Ok(true),
            _ => Ok(false),
        }
    }

    async fn count(&self) {
        let running = self
            .inner
            .list()
            .await
            .unwrap()
            .iter()
            .filter(|space| space.runtime.power == Power::Running)
            .count() as u32;
        if running > self.max {
            self.log.bad("more desktops running than the limit");
        }
    }
}

#[async_trait]
impl SpaceBackend for Chaos {
    fn kind(&self) -> Backend {
        Backend::Docker
    }

    async fn list(&self) -> Result<Vec<SpaceRuntime>> {
        let listed = self.inner.list().await;
        self.before().await?;
        listed
    }

    async fn memory(&self) -> Result<Option<DockerMemory>> {
        self.before().await?;
        self.inner.memory().await
    }

    async fn create(&self, request: CreateRequest, progress: ProgressSink) -> Result<SpaceRuntime> {
        let mut busy = self.enter(request.id, true);
        let result = async {
            self.before().await?;
            self.inner.create(request, progress).await
        }
        .await;
        self.count().await;
        busy.2 = false;
        result
    }

    async fn cancel_create(&self, id: SpaceId) -> Result<()> {
        if self.rng.next(10) == 0 {
            return Err(boom());
        }
        self.inner.cancel_create(id).await
    }

    async fn start(&self, id: SpaceId) -> Result<()> {
        let _busy = self.enter(id, false);
        let after = self.before().await?;
        self.inner.start(id).await?;
        self.count().await;
        if after { Err(boom()) } else { Ok(()) }
    }

    async fn pause(&self, id: SpaceId) -> Result<()> {
        let _busy = self.enter(id, false);
        let after = self.before().await?;
        self.inner.pause(id).await?;
        if after { Err(boom()) } else { Ok(()) }
    }

    async fn stop(&self, id: SpaceId) -> Result<()> {
        let _busy = self.enter(id, false);
        let after = self.before().await?;
        self.inner.stop(id).await?;
        if after { Err(boom()) } else { Ok(()) }
    }

    async fn delete(&self, id: SpaceId) -> Result<()> {
        let _busy = self.enter(id, false);
        let after = self.before().await?;
        self.inner.delete(id).await?;
        if after { Err(boom()) } else { Ok(()) }
    }

    async fn connect(&self, id: SpaceId) -> Result<cua_spacesd_client::SpacesdClient> {
        self.inner.connect(id).await
    }

    async fn logs(&self, id: SpaceId) -> Result<SpaceLogs> {
        self.inner.logs(id).await
    }

    async fn set_host_port(&self, id: SpaceId, port: Option<u16>) -> Result<()> {
        let _busy = self.enter(id, false);
        let after = self.before().await?;
        self.inner.set_host_port(id, port).await?;
        if after { Err(boom()) } else { Ok(()) }
    }
}
