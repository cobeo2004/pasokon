use std::process::Command;
use std::time::Duration;

use pasokon::daemon::SpaceStatus;
use serde_json::json;

use crate::support::{Harness, TOKEN, mock_with_token};
use crate::wait::wait_until;

const WRONG: &str = "REMOTE_PRIV_WRONG_TOKEN_1a2b";
const CHANGED: &str = "REMOTE_PRIV_NEW_TOKEN_3c4d";

#[test]
fn secrets_never_reach_stderr_debug_or_answers() {
    if std::env::var_os("PASOKON_REMOTE_PRIVACY_CHILD").is_some() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("runtime");
        runtime.block_on(child_body());
        return;
    }
    let dir = tempfile::tempdir().expect("temp dir");
    let secrets_path = dir.path().join("secrets.txt");
    let output = Command::new(std::env::current_exe().expect("current test binary"))
        .arg("--exact")
        .arg("privacy::secrets_never_reach_stderr_debug_or_answers")
        .arg("--nocapture")
        .env("PASOKON_REMOTE_PRIVACY_CHILD", "1")
        .env("PASOKON_REMOTE_SECRETS_FILE", &secrets_path)
        .env("RUST_LOG", "trace")
        .env_remove("SSL_CERT_FILE")
        .env_remove("SSL_CERT_DIR")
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
    assert!(secrets.len() >= 5, "child did not write its secrets");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    for secret in secrets {
        assert!(!stdout.contains(secret), "stdout leaked a secret");
        assert!(!stderr.contains(secret), "stderr leaked a secret");
    }
}

async fn child_body() {
    let h = Harness::start().await;
    let mock = mock_with_token(TOKEN).await;
    let address = mock.url();
    let host = "127.0.0.1";

    let create_body = json!({
        "name": "Remote Priv",
        "workspace": null,
        "remote": {"url": address, "token": TOKEN},
    })
    .to_string();
    let created = h.op("POST", "/v1/operator/spaces", &create_body).await;
    assert_eq!(created.status, 200);
    let id = created.json()["spaceId"]
        .as_str()
        .expect("spaceId")
        .to_string();
    let target = format!("/v1/operator/spaces/{id}");

    let other = mock_with_token(TOKEN).await;
    let other_address = other.url();
    let wrong_body = json!({
        "name": "Wrong",
        "workspace": null,
        "remote": {"url": other_address, "token": WRONG},
    })
    .to_string();
    let refused = h.op("POST", "/v1/operator/spaces", &wrong_body).await;
    assert_eq!(refused.status, 400);
    assert_eq!(
        refused.json()["error"]["message"],
        "The computer refused the token."
    );

    let changed = h
        .op(
            "PUT",
            &format!("{target}/token"),
            &json!({"token": CHANGED}).to_string(),
        )
        .await;
    assert_eq!(changed.status, 200);
    let back = h
        .op(
            "PUT",
            &format!("{target}/token"),
            &json!({"token": TOKEN}).to_string(),
        )
        .await;
    assert_eq!(back.status, 200);
    wait_until(
        || async {
            (h.status(pasokon_core::SpaceId::parse(&id).unwrap()) == SpaceStatus::Running)
                .then_some(())
        },
        Duration::from_secs(5),
    )
    .await;

    let answer = h
        .tool(
            "get_screen_size",
            pasokon_core::SpaceId::parse(&id).unwrap(),
            json!({}),
        )
        .await;
    assert_eq!(answer.status, 200);
    let snapshot = h.op("GET", "/v1/operator/snapshot", "").await;
    assert_eq!(snapshot.status, 200);

    let state_text = std::fs::read_to_string(h.state_path()).expect("state file");
    assert!(state_text.contains(&format!("{address}/")));
    assert!(!state_text.contains(TOKEN));
    assert!(!state_text.contains(WRONG));
    assert!(!state_text.contains(CHANGED));

    let daemon_json = json!({
        "port": h.port(),
        "pid": std::process::id(),
        "version": "0.1.0",
        "protocol": 1,
        "token": h.server.agent_token(),
    })
    .to_string();
    std::fs::write(h.dir.path().join("daemon.json"), &daemon_json).expect("daemon.json");
    let written = std::fs::read_to_string(h.dir.path().join("daemon.json")).expect("read back");
    assert!(!written.contains(&address));
    assert!(!written.contains(host));
    assert!(!written.contains(TOKEN));

    for text in [
        created.text(),
        refused.text(),
        changed.text(),
        back.text(),
        answer.text(),
        snapshot.text(),
        written,
    ] {
        assert!(!text.contains(&address), "an answer leaked the address");
        assert!(
            !text.contains(&other_address),
            "an answer leaked the other address"
        );
        assert!(!text.contains(host), "an answer leaked the host");
        assert!(!text.contains(TOKEN), "an answer leaked the token");
        assert!(!text.contains(WRONG), "an answer leaked the wrong token");
        assert!(!text.contains(CHANGED), "an answer leaked the new token");
    }

    let file = std::env::var("PASOKON_REMOTE_SECRETS_FILE").expect("secrets path");
    let secrets = [
        address.clone(),
        format!("{address}/"),
        other_address,
        host.to_string(),
        TOKEN.to_string(),
        WRONG.to_string(),
        CHANGED.to_string(),
    ];
    std::fs::write(file, secrets.join("\n")).expect("write secrets");
}
