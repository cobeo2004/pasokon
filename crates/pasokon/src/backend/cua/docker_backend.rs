//! DockerBackend and its SpaceBackend implementation.

use std::sync::Arc;

use async_trait::async_trait;
use cua_sdk::{Cua, CuaConfig};
use cua_spacesd_client::SpacesdClient;
use pasokon_core::{Backend, CoreError, DockerMemory, SpaceId};

use super::{
    create, creating::Creating, errors, home::CuaHome, list, logs, memory, network, power,
};
use crate::backend::space_backend::SpaceBackend;
use crate::backend::types::{CreateRequest, ProgressSink, SpaceLogs, SpaceRuntime};

/// The Docker Space backend backed by the embedded Cua SDK.
#[derive(Clone)]
pub struct DockerBackend {
    home: CuaHome,
    cua: Arc<Cua>,
    creating: Creating,
}

impl DockerBackend {
    /// Opens Cua's embedded runtime with the checked private home folder.
    pub fn open(home: CuaHome) -> Result<Self, CoreError> {
        let path = home.home();
        let config = CuaConfig {
            state_dir: Some(path.join("sandboxes").to_string_lossy().into_owned()),
            spaces_home: Some(path.to_string_lossy().into_owned()),
            ..Default::default()
        };
        let cua = Cua::embedded(config).map_err(|error| errors::from_cua(&error))?;
        Ok(Self {
            home,
            cua,
            creating: Creating::default(),
        })
    }
}

#[async_trait]
impl SpaceBackend for DockerBackend {
    fn kind(&self) -> Backend {
        Backend::Docker
    }

    async fn list(&self) -> Result<Vec<SpaceRuntime>, CoreError> {
        list::list(self.home.tag()).await
    }

    async fn memory(&self) -> Result<Option<DockerMemory>, CoreError> {
        memory::memory(self.home.tag()).await.map(Some)
    }

    async fn create(
        &self,
        request: CreateRequest,
        progress: ProgressSink,
    ) -> Result<SpaceRuntime, CoreError> {
        let (_guard, cancelled) = self.creating.enter(request.id)?;
        create::create(
            &self.cua,
            &self.home,
            &self.creating,
            request,
            progress,
            cancelled,
        )
        .await
    }

    async fn cancel_create(&self, id: SpaceId) -> Result<(), CoreError> {
        self.creating.cancel(id);
        Ok(())
    }

    async fn start(&self, id: SpaceId) -> Result<(), CoreError> {
        power::start(&self.cua, self.home.tag(), id).await
    }

    async fn pause(&self, id: SpaceId) -> Result<(), CoreError> {
        power::pause(&self.cua, self.home.tag(), id).await
    }

    async fn stop(&self, id: SpaceId) -> Result<(), CoreError> {
        power::stop(self.home.tag(), id).await
    }

    async fn delete(&self, id: SpaceId) -> Result<(), CoreError> {
        power::delete(&self.cua, self.home.tag(), id).await
    }

    async fn connect(&self, id: SpaceId) -> Result<SpacesdClient, CoreError> {
        power::connect(&self.cua, self.home.tag(), id).await
    }

    async fn logs(&self, id: SpaceId) -> Result<SpaceLogs, CoreError> {
        logs::logs(self.home.tag(), id).await
    }

    async fn set_host_port(&self, id: SpaceId, port: Option<u16>) -> Result<(), CoreError> {
        network::set_host_port(&self.cua, self.home.tag(), id, port).await
    }
}
