use std::sync::Arc;
use std::time::{Duration, Instant};

use pasokon::backend::SpaceBackend;
use pasokon::daemon::{Hub, RunningServer, SpaceStatus, Store, SystemClock};
use pasokon_core::{Limits, Power, SpaceId};
use serde_json::json;
use tempfile::TempDir;

use crate::setup;
use crate::tools::{self, Deploy, start_daemon, tool_ok, wait_space};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn live_remote_computer_can_be_added_driven_and_removed() {
    setup::with_live(|env| async move {
        let first_temp = TempDir::new().expect("first data dir");
        let limits = Limits {
            memory_mb: 1024,
            ..Limits::default()
        };
        let (deploy, _first_hub, _first_server) =
            start_daemon(&env.backend, &first_temp.path().join("state.json"), limits).await;
        let created = tools::op(
            deploy.port,
            &deploy.operator,
            "POST",
            "/v1/operator/spaces",
            json!({"name": "Live Remote Host", "workspace": null}),
        )
        .await;
        assert_eq!(created.status, 200, "create: {}", created.text());
        let docker_id =
            SpaceId::parse(created.json()["spaceId"].as_str().expect("spaceId")).expect("space id");
        wait_space(&deploy, docker_id, "running").await;

        let raw = env
            .backend
            .connect(docker_id)
            .await
            .expect("connect Docker computer");
        let url = format!("http://127.0.0.1:{}", raw.endpoint().port());
        let token = raw.token().expect("container token").to_string();

        let second_temp = TempDir::new().expect("second data dir");
        let second = Hub::open(
            Arc::new(env.backend.clone()),
            Store::new(second_temp.path().join("state.json")),
            limits,
            Arc::new(SystemClock::new()),
        )
        .await
        .expect("open second hub");
        let second_server = RunningServer::start(Arc::clone(&second))
            .await
            .expect("start second server");
        let remote_deploy = Deploy {
            port: second_server.port(),
            operator: second_server.operator_token().to_string(),
            agent: second_server.agent_token().to_string(),
        };
        let remote_id = second
            .create_remote("Live Remote", None, &url, &token)
            .await
            .expect("add remote computer");
        let view = second
            .snapshot()
            .spaces
            .into_iter()
            .find(|view| view.id == remote_id)
            .expect("remote view");
        assert_eq!(view.status, SpaceStatus::Running);
        assert_eq!(view.memory_mb, 0);

        let shot = tool_ok(&remote_deploy, remote_id, "screenshot", json!({})).await;
        assert_eq!(shot["mimeType"], "image/jpeg");
        assert!(!shot["image"].as_str().unwrap_or("").is_empty());

        let result = tool_ok(
            &remote_deploy,
            remote_id,
            "exec",
            json!({"command": "printf live-remote-ok"}),
        )
        .await;
        assert_eq!(result["exitCode"], 0);
        assert_eq!(result["stdout"], "live-remote-ok");

        let (mut stream, _viewer_id) = crate::viewer_support::open_stream(
            remote_deploy.port,
            &remote_deploy.operator,
            remote_id,
            "panel",
        )
        .await;
        let frame = tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                let record = stream.record().await.expect("viewer record");
                if record.kind() == "frame" {
                    return record;
                }
            }
        })
        .await
        .expect("a picture arrives");
        assert_eq!(frame.header["codec"], "h264");
        assert!(!frame.payload.is_empty());

        let take = tools::op(
            remote_deploy.port,
            &remote_deploy.operator,
            "POST",
            &format!("/v1/operator/spaces/{remote_id}/take"),
            json!({}),
        )
        .await;
        assert_eq!(take.status, 200, "take: {}", take.text());
        let epoch = take.json()["lease"]["epoch"].as_u64().expect("epoch");
        let hand = tools::op(
            remote_deploy.port,
            &remote_deploy.operator,
            "POST",
            &format!("/v1/operator/spaces/{remote_id}/hand-back"),
            json!({"epoch": epoch, "note": ""}),
        )
        .await;
        assert_eq!(hand.status, 200, "hand back: {}", hand.text());
        drop(stream);

        let deleted = tools::op(
            remote_deploy.port,
            &remote_deploy.operator,
            "POST",
            &format!("/v1/operator/spaces/{remote_id}/run"),
            json!({"op": "delete"}),
        )
        .await;
        assert_eq!(deleted.status, 200, "delete: {}", deleted.text());
        let deadline = Instant::now() + Duration::from_secs(10);
        while !second.snapshot().spaces.is_empty() {
            assert!(Instant::now() < deadline, "remote record was not removed");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let listed = env.backend.list().await.expect("list Docker");
        let found = listed
            .iter()
            .find(|space| space.runtime.name == docker_id.container_name())
            .expect("Docker computer still listed");
        assert_eq!(found.runtime.power, Power::Running);
        let again = env
            .backend
            .connect(docker_id)
            .await
            .expect("Docker computer still connects");
        assert!(again.token().is_some());
        second_server.stop();
    })
    .await;
}
