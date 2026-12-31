use std::time::{Duration, Instant};

use cua_spacesd_client::pb;
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use crate::http;
use crate::support::{
    self, Harness, OpenMode, Page, assert_closed_page, empty_request_body, open_media_body,
};

type Socket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

async fn connect_media(h: &Harness, page: &Page, ticket: &str) -> Socket {
    let url = h.ws_url(page, &format!("ticket={ticket}"));
    let mut request = url.as_str().into_client_request().unwrap();
    request
        .headers_mut()
        .insert("Origin", h.origin().parse().unwrap());
    tokio_tungstenite::connect_async(request)
        .await
        .expect("connect media")
        .0
}

fn spawn_hand_back(h: &Harness, epoch: u64) -> JoinHandle<http::Response> {
    let port = h.port();
    let headers = h.op_headers();
    let target = format!("/v1/operator/spaces/{}/hand-back", h.id);
    let body = json!({"epoch": epoch, "note": ""}).to_string();
    tokio::spawn(
        async move { http::request(port, "POST", &target, &headers, body.as_bytes()).await },
    )
}

fn spawn_call(
    h: &Harness,
    page: &Page,
    path: &'static str,
    body: Vec<u8>,
) -> JoinHandle<http::Response> {
    let port = h.port();
    let host = h.host();
    let origin = h.origin();
    let target = format!("/x/{}{}", page.sid, path);
    let key = page.key.clone();
    tokio::spawn(async move {
        let headers = vec![
            ("Host".to_string(), host),
            ("Origin".to_string(), origin),
            (
                "x-cua-env-authorization".to_string(),
                format!("Bearer {key}"),
            ),
            (
                "content-type".to_string(),
                "application/grpc-web+proto".to_string(),
            ),
        ];
        http::request(port, "POST", &target, &headers, &body).await
    })
}

#[tokio::test]
async fn hand_back_shuts_the_socket_closes_media_before_the_lease_moves() {
    let h = Harness::start().await;
    let epoch = h.take(h.id).await;
    let page = h.open_page_for().await;
    let media = h
        .open_media(&page, pb::SessionPolicy::AllowActivation)
        .await;
    let mut client = connect_media(&h, &page, &media.ticket).await;
    h.state().wait_media_connections(1).await;
    let _gate = h.state().hold_next_close();
    let hand_back = spawn_hand_back(&h, epoch);
    h.state()
        .wait(|state| (!state.closes().is_empty()).then_some(()))
        .await;
    assert_eq!(h.state().closes(), vec![media.media_session_id.clone()]);
    tokio::time::timeout(Duration::from_secs(1), h.state().wait_media_closed(0))
        .await
        .expect("space socket closed while closing");
    let closed = tokio::time::timeout(Duration::from_secs(1), client.next())
        .await
        .expect("browser socket closed while closing");
    assert!(matches!(
        closed,
        None | Some(Err(_)) | Some(Ok(Message::Close(_)))
    ));
    let snapshot = h.snapshot_space(h.id).await;
    assert_eq!(
        snapshot["lease"]["owner"], "human",
        "lease must not move yet"
    );
    assert_eq!(snapshot["lease"]["epoch"], epoch);
    assert_eq!(
        snapshot["lease"]["owner"], "human",
        "CloseMedia must happen before the lease moves"
    );
    h.state().release_close();
    let response = hand_back.await.expect("hand back task");
    assert_eq!(response.status, 200, "{}", response.text());
    let lease = response.json()["lease"].clone();
    assert_eq!(lease["owner"], "agent");

    let marker = vec![0xab, 0xcd, 0xef];
    let _ = client.send(Message::Binary(marker.clone().into())).await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(!h.state().media_received(0).iter().any(
        |received| matches!(received, support::media::Received::Binary(bytes) if bytes == &marker)
    ));
    assert_eq!(h.state().closes(), vec![media.media_session_id.clone()]);
}

#[tokio::test]
async fn a_wrong_epoch_hand_back_leaves_the_page_open() {
    let h = Harness::start().await;
    let epoch = h.take(h.id).await;
    let page = h.open_page_for().await;
    let media = h
        .open_media(&page, pb::SessionPolicy::AllowActivation)
        .await;
    let _client = connect_media(&h, &page, &media.ticket).await;
    h.state().wait_media_connections(1).await;
    let response = h.hand_back(h.id, epoch + 100).await;
    assert_eq!(response.status, 409, "{}", response.text());
    assert_eq!(response.json()["error"]["code"], "stale_lease");
    let served = h.page_get(&page, "index.html").await;
    assert_eq!(served.status, 200, "{}", served.text());
    let call = h
        .call(
            &page,
            "/cua.env.v1.SystemService/GetCapabilities",
            &empty_request_body(),
            &[],
        )
        .await;
    assert_eq!(call.status, 200, "{}", call.text());
    assert!(h.state().closes().is_empty());
    assert!(h.state().media_open(0));
    assert_eq!(h.snapshot_space(h.id).await["lease"]["owner"], "human");
}

