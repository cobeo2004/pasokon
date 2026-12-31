use std::time::Duration;

use cua_spacesd_client::pb;

use crate::support::{self, Harness, assert_closed_page, empty_request_body};

#[tokio::test]
async fn stopping_or_deleting_the_space_or_closing_the_daemon_closes_the_page() {
    let h = Harness::start().await;
    let page = h.open_page_for().await;
    let media = h.open_media(&page, pb::SessionPolicy::ViewOnly).await;
    h.hub
        .stop(h.id)
        .await
        .expect("stop starts")
        .wait()
        .await
        .expect("stop finishes");
    tokio::time::timeout(
        Duration::from_secs(2),
        h.state().wait(|state| {
            state
                .closes()
                .contains(&media.media_session_id)
                .then_some(())
        }),
    )
    .await
    .expect("stale media closed");
    let response = h.page_get(&page, "index.html").await;
    assert_closed_page(&response, 401);

    let h = Harness::start().await;
    let page = h.open_page_for().await;
    h.hub
        .delete(h.id)
        .await
        .expect("delete starts")
        .wait()
        .await
        .expect("delete finishes");
    let response = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let response = h.page_get(&page, "index.html").await;
            if response.status == 401 {
                return response;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("page closed after delete");
    assert_closed_page(&response, 401);

    let h = Harness::start().await;
    let page = h.open_page_for().await;
    let media = h.open_media(&page, pb::SessionPolicy::ViewOnly).await;
    h.server.stop();
    tokio::time::timeout(
        Duration::from_secs(2),
        h.state().wait(|state| {
            state
                .closes()
                .contains(&media.media_session_id)
                .then_some(())
        }),
    )
    .await
    .expect("shutdown closed media");
}

#[tokio::test]
async fn twelve_hours_with_a_paused_clock_closes_the_page() {
    let h = Harness::start().await;
    let page = h.open_page_for().await;
    let media = h.open_media(&page, pb::SessionPolicy::ViewOnly).await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(12 * 60 * 60 + 1)).await;
    tokio::time::resume();
    tokio::time::timeout(
        Duration::from_secs(2),
        h.state().wait(|state| {
            state
                .closes()
                .contains(&media.media_session_id)
                .then_some(())
        }),
    )
    .await
    .expect("twelve hour close");
    let response = h.page_get(&page, "index.html").await;
    assert_closed_page(&response, 401);
    let fresh = h.open_page_for().await;
    assert_eq!(h.page_get(&fresh, "index.html").await.status, 200);
}

#[tokio::test]
async fn taking_control_keeps_a_view_only_page() {
    let h = Harness::start().await;
    let page = h.open_page_for().await;
    assert!(page.view_only);
    let media = h.open_media(&page, pb::SessionPolicy::ViewOnly).await;
    let _ = h.take(h.id).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(h.page_get(&page, "index.html").await.status, 200);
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
    let close = h
        .call(
            &page,
            "/cua.env.v1.StreamService/CloseMedia",
            &support::close_media_body(&media.media_session_id),
            &[],
        )
        .await;
    assert_eq!(close.status, 200, "{}", close.text());
}

#[tokio::test]
async fn a_ninth_page_closes_the_first() {
    let h = Harness::start().await;
    let mut pages = Vec::new();
    for _ in 0..9 {
        pages.push(h.open_page_for().await);
    }
    let first = h.page_get(&pages[0], "index.html").await;
    assert_closed_page(&first, 401);
    for page in &pages[1..] {
        let response = h.page_get(page, "index.html").await;
        assert_eq!(response.status, 200, "{}", response.text());
    }
}

#[tokio::test]
async fn the_watch_closes_a_human_page_when_its_lease_moves_or_the_hub_closes() {
    let h = Harness::start().await;
    let epoch = h.take(h.id).await;
    let page = h.open_page_for().await;
    let media = h
        .open_media(&page, pb::SessionPolicy::AllowActivation)
        .await;
    h.hub
        .hand_back(h.id, epoch, None)
        .expect("direct hand back");
    tokio::time::timeout(
        Duration::from_secs(2),
        h.state().wait(|state| {
            state
                .closes()
                .contains(&media.media_session_id)
                .then_some(())
        }),
    )
    .await
    .expect("watch closed media on lease change");
    assert_closed_page(&h.page_get(&page, "index.html").await, 401);

    let h = Harness::start().await;
    let page = h.open_page_for().await;
    let media = h.open_media(&page, pb::SessionPolicy::ViewOnly).await;
    h.hub.close(Duration::from_secs(1)).await;
    tokio::time::timeout(
        Duration::from_secs(2),
        h.state().wait(|state| {
            state
                .closes()
                .contains(&media.media_session_id)
                .then_some(())
        }),
    )
    .await
    .expect("watch closed media when hub closed");
    assert_closed_page(&h.page_get(&page, "index.html").await, 401);
}
