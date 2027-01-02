use async_trait::async_trait;
use pasokon::backend::fake::FakeBackend;
use pasokon::backend::{CreateRequest, ProgressSink, SpaceBackend, SpaceLogs, SpaceRuntime};
use pasokon_core::{Backend, CoreError, DockerMemory, SpaceId};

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

    async fn logs(&self, id: SpaceId) -> Result<SpaceLogs, CoreError> {
        self.inner.logs(id).await
    }

    async fn set_host_port(&self, id: SpaceId, port: Option<u16>) -> Result<(), CoreError> {
        self.inner.set_host_port(id, port).await
    }
}