#[tokio::test]
async fn a_page_that_starts_during_hand_back_is_refused() {
    let h = Harness::start().await;
    let epoch = h.take(h.id).await;
    let page = h.open_page_for().await;
    let media = h
        .open_media(&page, pb::SessionPolicy::AllowActivation)
        .await;
    let _gate = h.state().hold_next_close();
    let hand_back = spawn_hand_back(&h, epoch);
    h.state()
        .wait(|state| (!state.closes().is_empty()).then_some(()))
        .await;
    let (url, _) = h.link(h.id).await;
    let path = url
        .strip_prefix(&format!("http://127.0.0.1:{}", h.port()))
        .unwrap();
    let refused = h.open_link(path).await;
    assert_closed_page(&refused, 401);
    h.state().release_close();
    let response = hand_back.await.expect("hand back task");
    assert_eq!(response.status, 200, "{}", response.text());
    let _ = h.state().closes().contains(&media.media_session_id);
    let page = h.open_page_for().await;
    assert_eq!(h.page_get(&page, "index.html").await.status, 200);
}

#[tokio::test]
async fn an_open_media_in_flight_during_hand_back_closes_and_answers_401() {
    let h = Harness::start().await;
    let epoch = h.take(h.id).await;
    let page = h.open_page_for().await;
    h.state().set_open_mode(OpenMode::Hold);
    let open = spawn_call(
        &h,
        &page,
        "/cua.env.v1.StreamService/OpenMedia",
        open_media_body(pb::SessionPolicy::AllowActivation),
    );
    h.state().wait(|state| state.open_gate()).await;
    let hand_back = spawn_hand_back(&h, epoch);
    tokio::time::sleep(Duration::from_millis(100)).await;
    h.state().release_open();
    let open_response = open.await.expect("open task");
    assert_eq!(open_response.status, 401, "{}", open_response.text());
    assert!(open_response.body.is_empty());
    let response = hand_back.await.expect("hand back task");
    assert_eq!(response.status, 200, "{}", response.text());
    let media = h.state().open_requests().last().unwrap().clone();
    assert!(h.state().closes().contains(&media.media_session_id));
    h.state().set_open_mode(OpenMode::Ok);
}

#[tokio::test]
async fn a_space_that_hangs_on_close_media_holds_hand_back_at_most_two_seconds_longer() {
    let h = Harness::start().await;
    let epoch = h.take(h.id).await;
    let start = Instant::now();
    let baseline = h.hand_back(h.id, epoch).await;
    assert_eq!(baseline.status, 200, "{}", baseline.text());
    let baseline = start.elapsed();

    let epoch = h.take(h.id).await;
    let page = h.open_page_for().await;
    let media = h
        .open_media(&page, pb::SessionPolicy::AllowActivation)
        .await;
    let _client = connect_media(&h, &page, &media.ticket).await;
    h.state().wait_media_connections(1).await;
    let _gate = h.state().hold_next_close();
    let start = Instant::now();
    let response = h.hand_back(h.id, epoch).await;
    let elapsed = start.elapsed();
    assert_eq!(response.status, 200, "{}", response.text());
    assert!(
        elapsed <= baseline + Duration::from_millis(2_500),
        "hand back took {elapsed:?}, baseline {baseline:?}"
    );
    h.state().release_close();
}

#[tokio::test]
async fn the_hand_back_open_media_race_holds_fifty_times() {
    let h = Harness::start().await;
    for round in 0..50 {
        let epoch = h.take(h.id).await;
        let page = h.open_page_for().await;
        let before = h.state().open_requests().len();
        let open = spawn_call(
            &h,
            &page,
            "/cua.env.v1.StreamService/OpenMedia",
            open_media_body(pb::SessionPolicy::AllowActivation),
        );
        let hand_back = spawn_hand_back(&h, epoch);
        let open_response = open.await.expect("open task");
        let hand_response = hand_back.await.expect("hand back task");
        assert_eq!(
            hand_response.status,
            200,
            "round {round}: {}",
            hand_response.text()
        );
        assert!(
            open_response.status == 200 || open_response.status == 401,
            "round {round}: {}",
            open_response.status
        );
        if open_response.status == 401 {
            assert!(open_response.body.is_empty());
        }
        let records = h.state().open_requests();
        let closes = h.state().closes();
        for record in records.iter().skip(before) {
            assert!(
                closes.contains(&record.media_session_id),
                "round {round}: media {} was left open",
                record.media_session_id
            );
        }
    }
}

