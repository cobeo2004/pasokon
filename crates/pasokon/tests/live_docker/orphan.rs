use std::sync::Arc;
use std::time::Duration;

use pasokon::backend::cua::DockerBackend;
use pasokon::backend::{CreateRequest, ProgressSink, SpaceBackend};
use pasokon_core::{ErrorCode, State, reconcile};

use crate::{contract, setup};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn orphan_container_is_listed_reconciled_and_deleted_after_registry_loss() {
    setup::with_live(|env| async move {
        let id = contract::random_space_id();
        let sink: ProgressSink = Arc::new(|_| {});
        env.backend
            .create(
                CreateRequest {
                    id,
                    memory_mb: 1024,
                },
                sink.clone(),
            )
            .await
            .expect("create desktop for orphan test");
        let setup::LiveEnv { home, backend } = env;
        drop(backend);

        let registry = setup::open_cua(&home);
        let spaces = registry.spaces();
        let listed = spaces.list().await.expect("list Cua Spaces");
        let info = listed
            .into_iter()
            .find(|space| space.name == id.container_name())
            .expect("created Space must be in Cua registry");
        spaces
            .remove(info.id)
            .await
            .expect("remove Space from Cua registry");
        drop(registry);

        let backend = DockerBackend::open(home.clone()).expect("reopen backend");
        let found = backend.list().await.expect("list after registry loss");
        let runtime = found
            .iter()
            .find(|space| space.runtime.name == id.container_name())
            .cloned()
            .expect("container must still be listed");
        assert_eq!(runtime.runtime.power, pasokon_core::Power::Running);

        let state = State::new();
        let runtimes: Vec<pasokon_core::Runtime> =
            found.iter().map(|space| space.runtime.clone()).collect();
        let result = reconcile(&state, &runtimes);
        assert!(result.missing.is_empty());
        assert!(
            result
                .orphans
                .iter()
                .any(|orphan| orphan.name == id.container_name())
        );

        backend
            .delete(id)
            .await
            .expect("delete orphan container without registry entry");
        let after = backend.list().await.expect("list after orphan delete");
        assert!(
            !after
                .iter()
                .any(|space| space.runtime.name == id.container_name())
        );
        let names = setup::container_names().await;
        assert!(
            !names.iter().any(|name| name == &id.container_name()),
            "orphan delete must remove the Docker container itself"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn cancel_create_at_0_5_20_ms_returns_cancelled_and_leaves_no_container() {
    setup::with_live(|env| async move {
        let backend = Arc::new(env.backend);
        for wait_ms in [0u64, 5, 20] {
            let id = contract::random_space_id();
            let sink: ProgressSink = Arc::new(|_| {});
            let task_backend = backend.clone();
            let create = tokio::spawn(async move {
                task_backend
                    .create(
                        CreateRequest {
                            id,
                            memory_mb: 1024,
                        },
                        sink,
                    )
                    .await
            });
            tokio::task::yield_now().await;
            if wait_ms > 0 {
                tokio::time::sleep(Duration::from_millis(wait_ms)).await;
            }
            backend.cancel_create(id).await.expect("cancel_create");
            let result = tokio::time::timeout(Duration::from_secs(120), create)
                .await
                .expect("create did not finish after cancel")
                .expect("create task panicked");
            let error = result.expect_err("cancelled create must fail");
            assert_eq!(error.code, ErrorCode::BackendFailed);
            assert_eq!(error.message, "The create was cancelled.");
            let listed = backend.list().await.expect("list after cancel");
            assert!(
                !listed
                    .iter()
                    .any(|space| space.runtime.name == id.container_name())
            );
            let names = setup::container_names().await;
            assert!(
                !names.iter().any(|name| name == &id.container_name()),
                "cancelled create {wait_ms} ms in must leave no container"
            );
        }
    })
    .await;
}
