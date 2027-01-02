use cua_spacesd_client::pb;
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use crate::support::{Harness, Page, close_media_body, media::Received};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn connect_ws(
    h: &Harness,
    page: &Page,
    query: &str,
    origin: Option<&str>,
    extra: &[(&str, &str)],
) -> Result<Socket, tokio_tungstenite::tungstenite::Error> {
    let url = h.ws_url(page, query);
    let mut request = url.as_str().into_client_request()?;
    let headers = request.headers_mut();
    headers.insert("Host", h.host().parse().unwrap());
    if let Some(origin) = origin {
        headers.insert("Origin", origin.parse().unwrap());
    }
    for (name, value) in extra {
        headers.insert(
            tokio_tungstenite::tungstenite::http::HeaderName::from_bytes(name.as_bytes()).unwrap(),
            value.parse().unwrap(),
        );
    }
    let (socket, _) = tokio_tungstenite::connect_async(request).await?;
    Ok(socket)
}

fn http_status(error: tokio_tungstenite::tungstenite::Error) -> u16 {
    match error {
        tokio_tungstenite::tungstenite::Error::Http(response) => response.status().as_u16(),
        other => panic!("expected HTTP error, got {other}"),
    }
}

#[tokio::test]
async fn bytes_cross_both_ways_and_only_websocket_headers_go_to_the_space() {
    let h = Harness::start().await;
    let page = h.open_page_for().await;
    let media = h.open_media(&page, pb::SessionPolicy::ViewOnly).await;
    let query = format!("ticket={}", media.ticket);
    let mut client = connect_ws(
        &h,
        &page,
        &query,
        Some(&h.origin()),
        &[
            ("Cookie", "browser-cookie=1"),
            ("x-cua-env-authorization", &format!("Bearer {}", page.key)),
        ],
    )
    .await
    .expect("connect media");
    h.state().wait_media_connections(1).await;
    assert_eq!(
        h.state().media_target(0),
        format!("/media?ticket={}", media.ticket)
    );
    let headers = h.state().media_headers(0);
    let lookup = |name: &str| {
        headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    };
    let space_host = format!("127.0.0.1:{}", h.space.port);
    assert_eq!(lookup("host"), Some(space_host.as_str()));
    assert_eq!(
        lookup("upgrade").map(str::to_ascii_lowercase),
        Some("websocket".to_string())
    );
    assert!(lookup("connection").is_some());
    assert!(lookup("sec-websocket-key").is_some());
    assert_eq!(lookup("sec-websocket-version"), Some("13"));
    assert!(lookup("origin").is_none(), "Origin must not cross");
    assert!(lookup("cookie").is_none(), "Cookie must not cross");
    assert!(
        lookup("x-cua-env-authorization").is_none(),
        "our page key must not cross"
    );

    client
        .send(Message::Binary(vec![1, 2, 3, 4].into()))
        .await
        .unwrap();
    let received = h.state().wait_media_received(0, 1).await;
    assert_eq!(received[0], Received::Binary(vec![1, 2, 3, 4]));

    h.state().media_send_binary(0, vec![9, 8, 7]);
    let message = tokio::time::timeout(std::time::Duration::from_secs(2), client.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(message, Message::Binary(vec![9, 8, 7].into()));

    client.send(Message::Text("hello".into())).await.unwrap();
    let received = h.state().wait_media_received(0, 2).await;
    assert_eq!(received[1], Received::Text("hello".to_string()));
}

#[tokio::test]
async fn unknown_and_foreign_tickets_are_unauthorized() {
    let h = Harness::start().await;
    let page = h.open_page_for().await;
    let media = h.open_media(&page, pb::SessionPolicy::ViewOnly).await;
    let error = connect_ws(&h, &page, "ticket=unknown", Some(&h.origin()), &[])
        .await
        .expect_err("unknown ticket");
    assert_eq!(http_status(error), 401);
    for query in [
        "ticket=".to_string(),
        format!("ticket={}&extra=1", media.ticket),
        format!("ticket={}&ticket={}", media.ticket, media.ticket),
        format!("ticket={}&", media.ticket),
        "other=1".to_string(),
    ] {
        let error = connect_ws(&h, &page, &query, Some(&h.origin()), &[])
            .await
            .expect_err("bad query");
        assert_eq!(http_status(error), 401, "{query}");
    }
    let other_page = h.open_page_for().await;
    let error = connect_ws(
        &h,
        &other_page,
        &format!("ticket={}", media.ticket),
        Some(&h.origin()),
        &[],
    )
    .await
    .expect_err("foreign ticket");
    assert_eq!(http_status(error), 401);
    assert_eq!(h.state().media_count(), 0);
}

#[tokio::test]
async fn a_fifth_socket_is_refused_and_a_closed_media_ticket_does_not_attach() {
    let h = Harness::start().await;
    let page = h.open_page_for().await;
    let media = h.open_media(&page, pb::SessionPolicy::ViewOnly).await;
    let query = format!("ticket={}", media.ticket);
    let mut sockets = Vec::new();
    for index in 0..4 {
        let socket = connect_ws(&h, &page, &query, Some(&h.origin()), &[])
            .await
            .unwrap_or_else(|error| panic!("socket {index}: {error}"));
        sockets.push(socket);
    }
    h.state().wait_media_connections(4).await;
    let error = connect_ws(&h, &page, &query, Some(&h.origin()), &[])
        .await
        .expect_err("fifth socket");
    assert_eq!(http_status(error), 429);
    assert_eq!(h.state().media_count(), 4);

    let close = h
        .call(
            &page,
            "/cua.env.v1.StreamService/CloseMedia",
            &close_media_body(&media.media_session_id),
            &[],
        )
        .await;
    assert_eq!(close.status, 200, "{}", close.text());
    drop(sockets);
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    let error = connect_ws(&h, &page, &query, Some(&h.origin()), &[])
        .await
        .expect_err("closed media ticket");
    assert_eq!(http_status(error), 401);
}

#[tokio::test]
async fn a_dropped_socket_closes_its_media_session_and_leaves_the_new_one() {
    let h = Harness::start().await;
    let page = h.open_page_for().await;
    let old = h.open_media(&page, pb::SessionPolicy::ViewOnly).await;
    let query = format!("ticket={}", old.ticket);
    let socket = connect_ws(&h, &page, &query, Some(&h.origin()), &[])
        .await
        .expect("first socket");
    h.state().wait_media_connections(1).await;
    assert!(h.state().closes().is_empty());
    drop(socket);
    tokio::time::timeout(
        std::time::Duration::from_secs(2),
        h.state()
            .wait(|state| (!state.closes().is_empty()).then_some(())),
    )
    .await
    .expect("dropped media session closed");
    assert_eq!(h.state().closes(), vec![old.media_session_id.clone()]);

    let error = connect_ws(&h, &page, &query, Some(&h.origin()), &[])
        .await
        .expect_err("ticket of a dropped socket");
    assert_eq!(http_status(error), 401);
    let new = h.open_media(&page, pb::SessionPolicy::ViewOnly).await;
    let query = format!("ticket={}", new.ticket);
    let _socket = connect_ws(&h, &page, &query, Some(&h.origin()), &[])
        .await
        .expect("new socket");
    h.state().wait_media_connections(2).await;
    assert!(h.state().media_open(1));
    assert_eq!(h.state().closes(), vec![old.media_session_id]);
}

#[tokio::test]
async fn a_page_close_media_error_drops_the_ticket_and_hand_back_closes_again() {
    let h = Harness::start().await;
    let epoch = h.take(h.id).await;
    let page = h.open_page_for().await;
    let media = h
        .open_media(&page, pb::SessionPolicy::AllowActivation)
        .await;
    h.state().set_next_close_error(13);
    let response = h
        .call(
            &page,
            "/cua.env.v1.StreamService/CloseMedia",
            &close_media_body(&media.media_session_id),
            &[],
        )
        .await;
    assert_eq!(response.status, 200, "{}", response.text());
    assert!(
        String::from_utf8_lossy(&response.body).contains("grpc-status: 13"),
        "{}",
        response.text()
    );
    assert_eq!(h.state().closes(), vec![media.media_session_id.clone()]);
    let error = connect_ws(
        &h,
        &page,
        &format!("ticket={}", media.ticket),
        Some(&h.origin()),
        &[],
    )
    .await
    .expect_err("closed ticket");
    assert_eq!(http_status(error), 401);
    let hand_back = h.hand_back(h.id, epoch).await;
    assert_eq!(hand_back.status, 200, "{}", hand_back.text());
    let closes = h.state().closes();
    assert_eq!(
        closes
            .iter()
            .filter(|id| *id == &media.media_session_id)
            .count(),
        2,
        "{closes:?}"
    );
}
