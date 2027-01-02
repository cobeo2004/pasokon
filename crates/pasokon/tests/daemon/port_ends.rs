//! Ports that must not outlive a shutdown, a failed clean-up or a container that stopped by itself.

use std::sync::Arc;
use std::time::{Duration, Instant};

use pasokon::backend::SpaceBackend;
use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::daemon::{HostPorts, Hub};
use pasokon_core::{CoreError, ErrorCode, SpaceId};
use tempfile::TempDir;

use crate::support::{ManualClock, TestBackend, create_desk, limits, open_with_backend, view};

struct Desk {
    dir: TempDir,
    fake: FakeBackend,
    backend: Arc<TestBackend>,
    hub: Arc<Hub>,
    id: SpaceId,
}

async fn hub_on(dir: &TempDir, backend: &Arc<TestBackend>) -> Arc<Hub> {
    let hub = open_with_backend(
        backend.clone(),
        dir,
        limits(5),
        Arc::new(ManualClock::new(1_000)),
    )
    .await;
    // Nobody listens: lsof finds nothing and ps is never asked.
    hub.set_host_ports(HostPorts::with_limit(
        "/usr/bin/false".into(),
        "/usr/bin/false".into(),
        Duration::from_secs(5),
    ));
    hub
}

async fn desk() -> Desk {
    let dir = TempDir::new().expect("state dir");
    let fake = FakeBackend::new(8_192, 0);
    let backend = Arc::new(TestBackend::new(fake.clone()));
    let hub = hub_on(&dir, &backend).await;
    let id = create_desk(&hub, "Desk").await;
    Desk {
        dir,
        fake,
        backend,
        hub,
        id,
    }
}

async fn free_port() -> u16 {
    loop {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind");
        let port = listener.local_addr().expect("addr").port();
        // Move the number into the allowed range.
        let port = 20_000 + port % 20_000;
        if tokio::net::TcpListener::bind(("127.0.0.1", port))
            .await
            .is_ok()
        {
            return port;
        }
    }
}

fn close_failed() -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, "The port could not be closed.")
}

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn an_open_that_reaches_docker_after_shutdown_began_ends_closed() {
    let d = desk().await;
    let port = free_port().await;
    let hold = d.backend.hold_next(Op::SetHostPort);
    let opening = {
        let (hub, id) = (Arc::clone(&d.hub), d.id);
        tokio::spawn(async move { hub.open_port(id, port).await })
    };
    hold.entered().await;
    let closing = {
        let hub = Arc::clone(&d.hub);
        tokio::spawn(async move { hub.close(Duration::from_secs(5)).await })
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    hold.release();
    let error = opening.await.expect("join").expect_err("refused");
    assert_eq!(error.code, ErrorCode::DaemonNotRunning);
    closing.await.expect("close ends");
    assert_eq!(d.fake.host_port(d.id), None);
}

#[tokio::test]
async fn closing_an_unchecked_port_asks_docker_and_says_when_it_failed() {
    let d = desk().await;
    d.fake
        .set_host_port(d.id, Some(5173))
        .await
        .expect("the port of a killed service");
    // The clean-up of the new service fails once, then the person closes the port.
    d.fake.fail_next(Op::SetHostPort, close_failed());
    let calls = d.fake.host_port_calls().len();
    let hub = hub_on(&d.dir, &d.backend).await;
    until("the clean-up did not run", || {
        d.fake.host_port_calls().len() > calls
    })
    .await;
    assert_eq!(d.fake.host_port(d.id), Some(5173));

    d.fake.fail_next(Op::SetHostPort, close_failed());
    let error = hub.close_port(d.id).await.expect_err("still open");
    assert_eq!(error.message, "The port could not be closed.");
    assert_eq!(hub.close_port(d.id).await, Ok(()));
    assert_eq!(d.fake.host_port(d.id), None);
    // Now it is known to be closed: no more calls.
    let calls = d.fake.host_port_calls().len();
    assert_eq!(hub.close_port(d.id).await, Ok(()));
    assert_eq!(d.fake.host_port_calls().len(), calls);
}

#[tokio::test]
async fn a_container_that_stopped_by_itself_loses_its_port() {
    let d = desk().await;
    let port = free_port().await;
    assert_eq!(d.hub.open_port(d.id, port).await, Ok(()));
    d.fake.stop(d.id).await.expect("docker stop");
    d.hub.refresh().await;
    until("the port is still shown", || {
        view(&d.hub, d.id).host_port.is_none()
    })
    .await;
    assert_eq!(d.fake.host_port(d.id), None);

    d.hub
        .start(d.id)
        .await
        .expect("start")
        .wait()
        .await
        .expect("started");
    assert_eq!(d.hub.open_port(d.id, port).await, Ok(()));
    assert_eq!(d.fake.host_port(d.id), Some(port));
}

#[tokio::test]
async fn a_port_whose_close_failed_in_a_stop_is_closed_when_the_container_runs_again() {
    let d = desk().await;
    let port = free_port().await;
    assert_eq!(d.hub.open_port(d.id, port).await, Ok(()));
    d.fake.fail_next(Op::SetHostPort, close_failed());
    d.hub
        .stop(d.id)
        .await
        .expect("stop")
        .wait()
        .await
        .expect("stopped");
    assert_eq!(d.fake.host_port(d.id), Some(port));
    d.fake.start(d.id).await.expect("docker start");
    d.hub.refresh().await;
    until("the saved port stayed", || d.fake.host_port(d.id).is_none()).await;
}
