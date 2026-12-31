use std::process::Command;
use std::time::Duration;

use cua_spacesd_client::pb;
use futures_util::SinkExt;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

use crate::http;
use crate::support::{
    self, Harness, OpenMode, assert_closed_page, empty_request_body, open_media_body,
};

const TICKET_MARKER: &str = "EXTERNAL_PRIV_CUA_TICKET_9f3c";
const TYPED_MARKER: &str = "EXTERNAL_PRIV_TYPED_BYTES_7a1e";

#[test]
fn secrets_never_reach_stderr_debug_or_answers() {
    if std::env::var_os("PASOKON_EXTERNAL_PRIVACY_CHILD").is_some() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("runtime");
        runtime.block_on(child_body());
        return;
    }
    let dir = tempfile::tempdir().expect("temp dir");
    let secrets_path = dir.path().join("secrets.txt");
    let executable = std::env::current_exe().expect("current test binary");
    let output = Command::new(executable)
        .arg("--exact")
        .arg("privacy::secrets_never_reach_stderr_debug_or_answers")
        .arg("--nocapture")
        .env("PASOKON_EXTERNAL_PRIVACY_CHILD", "1")
        .env("PASOKON_EXTERNAL_SECRETS_FILE", &secrets_path)
        .env("RUST_LOG", "trace")
        .output()
        .expect("run child test");
    assert!(
        output.status.success(),
        "child failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let secrets = std::fs::read_to_string(&secrets_path).expect("secrets file");
    let secrets: Vec<&str> = secrets.lines().filter(|line| !line.is_empty()).collect();
    assert!(secrets.len() >= 6, "child did not write its secrets");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    for secret in secrets {
        assert!(!stdout.contains(secret), "stdout leaked a secret");
        assert!(!stderr.contains(secret), "stderr leaked a secret");
    }
    assert!(
        !stderr.contains(TICKET_MARKER) && !stderr.contains(TYPED_MARKER),
        "stderr leaked a marker"
    );
}

async fn child_body() {
    let h = Harness::start().await;
    h.state().set_ticket_marker(TICKET_MARKER);
    let (url, _) = h.link(h.id).await;
    let prefix = format!("http://127.0.0.1:{}/", h.port());
    let path = url.strip_prefix(&prefix).expect("url").to_string();
    let nonce = path.strip_prefix("x/").expect("nonce").to_string();
    let response = h.open_link(&format!("/{path}")).await;
    assert_eq!(response.status, 303, "{}", response.text());
    let page = support::page_from_location(response.header("location").unwrap());
    let cua_ticket = h.state().issued_tickets()[0].clone();
    assert!(cua_ticket.contains(TICKET_MARKER));
    let media = h.open_media(&page, pb::SessionPolicy::ViewOnly).await;
    assert!(media.ticket.contains(TICKET_MARKER));
    let url = h.ws_url(&page, &format!("ticket={}", media.ticket));
    let mut request = url.as_str().into_client_request().unwrap();
    request
        .headers_mut()
        .insert("Origin", h.origin().parse().unwrap());
    let (mut socket, _) = tokio_tungstenite::connect_async(request)
        .await
        .expect("connect media");
    socket
        .send(Message::Binary(TYPED_MARKER.as_bytes().to_vec().into()))
        .await
        .expect("send typed bytes");
    let received = h.state().wait_media_received(0, 1).await;
    assert!(matches!(
        &received[0],
        support::media::Received::Binary(bytes) if bytes == TYPED_MARKER.as_bytes()
    ));

    let secrets = [
        nonce.clone(),
        page.sid.clone(),
        page.key.clone(),
        cua_ticket.clone(),
        media.ticket.clone(),
        TYPED_MARKER.to_string(),
    ];
    let responses = vec![
        h.call(
            &page,
            "/cua.env.v1.SystemService/GetCapabilities",
            &empty_request_body(),
            &[("x-cua-env-authorization", "Bearer wrong")],
        )
        .await,
        h.open_link(&format!("/x/{}", "b".repeat(64))).await,
        h.open_link(&format!("/x/{}/watch", "b".repeat(64))).await,
        h.page_get(&page, "missing.txt").await,
    ];
    for response in responses {
        let body = response.text();
        for secret in &secrets {
            assert!(!body.contains(secret), "an answer leaked a secret");
        }
    }
    let closed = h.open_link(&format!("/x/{}", "b".repeat(64))).await;
    assert_closed_page(&closed, 401);
    h.state().set_open_mode(OpenMode::Malformed);
    let bad = h
        .call(
            &page,
            "/cua.env.v1.StreamService/OpenMedia",
            &open_media_body(pb::SessionPolicy::ViewOnly),
            &[],
        )
        .await;
    assert_eq!(bad.status, 502);
    assert!(bad.body.is_empty());
    h.state().set_open_mode(OpenMode::Ok);

    let wrong_origin = http::request(
        h.port(),
        "POST",
        &format!("/x/{}/cua.env.v1.SystemService/GetCapabilities", page.sid),
        &[
            ("Host".to_string(), h.host()),
            ("Origin".to_string(), "http://evil.test".to_string()),
        ],
        b"",
    )
    .await;
    assert_eq!(wrong_origin.status, 403);
    assert!(wrong_origin.body.is_empty());

    let watch_target = format!("/x/{}/watch", page.sid);
    let watch_port = h.port();
    let watch_host = h.host();
    let watch = tokio::spawn(async move {
        http::request(
            watch_port,
            "GET",
            &watch_target,
            &[("Host".to_string(), watch_host)],
            b"",
        )
        .await
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    let epoch = h.take(h.id).await;
    let hand = h.hand_back(h.id, epoch).await;
    assert_eq!(hand.status, 200, "{}", hand.text());
    let watched = tokio::time::timeout(Duration::from_secs(1), watch)
        .await
        .expect("watch answered after hand back")
        .expect("watch task");
    assert_eq!(watched.status, 200);
    assert!(watched.body.is_empty());
    let closed_watch = h.watch(&page.sid).await;
    assert_eq!(closed_watch.status, 401);
    assert!(closed_watch.body.is_empty());

    let file = std::env::var("PASOKON_EXTERNAL_SECRETS_FILE").expect("secrets path");
    std::fs::write(file, secrets.join("\n")).expect("write secrets");
    drop(socket);
    tokio::time::sleep(Duration::from_millis(50)).await;
}
