use std::time::{Duration, Instant};

use cua_spacesd_client::{Command as CuaCommand, SpacesdClient, UploadOptions};

pub const PORT: u16 = 18765;
const SERVER_PATH: &str = "/home/cua/.pasokon/server.py";
const SERVER_PY: &str = include_str!("server.py");

pub fn base() -> String {
    format!("http://127.0.0.1:{PORT}")
}

async fn server_healthy(raw: &SpacesdClient) -> bool {
    let probe = format!(
        concat!(
            "import urllib.request as u; print(",
            "u.urlopen('http://127.0.0.1:{}/health', timeout=1).status)"
        ),
        PORT
    );
    raw.run(
        CuaCommand::new("python3")
            .arg("-c")
            .arg(probe)
            .timeout(Duration::from_secs(3)),
    )
    .await
    .is_ok_and(|output| output.success())
}

pub async fn start_server(raw: &SpacesdClient) {
    if server_healthy(raw).await {
        return;
    }
    let handle = raw
        .spawn(
            CuaCommand::new("python3")
                .arg("-u")
                .arg(SERVER_PATH)
                .arg(PORT.to_string()),
        )
        .await
        .expect("spawn test server");
    drop(handle);
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        if server_healthy(raw).await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("test server did not become healthy");
}

pub async fn upload_and_start_server(raw: &SpacesdClient) {
    raw.upload(
        SERVER_PATH,
        SERVER_PY,
        UploadOptions {
            create_parents: true,
            run_as: Some("cua".to_string()),
            ..Default::default()
        },
    )
    .await
    .expect("upload test server");
    start_server(raw).await;
}