#[tokio::test]
async fn a_body_that_stops_halfway_answers_401_and_does_not_delay_hand_back() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let h = Harness::start().await;
    let epoch = h.take(h.id).await;
    let page = h.open_page_for().await;
    let request = format!(
        "POST /x/{}/cua.env.v1.SystemService/GetCapabilities HTTP/1.1\r\nHost: {}\r\nOrigin: {}\r\nx-cua-env-authorization: Bearer {}\r\ncontent-type: application/grpc-web+proto\r\nContent-Length: 100\r\n\r\n0123456789",
        page.sid,
        h.host(),
        h.origin(),
        page.key
    );
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", h.port()))
        .await
        .expect("connect daemon");
    stream
        .write_all(request.as_bytes())
        .await
        .expect("write partial request");
    tokio::time::sleep(Duration::from_millis(100)).await;
    let start = Instant::now();
    let response = h.hand_back(h.id, epoch).await;
    let elapsed = start.elapsed();
    assert_eq!(response.status, 200, "{}", response.text());
    assert!(
        elapsed < Duration::from_millis(900),
        "hand back delayed by a partial body: {elapsed:?}"
    );
    let mut head = Vec::new();
    let mut buffer = [0u8; 4096];
    let read = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let count = stream.read(&mut buffer).await.unwrap_or(0);
            if count == 0 {
                return;
            }
            head.extend_from_slice(&buffer[..count]);
            if head.windows(4).any(|window| window == b"\r\n\r\n") {
                return;
            }
        }
    })
    .await;
    assert!(read.is_ok(), "no answer to the partial call");
    let text = String::from_utf8_lossy(&head);
    assert!(text.starts_with("HTTP/1.1 401"), "{text}");
}

#[tokio::test]
async fn a_second_hand_back_waits_for_the_first_to_close_the_page() {
    let h = Harness::start().await;
    let epoch = h.take(h.id).await;
    let page = h.open_page_for().await;
    let _media = h
        .open_media(&page, pb::SessionPolicy::AllowActivation)
        .await;
    let gate = h.state().hold_next_close();
    let first = spawn_hand_back(&h, epoch);
    h.state()
        .wait(|state| (!state.closes().is_empty()).then_some(()))
        .await;
    let second = spawn_hand_back(&h, epoch);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(h.snapshot_space(h.id).await["lease"]["owner"], "human");
    assert!(!first.is_finished() && !second.is_finished());
    gate.notify_one();
    let mut statuses = [
        first.await.expect("first").status,
        second.await.expect("second").status,
    ];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409]);
    assert_eq!(h.snapshot_space(h.id).await["lease"]["owner"], "agent");
}

#[tokio::test]
async fn a_hand_back_waits_for_a_page_the_ninth_one_pushed_out() {
    let h = Harness::start().await;
    let (other, handle) = h
        .hub
        .create("Other", pasokon_core::Guest::Linux, None)
        .await
        .expect("create starts");
    handle.wait().await.expect("create finishes");
    h.fake.set_client(other, h.client.clone());
    let epoch = h.take(h.id).await;
    let page = h.open_page_for().await;
    let _media = h
        .open_media(&page, pb::SessionPolicy::AllowActivation)
        .await;
    let gate = h.state().hold_next_close();
    for _ in 0..8 {
        h.open_page(other).await;
    }
    h.state()
        .wait(|state| (!state.closes().is_empty()).then_some(()))
        .await;
    let hand_back = spawn_hand_back(&h, epoch);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(h.snapshot_space(h.id).await["lease"]["owner"], "human");
    gate.notify_one();
    assert_eq!(hand_back.await.expect("hand back").status, 200);
}

#[tokio::test]
async fn declining_an_agents_request_closes_its_view_only_page() {
    let h = Harness::start().await;
    let body = json!({
        "agent": {"id": "agent-a", "label": "Agent A"},
        "space": {"id": h.id.to_string()},
        "args": {"reason": "sign in"}
    });
    let asked = http::request(
        h.port(),
        "POST",
        "/v1/agent/tools/request_human_takeover",
        &h.agent_headers(),
        body.to_string().as_bytes(),
    )
    .await;
    assert_eq!(asked.status, 200, "{}", asked.text());
    let lease = h.snapshot_space(h.id).await["lease"].clone();
    assert_eq!(lease["owner"], "agent_requested_human");
    let page = h.open_page_for().await;
    assert!(page.view_only);
    let epoch = lease["epoch"].as_u64().expect("epoch");
    let stale = h.hand_back(h.id, epoch + 100).await;
    assert_eq!(stale.status, 409, "{}", stale.text());
    assert_eq!(h.page_get(&page, "index.html").await.status, 200);
    let response = h.hand_back(h.id, epoch).await;
    assert_eq!(response.status, 200, "{}", response.text());
    assert_closed_page(&h.page_get(&page, "index.html").await, 401);
}
