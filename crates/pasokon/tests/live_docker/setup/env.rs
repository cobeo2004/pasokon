use std::future::Future;

use pasokon::backend::cua::{CuaHome, DockerBackend};

use super::cleanup::cleanup;
use super::home::live_home;
use super::snapshot::user_cua_snapshot;

/// The live test environment, with a checked private Cua home.
pub struct LiveEnv {
    pub home: CuaHome,
    pub backend: DockerBackend,
}

/// Runs a live test body in a spawned task, then always cleans up this Cua home.
pub async fn with_live<F, Fut>(body: F)
where
    F: FnOnce(LiveEnv) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    let home = live_home();
    let before = user_cua_snapshot();
    let backend = DockerBackend::open(home.clone())
        .unwrap_or_else(|error| panic!("DockerBackend::open failed: {}", error.message));
    let env = LiveEnv {
        home: home.clone(),
        backend,
    };
    let handle = tokio::spawn(async move {
        body(env).await;
    });
    let body_result = handle.await;
    let cleanup_result = cleanup(&home).await;
    let after = user_cua_snapshot();

    if let Err(error) = &cleanup_result {
        eprintln!("live cleanup problem: {error}");
    }
    if before != after {
        eprintln!("~/.cua metadata changed during the live test");
    }

    match body_result {
        Err(join_error) if join_error.is_panic() => {
            std::panic::resume_unwind(join_error.into_panic());
        }
        Err(join_error) => panic!("live test task failed: {join_error}"),
        Ok(()) => {
            if let Err(error) = cleanup_result {
                panic!("live cleanup failed: {error}");
            }
            assert_eq!(after, before, "~/.cua must be unchanged by the live test");
        }
    }
}
