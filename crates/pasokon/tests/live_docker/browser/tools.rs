use std::time::Duration;

use pasokon::backend::SpaceBackend;
use pasokon_core::Limits;
use tempfile::TempDir;

use super::server::{base, upload_and_start_server};
use super::support::create_space;
use crate::setup;
use crate::tools::start_daemon;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn live_browser_tools_work_on_a_real_desktop() {
    setup::with_live(|env| async move {
        let temp = TempDir::new().expect("temp data dir");
        let state_path = temp.path().join("state.json");
        let limits = Limits {
            memory_mb: 2048,
            ..Limits::default()
        };
        let (deploy, hub, server) = start_daemon(&env.backend, &state_path, limits).await;
        let id = create_space(&deploy, "Live Browser").await;
        let raw = env.backend.connect(id).await.expect("connect desktop");
        upload_and_start_server(&raw).await;
        let base = base();
        super::start::run(&deploy, &raw, id, &base).await;
        super::basic::run(&deploy, id, &base).await;
        super::layout::run(&deploy, id, &base).await;
        super::interact::run(&deploy, id, &base).await;
        super::privacy::run(&deploy, id, &base).await;
        super::login::run(&deploy, &raw, id).await;
        super::login_odd::run(&deploy, &raw, id).await;
        super::dialogs::run(&deploy, id, &base).await;
        server.stop();
        server.wait().await;
        hub.close(Duration::from_secs(2)).await;
    })
    .await;
}
