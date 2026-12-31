use crate::support::{self, assert_closed_page};

#[tokio::test]
async fn a_nonce_works_once_and_then_shows_the_closed_page() {
    let h = support::Harness::start().await;
    let (url, expires_at) = h.link(h.id).await;
    assert_eq!(expires_at, 1_000_000 + 60_000);
    let path = url
        .strip_prefix(&format!("http://127.0.0.1:{}", h.port()))
        .unwrap();
    assert!(path.starts_with("/x/"));
    assert_eq!(path.len(), "/x/".len() + 64);
    assert!(
        path["/x/".len()..]
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    );
    let first = h.open_link(path).await;
    assert_eq!(first.status, 303, "{}", first.text());
    let second = h.open_link(path).await;
    assert_closed_page(&second, 401);
}

#[tokio::test]
async fn a_nonce_expires_after_sixty_seconds() {
    let h = support::Harness::start().await;
    let (url, expires_at) = h.link(h.id).await;
    assert_eq!(expires_at, 1_060_000);
    let (later_url, _) = h.link(h.id).await;
    h.clock.advance(59_999);
    let path = url
        .strip_prefix(&format!("http://127.0.0.1:{}", h.port()))
        .unwrap();
    let response = h.open_link(path).await;
    assert_eq!(response.status, 303, "{}", response.text());
    h.clock.advance(1);
    let path = later_url
        .strip_prefix(&format!("http://127.0.0.1:{}", h.port()))
        .unwrap();
    let expired = h.open_link(path).await;
    assert_closed_page(&expired, 401);
}

#[tokio::test]
async fn a_nonce_is_refused_after_the_lease_epoch_moves() {
    let h = support::Harness::start().await;
    let (url, _) = h.link(h.id).await;
    let _ = h.take(h.id).await;
    let path = url
        .strip_prefix(&format!("http://127.0.0.1:{}", h.port()))
        .unwrap();
    let response = h.open_link(path).await;
    assert_closed_page(&response, 401);
}

#[tokio::test]
async fn a_33rd_nonce_pushes_out_the_first() {
    let h = support::Harness::start().await;
    let mut links = Vec::new();
    for _ in 0..33 {
        links.push(h.link(h.id).await.0);
    }
    let prefix = format!("http://127.0.0.1:{}", h.port());
    let first = h.open_link(links[0].strip_prefix(&prefix).unwrap()).await;
    assert_closed_page(&first, 401);
    let second = h.open_link(links[1].strip_prefix(&prefix).unwrap()).await;
    assert_eq!(second.status, 303, "{}", second.text());
    let last = h.open_link(links[32].strip_prefix(&prefix).unwrap()).await;
    assert_eq!(last.status, 303, "{}", last.text());
}

#[tokio::test]
async fn a_stopped_space_refuses_a_new_link_with_space_not_running() {
    let h = support::Harness::start().await;
    h.hub
        .stop(h.id)
        .await
        .expect("stop starts")
        .wait()
        .await
        .expect("stop finishes");
    let response = h
        .op(
            "POST",
            &format!("/v1/operator/spaces/{}/external", h.id),
            "{}",
        )
        .await;
    assert_eq!(response.status, 409, "{}", response.text());
    assert_eq!(response.json()["error"]["code"], "space_not_running");
}
