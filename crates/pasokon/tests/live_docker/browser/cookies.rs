use std::time::Duration;

use pasokon::backend::SpaceBackend;
use pasokon_core::{Limits, SpaceId};
use serde_json::json;
use tempfile::TempDir;

use super::server::{base, start_server, upload_and_start_server};
use super::support::{create_space, evaluate, open_tab};
use crate::setup;
use crate::tools::{self, Deploy, start_daemon, tool_ok};

async fn open_cookie_page(deploy: &Deploy, id: SpaceId) -> String {
    let open = open_tab(deploy, id, &format!("{}/cookie.html", base()), false).await;
    let tab = open["tabId"].as_str().expect("cookie tab").to_string();
    let script = "document.cookie='pasokon_login=kept_login; \
        max-age=31536000; path=/'; \
        document.cookie='pasokon_session=kept_session; path=/'; \
        document.cookie";
    let cookies = evaluate(deploy, id, &tab, script).await;
    let text = cookies["value"].as_str().expect("cookie string");
    assert!(text.contains("pasokon_login=kept_login"), "{text}");
    assert!(text.contains("pasokon_session=kept_session"), "{text}");
    tab
}

async fn assert_cookies(deploy: &Deploy, id: SpaceId, tab: &str, session: bool) {
    let state = tool_ok(deploy, id, "browser_state", json!({"tabId": tab})).await;
    assert_eq!(state["page"]["title"], "Cookie");
    let url = state["page"]["url"].as_str().unwrap_or("");
    assert!(url.ends_with("/cookie.html"));
    let cookies = evaluate(deploy, id, tab, "document.cookie").await;
    let text = cookies["value"].as_str().expect("cookie string");
    assert!(text.contains("pasokon_login=kept_login"), "{text}");
    if session {
        assert!(text.contains("pasokon_session=kept_session"), "{text}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn live_browser_cookies_survive_take_pause_and_stop() {
    setup::with_live(|env| async move {
        let temp = TempDir::new().expect("temp data dir");
        let state_path = temp.path().join("state.json");
        let limits = Limits {
            memory_mb: 2048,
            ..Limits::default()
        };
        let (deploy, hub, server) = start_daemon(&env.backend, &state_path, limits).await;
        let id = create_space(&deploy, "Live Browser Cookies").await;
        let raw = env.backend.connect(id).await.expect("connect desktop");
        upload_and_start_server(&raw).await;
        let tab = open_cookie_page(&deploy, id).await;

        let take = tools::op(
            deploy.port,
            &deploy.operator,
            "POST",
            &format!("/v1/operator/spaces/{id}/take"),
            json!({}),
        )
        .await;
        assert_eq!(take.status, 200, "take: {}", take.text());
        let epoch = take.json()["lease"]["epoch"].as_u64().expect("epoch");
        tokio::time::sleep(Duration::from_secs(370)).await;
        let hand_back = tools::op(
            deploy.port,
            &deploy.operator,
            "POST",
            &format!("/v1/operator/spaces/{id}/hand-back"),
            json!({"epoch": epoch, "note": ""}),
        )
        .await;
        assert_eq!(hand_back.status, 200, "hand back: {}", hand_back.text());
        assert_cookies(&deploy, id, &tab, true).await;

        hub.pause(id, false)
            .await
            .expect("pause")
            .wait()
            .await
            .expect("paused");
        hub.start(id)
            .await
            .expect("start")
            .wait()
            .await
            .expect("started");
        assert_cookies(&deploy, id, &tab, true).await;

        hub.stop(id)
            .await
            .expect("stop")
            .wait()
            .await
            .expect("stopped");
        hub.start(id)
            .await
            .expect("start")
            .wait()
            .await
            .expect("started");
        let raw = env.backend.connect(id).await.expect("connect after stop");
        start_server(&raw).await;
        let open = open_tab(&deploy, id, &format!("{}/cookie.html", base()), false).await;
        let new_tab = open["tabId"].as_str().expect("new cookie tab").to_string();
        let cookies = evaluate(&deploy, id, &new_tab, "document.cookie").await;
        let text = cookies["value"].as_str().expect("cookie string");
        assert!(text.contains("pasokon_login=kept_login"), "{text}");

        server.stop();
        server.wait().await;
        hub.close(Duration::from_secs(2)).await;
    })
    .await;
}
