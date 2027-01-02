use std::time::Duration;

use cua_spacesd_client::testing::{Fault, FaultProxy};
use pasokon::daemon::{Operation, SpaceStatus};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::support::{Harness, TOKEN, limits, mock_with_token};
use crate::wait::wait_until;

#[tokio::test]
async fn taking_control_does_not_wait_for_a_start() {
    let h = Harness::start().await;
    let mock = mock_with_token(TOKEN).await;
    let proxy = FaultProxy::start(mock.addr).await;
    let id = h.create_remote("Remote", &proxy.url(), TOKEN).await;
    h.hub.set_remote_token(id, None).await.expect("clear token");
    proxy.set(Fault::Blackhole);
    h.hub
        .set_remote_token(id, Some(TOKEN))
        .await
        .expect("set token");
    let start = h.hub.start(id).await.expect("start begins");
    h.hub.take(id).await.expect("take answers");
    assert_eq!(
        h.status(id),
        SpaceStatus::Busy {
            op: Operation::Start,
            detail: None,
        }
    );
    start.wait().await.expect_err("nothing answers");
}

#[tokio::test]
async fn starting_without_a_token_still_waits_for_it() {
    let h = Harness::start().await;
    let mock = mock_with_token(TOKEN).await;
    let id = h.create_remote("Remote", &mock.url(), TOKEN).await;
    let hub = h.reopen(limits()).await;
    let start = hub.start(id).await.expect("start begins");
    let error = start.wait().await.expect_err("there is no token");
    assert_eq!(error.message, "Waiting for its token.");
}

#[tokio::test]
async fn a_computer_where_native_grpc_hangs_comes_back_after_a_restart() {
    let h = Harness::start().await;
    let mock = mock_with_token(TOKEN).await;
    let url = without_native_grpc(mock.addr).await;
    let id = h.create_remote("Remote", &url, TOKEN).await;
    let hub = h.reopen(limits()).await;
    hub.set_remote_token(id, Some(TOKEN))
        .await
        .expect("set token");
    wait_until(
        || async {
            hub.snapshot()
                .spaces
                .iter()
                .any(|view| view.id == id && view.status == SpaceStatus::Running)
                .then_some(())
        },
        Duration::from_secs(5),
    )
    .await;
}

/// Carries gRPC-Web and never answers native gRPC.
async fn without_native_grpc(upstream: std::net::SocketAddr) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let url = format!("http://{}", listener.local_addr().expect("address"));
    tokio::spawn(async move {
        while let Ok((mut client, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut first = vec![0u8; 16 * 1024];
                let read = client.read(&mut first).await.unwrap_or(0);
                if first[..read].starts_with(b"PRI ") {
                    while client.read(&mut first).await.unwrap_or(0) > 0 {}
                    return;
                }
                let Ok(mut server) = TcpStream::connect(upstream).await else {
                    return;
                };
                if server.write_all(&first[..read]).await.is_ok() {
                    let _ = tokio::io::copy_bidirectional(&mut client, &mut server).await;
                }
            });
        }
    });
    url
}
