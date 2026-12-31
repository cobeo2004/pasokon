use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use cua_spacesd_client::Command;
use pasokon::backend::{CreateRequest, ProgressSink, SpaceBackend};
use pasokon::daemon::{Hub, RunningServer, Store, SystemClock};
use pasokon_core::{Limits, SpaceId};
use serde_json::json;
use tempfile::TempDir;

use crate::setup;
use crate::viewer_support::{form_window, wait_entry};

const TEXT: &str = "héllo 😀\nline 2";
const DESKTOP_TEXT: &str = "desktop copy ✓\nline end\r";

fn write_script(path: &Path, body: &str) {
    fs::write(path, format!("#!/bin/sh\n{body}\n")).expect("write script");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("chmod script");
}

fn quoted(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "'\\''"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn live_desktop_clipboard_round_trips_and_pastes() {
    setup::with_live(|env| async move {
        let id = crate::contract::random_space_id();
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
        let (_, fx, fy) = form_window(&client).await;
        client
            .click(fx + 210.0, fy + 30.0)
            .await
            .expect("click entry");
        client
            .hotkey(&["ctrl", "v"])
            .await
            .expect("paste clipboard");
        wait_entry(&client, TEXT).await;

        client.set_clipboard("").await.expect("clear clipboard");
        let empty = client.get_clipboard().await.expect("read empty clipboard");
        assert!(
            empty.as_deref().is_none_or(str::is_empty),
            "empty clipboard was {empty:?}"
        );

        client
            .set_clipboard("a\0b")
            .await
            .expect("set zero byte text");
        assert_eq!(
            client.get_clipboard().await.expect("read zero byte text"),
            Some("a\0b".to_string()),
            "Cua keeps a zero byte"
        );

        env.backend.delete(id).await.expect("delete desktop");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn live_clipboard_moves_through_the_daemon_with_script_tools() {
    setup::with_live(|env| async move {
        let temp = TempDir::new().expect("temp dir");
        let bin = temp.path().join("bin");
        fs::create_dir_all(&bin).expect("bin dir");
        let source = temp.path().join("mac.txt");
        let dest = temp.path().join("mac-dest.txt");
        fs::write(&source, TEXT).expect("mac text");
        let read_tool = bin.join("pbpaste");
        let write_tool = bin.join("pbcopy");
        write_script(&read_tool, &format!("/bin/cat {}", quoted(&source)));
        write_script(&write_tool, &format!("/bin/cat > {}", quoted(&dest)));

        let hub = Hub::open(
            Arc::new(env.backend.clone()),
            Store::new(temp.path().join("state.json")),
            Limits {
                memory_mb: 1024,
                ..Limits::default()
            },
            Arc::new(SystemClock::new()),
        )
        .await
        .expect("open hub");
        let server = RunningServer::start_with_clipboard(
            Arc::clone(&hub),
            read_tool,
            write_tool,
            Duration::from_secs(5),
        )
        .await
        .expect("start server");
        let deploy = crate::tools::Deploy {
            port: server.port(),
            operator: server.operator_token().to_string(),
            agent: server.agent_token().to_string(),
        };
        let created = crate::tools::op(
            deploy.port,
            &deploy.operator,
            "POST",
            "/v1/operator/spaces",
            json!({"name": "Live Clipboard", "workspace": null}),
        )
        .await;
        assert_eq!(created.status, 200, "create: {}", created.text());
        let id =
            SpaceId::parse(created.json()["spaceId"].as_str().expect("spaceId")).expect("space id");
        crate::tools::wait_space(&deploy, id, "running").await;
        let raw = env.backend.connect(id).await.expect("raw connect");

        let take = crate::tools::op(
            deploy.port,
            &deploy.operator,
            "POST",
            &format!("/v1/operator/spaces/{id}/take"),
            json!({}),
        )
        .await;
        assert_eq!(take.status, 200, "take: {}", take.text());

        let sent = crate::tools::op(
            deploy.port,
            &deploy.operator,
            "POST",
            &format!("/v1/operator/spaces/{id}/clipboard/send"),
            json!({}),
        )
        .await;
        assert_eq!(sent.status, 200, "send: {}", sent.text());
        assert_eq!(sent.json(), json!({"bytes": TEXT.len() as u64}));
        assert_eq!(
            raw.get_clipboard().await.expect("desktop clipboard"),
            Some(TEXT.to_string())
        );

        let started = raw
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
        let (_, fx, fy) = form_window(&raw).await;
        raw.click(fx + 210.0, fy + 30.0).await.expect("click entry");
        raw.hotkey(&["ctrl", "v"]).await.expect("paste clipboard");
        wait_entry(&raw, TEXT).await;

        raw.set_clipboard(DESKTOP_TEXT)
            .await
            .expect("copy on desktop");
        let fetched = crate::tools::op(
            deploy.port,
            &deploy.operator,
            "POST",
            &format!("/v1/operator/spaces/{id}/clipboard/fetch"),
            json!({}),
        )
        .await;
        assert_eq!(fetched.status, 200, "fetch: {}", fetched.text());
        assert_eq!(fetched.json(), json!({"bytes": DESKTOP_TEXT.len() as u64}));
        assert_eq!(fs::read_to_string(&dest).expect("mac dest"), DESKTOP_TEXT);

        env.backend.delete(id).await.expect("delete desktop");
        drop(server);
    })
    .await;
}
