use std::sync::Arc;
use std::time::{Duration, Instant};

use cua_spacesd_client::Command;
use pasokon::backend::{CreateRequest, ProgressSink, SpaceBackend};
use pasokon_core::SpaceId;
use serde_json::Value;

use crate::setup;

const TEXT: &str = "héllo 😀\nline 2";

async fn form_window(client: &cua_spacesd_client::SpacesdClient) -> (f64, f64) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Ok(list) = client
            .windows()
            .list_windows(cua_spacesd_client::pb::ListWindowsRequest::default())
            .await
            && let Some(window) = list
                .into_inner()
                .windows
                .into_iter()
                .find(|w| w.title == "CUA Fixture Form")
            && let Some(bounds) = window.bounds
        {
            return (bounds.x, bounds.y);
        }
        assert!(Instant::now() < deadline, "form window did not appear");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn form_log(client: &cua_spacesd_client::SpacesdClient) -> Vec<Value> {
    let bytes = client
        .download_vec("/tmp/cua-fixtures/form.jsonl")
        .await
        .unwrap_or_default();
    String::from_utf8_lossy(&bytes)
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn live_desktop_clipboard_round_trips_and_pastes() {
    setup::with_live(|env| async move {
        let id = SpaceId::parse("b4c1000000000001").expect("space id");
        let sink: ProgressSink = Arc::new(|_| {});
        env.backend
            .create(
                CreateRequest {
                    id,
                    memory_mb: 1024,
                },
                sink,
            )
            .await
            .unwrap_or_else(|error| panic!("create: {}", error.message));
        let client = env
            .backend
            .connect(id)
            .await
            .unwrap_or_else(|error| panic!("connect: {}", error.message));

        client
            .set_clipboard(TEXT)
            .await
            .expect("set clipboard text");
        assert_eq!(
            client.get_clipboard().await.expect("get clipboard text"),
            Some(TEXT.to_string()),
            "clipboard must return the exact text"
        );

        let started = client
            .run(
                Command::new("cua-fixtures")
                    .arg("start")
                    .arg("form")
                    .timeout(Duration::from_secs(20)),
            )
            .await
            .expect("start fixture");
        assert!(
            started.success(),
            "fixture failed: {} {}",
            started.stdout_str(),
            started.stderr_str()
        );
        let (fx, fy) = form_window(&client).await;
        client
            .click(fx + 210.0, fy + 30.0)
            .await
            .expect("click entry");
        let before = form_log(&client).await;
        client
            .hotkey(&["ctrl", "v"])
            .await
            .expect("paste clipboard");
        let deadline = Instant::now() + Duration::from_secs(5);
        let log = loop {
            let log = form_log(&client).await;
            let changed = log.iter().skip(before.len()).any(|event| {
                event["type"] == "entry_changed"
                    && event["text"]
                        .as_str()
                        .is_some_and(|text| !text.is_empty())
            });
            if changed {
                break log;
            }
            assert!(Instant::now() < deadline, "paste did not appear in the form log: {log:?}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        };
        println!("paste log: {log:?}");

        client.set_clipboard("").await.expect("clear clipboard");
        let empty = client.get_clipboard().await.expect("read empty clipboard");
        println!("empty clipboard answer: {empty:?}");
        assert!(
            empty.as_deref().is_none_or(str::is_empty),
            "empty clipboard was {empty:?}"
        );

        let zero = client.set_clipboard("a\0b").await;
        println!("zero byte set answer: {zero:?}");
        if zero.is_ok() {
            let read = client.get_clipboard().await;
            println!("zero byte read answer: {read:?}");
        }

        env.backend.delete(id).await.expect("delete desktop");
    })
    .await;
}
