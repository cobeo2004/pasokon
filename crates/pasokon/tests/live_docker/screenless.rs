use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use cua_spacesd_client::Error as SpacesdError;
use pasokon::backend::cua::DockerBackend;
use pasokon::backend::{CreateRequest, ProgressSink, SpaceBackend};
use pasokon_core::SpaceId;

use crate::{contract, setup};

const MEMORY_MB: u64 = 1024;
const MARKER: &[u8] = b"pasokon-live-screenless-start\n";
const MARKER_PATH: &str = "/home/cua/pasokon-b2d-screenless.txt";

fn in_container(container: &str, script: &str) -> String {
    let output = Command::new("docker")
        .args(["exec", container, "bash", "-c", script])
        .output()
        .expect("run docker exec");
    assert!(
        output.status.success(),
        "docker exec failed for {script:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Stops the desktop and cua-spacesd, moves the X11 socket away, then starts
/// only cua-spacesd. It reads the stale desktop.env and serves without a
/// desktop provider until the container starts again.
fn bring_up_without_desktop(container: &str) {
    in_container(
        container,
        "supervisorctl stop desktop cua-spacesd \
         && rm -f /tmp/.X11-unix/X1 /tmp/.X11-unix/X1-lock /tmp/.X1-lock \
         && supervisorctl start cua-spacesd",
    );
}

async fn wait_for_no_desktop_provider(backend: &DockerBackend, id: SpaceId) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    loop {
        let last = match backend.connect(id).await {
            Ok(client) => match client.desktop_readiness().await {
                Err(SpacesdError::FeatureUnsupported { .. }) => return,
                Err(error) => error.to_string(),
                Ok(readiness) => format!("ready={} detail={}", readiness.ready, readiness.detail),
            },
            Err(error) => format!("connect: {}", error.message),
        };
        assert!(
            tokio::time::Instant::now() < deadline,
            "cua-spacesd did not come up without a desktop: {last}"
        );
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn start_repairs_a_desktop_that_came_up_without_a_screen() {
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
        let client = env.backend.connect(id).await.expect("connect desktop");
        client
            .upload(MARKER_PATH, MARKER, Default::default())
            .await
            .expect("upload marker before the repair");
        let listed = env.backend.list().await.expect("list desktop");
        let runtime = listed
            .iter()
            .find(|space| space.runtime.name == id.container_name())
            .cloned()
            .expect("created desktop must be listed");

        bring_up_without_desktop(&runtime.runtime.runtime_id);
        wait_for_no_desktop_provider(&env.backend, id).await;

        env.backend
            .start(id)
            .await
            .expect("start must repair the screenless desktop");
        let client = env
            .backend
            .connect(id)
            .await
            .expect("connect after repaired start");
        let readiness = client
            .desktop_readiness()
            .await
            .expect("desktop readiness after repaired start");
        assert!(
            readiness.ready,
            "desktop must be ready after repair: {}",
            readiness.detail
        );
        let got = client
            .download(MARKER_PATH)
            .await
            .expect("download marker after repair");
        assert_eq!(got.as_ref(), MARKER, "marker file must survive repair");

        env.backend.delete(id).await.expect("delete desktop");
    })
    .await;
}
