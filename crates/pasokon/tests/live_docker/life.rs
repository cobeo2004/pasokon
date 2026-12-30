use std::process::Command;
use std::sync::Arc;

use pasokon::backend::cua::{DockerBackend, connect_docker};
use pasokon::backend::{CreateRequest, ProgressSink, SpaceBackend, live_spaces};
use pasokon_core::{ErrorCode, Power, SpaceId};

use crate::{contract, setup};

const MEMORY_MB: u64 = 1024;
const MARKER: &[u8] = b"pasokon-live-persist-marker\n";
const MARKER_PATH: &str = "/home/cua/pasokon-b2-live-persist.txt";

async fn verify_marker(backend: &DockerBackend, id: SpaceId) {
    let client = backend
        .connect(id)
        .await
        .unwrap_or_else(|e| panic!("connect {id}: {}", e.message));
    let got = client
        .download(MARKER_PATH)
        .await
        .unwrap_or_else(|e| panic!("download {id}: {e}"));
    assert_eq!(
        got.as_ref(),
        MARKER,
        "marker file must survive power changes"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn life_real_desktops_pass_contract_keep_files_and_limits() {
    setup::with_live(|env| async move {
        contract::check_all(&env.backend).await;

        let id = contract::random_space_id();
        let sink: ProgressSink = Arc::new(|_| {});
        env.backend
            .create(
                CreateRequest {
                    id,
                    memory_mb: MEMORY_MB,
                },
                sink.clone(),
            )
            .await
            .unwrap_or_else(|e| panic!("create {id}: {} ({:?})", e.message, e.code));

        let client = env
            .backend
            .connect(id)
            .await
            .unwrap_or_else(|e| panic!("connect {id}: {}", e.message));
        client
            .upload(MARKER_PATH, MARKER, Default::default())
            .await
            .unwrap_or_else(|e| panic!("upload marker: {e}"));
        let got = client
            .download(MARKER_PATH)
            .await
            .unwrap_or_else(|e| panic!("download marker: {e}"));
        assert_eq!(got.as_ref(), MARKER);

        let found = env.backend.list().await.expect("list running desktop");
        let runtime = found
            .iter()
            .find(|space| space.runtime.name == id.container_name())
            .cloned()
            .expect("created desktop must be listed");
        assert_eq!(runtime.runtime.power, Power::Running);
        assert_eq!(runtime.memory_mb, MEMORY_MB);

        let docker = connect_docker().await.expect("connect Docker");
        let inspect = docker
            .inspect_container(&runtime.runtime.runtime_id, None)
            .await
            .expect("inspect created desktop");
        let host = inspect.host_config.expect("HostConfig");
        assert_eq!(host.runtime.as_deref(), Some("runc"));
        assert_eq!(
            host.memory,
            Some((MEMORY_MB * 1024 * 1024) as i64),
            "memory limit must be what we asked"
        );
        let bindings = host.port_bindings.expect("published port bindings");
        let mut published = 0usize;
        for list in bindings.values().flatten() {
            for binding in list {
                published += 1;
                assert_eq!(
                    binding.host_ip.as_deref(),
                    Some("127.0.0.1"),
                    "every published port must be on 127.0.0.1"
                );
            }
        }
        assert!(published > 0, "Cua should publish its desktop port");

        let duplicate = env
            .backend
            .create(
                CreateRequest {
                    id,
                    memory_mb: MEMORY_MB,
                },
                sink.clone(),
            )
            .await
            .expect_err("second create with same id must fail");
        assert_eq!(duplicate.code, ErrorCode::InvalidInput);
        let still_running = env.backend.list().await.expect("list after duplicate");
        assert!(still_running.iter().any(|space| {
            space.runtime.name == id.container_name() && space.runtime.power == Power::Running
        }));
        verify_marker(&env.backend, id).await;

        env.backend.pause(id).await.expect("pause");
        let paused = env.backend.list().await.expect("list paused");
        assert!(paused.iter().any(|space| {
            space.runtime.name == id.container_name() && space.runtime.power == Power::Paused
        }));
        env.backend.start(id).await.expect("start from pause");
        verify_marker(&env.backend, id).await;

        env.backend.stop(id).await.expect("stop");
        let stopped = env.backend.list().await.expect("list stopped");
        assert!(stopped.iter().any(|space| {
            space.runtime.name == id.container_name() && space.runtime.power == Power::Stopped
        }));
        let live = live_spaces(&stopped);
        assert!(
            live.iter()
                .any(|space| space.id == id && space.power == Power::Stopped)
        );
        let memory = env
            .backend
            .memory()
            .await
            .expect("memory while stopped")
            .expect("Docker memory");
        assert!(memory.total_mb > MEMORY_MB);
        env.backend.start(id).await.expect("start from stop");
        verify_marker(&env.backend, id).await;

        env.backend.pause(id).await.expect("pause before stop");
        env.backend.stop(id).await.expect("stop from pause");
        env.backend.start(id).await.expect("start after pause-stop");
        verify_marker(&env.backend, id).await;

        env.backend.delete(id).await.expect("delete desktop");
        let after_delete = env.backend.list().await.expect("list after delete");
        assert!(
            !after_delete
                .iter()
                .any(|space| space.runtime.name == id.container_name())
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn start_after_plain_docker_stop_start_waits_and_connects() {
    setup::with_live(|env| async move {
        let id = contract::random_space_id();
        let sink: ProgressSink = Arc::new(|_| {});
        env.backend
            .create(
                CreateRequest {
                    id,
                    memory_mb: MEMORY_MB,
                },
                sink,
            )
            .await
            .expect("create desktop");
        let listed = env.backend.list().await.expect("list desktop");
        let runtime = listed
            .iter()
            .find(|space| space.runtime.name == id.container_name())
            .cloned()
            .expect("created desktop must be listed");
        for args in [
            vec!["stop", "-t", "10", runtime.runtime.runtime_id.as_str()],
            vec!["start", runtime.runtime.runtime_id.as_str()],
        ] {
            let output = Command::new("docker")
                .args(&args)
                .output()
                .expect("run docker cli");
            assert!(
                output.status.success(),
                "docker {args:?} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        env.backend
            .start(id)
            .await
            .expect("backend start after plain docker stop/start");
        let client = env
            .backend
            .connect(id)
            .await
            .expect("connect after backend start");
        let readiness = client
            .desktop_readiness()
            .await
            .expect("desktop readiness after start");
        assert!(
            readiness.ready,
            "start must wait until the desktop is ready: {}",
            readiness.detail
        );
        env.backend.delete(id).await.expect("delete desktop");
    })
    .await;
}
