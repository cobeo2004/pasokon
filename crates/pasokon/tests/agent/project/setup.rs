use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::limits_guard::{patient_limits, short_limits};
use super::support::{self, Desk, expect_error, setup};

const SERVER_TAG: &str = "pasokon-dev-server";

fn write_manifest(desk: &Desk, value: Value) {
    let bytes = serde_json::to_vec(&value).expect("manifest json");
    desk.host_write(".pasokon.json", &bytes);
}

fn http_start(port: u16) -> String {
    format!("python3 -m http.server {port} --bind 127.0.0.1")
}

fn expect_invalid_prefix(response: &crate::http::Response, prefix: &str) {
    assert_eq!(response.status, 400, "body: {}", response.text());
    let value = response.json();
    assert_eq!(value["error"]["code"], json!("manifest_invalid"), "{value}");
    let message = value["error"]["message"].as_str().expect("message");
    assert!(message.starts_with(prefix), "{message}");
}

#[tokio::test]
async fn a_whole_setup_runs_commands_and_keeps_a_real_server_running() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let port = support::free_port();
    write_manifest(
        &desk,
        json!({
            "setup": [
                "echo first > first-marker.txt",
                "echo second > second-marker.txt"
            ],
            "start": http_start(port),
            "readyUrl": format!("http://127.0.0.1:{port}/"),
            "previewPort": 4321,
            "credentials": ["API_TOKEN"]
        }),
    );
    let result = desk.tool_ok("project_setup").await;
    assert_eq!(result["ok"], json!(true), "{result}");
    assert_eq!(result["failed"], json!(null));
    assert_eq!(result["sync"]["path"], json!("/workspace"));
    let commands = result["commands"].as_array().expect("commands");
    assert_eq!(commands.len(), 2, "{result}");
    for (index, command) in commands.iter().enumerate() {
        assert_eq!(command["index"], json!(index));
        assert_eq!(command["exitCode"], json!(0));
        assert_eq!(command["signal"], json!(null));
        assert_eq!(command["timedOut"], json!(false));
    }
    assert_eq!(result["server"]["state"], json!("running"));
    assert_eq!(
        result["server"]["url"],
        json!(format!("http://127.0.0.1:{port}/"))
    );
    assert_eq!(result["server"]["exitCode"], json!(null));
    assert_eq!(result["output"], json!(null));
    assert_eq!(result["truncated"], json!(false));
    assert_eq!(result["missingCredentials"], json!(["API_TOKEN"]));
    assert_eq!(desk.guest_read("first-marker.txt"), b"first\n");
    assert_eq!(desk.guest_read("second-marker.txt"), b"second\n");
    assert_eq!(support::http_status(port, "/"), Some(200));
    crate::support::wait_until(
        || async { (support::http_status(port, "/first-marker.txt") == Some(200)).then_some(()) },
        Duration::from_secs(20),
    )
    .await;
    assert_eq!(support::http_status(port, "/first-marker.txt"), Some(200));
    assert_eq!(
        desk.fake.managed_state(SERVER_TAG).map(|state| state.0),
        Some(true)
    );
    let stopped = desk.tool_ok("project_stop").await;
    assert_eq!(stopped["stopped"], json!(true));
}

#[tokio::test]
async fn a_failed_command_stops_setup_and_starts_no_server() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let port = support::free_port();
    write_manifest(
        &desk,
        json!({
            "setup": [
                "printf out-marker; printf err-marker >&2; exit 3",
                "echo never > second.txt"
            ],
            "start": http_start(port),
            "readyUrl": format!("http://127.0.0.1:{port}/")
        }),
    );
    let result = desk.tool_ok("project_setup").await;
    assert_eq!(result["ok"], json!(false), "{result}");
    assert_eq!(result["failed"], json!("setup"));
    assert!(result["sync"].is_object());
    assert_eq!(result["server"], json!(null));
    let commands = result["commands"].as_array().expect("commands");
    assert_eq!(commands.len(), 1, "{result}");
    assert_eq!(commands[0]["index"], json!(0));
    assert_eq!(commands[0]["exitCode"], json!(3));
    assert_eq!(commands[0]["timedOut"], json!(false));
    let output = result["output"].as_str().expect("output");
    assert!(output.contains("out-marker"), "{output}");
    assert!(output.contains("err-marker"), "{output}");
    assert_eq!(result["truncated"], json!(false));
    assert!(!desk.guest_exists("second.txt"));
    assert!(
        desk.fake
            .managed_events()
            .iter()
            .all(|event| !event.contains(SERVER_TAG)),
        "server started: {:?}",
        desk.fake.managed_events()
    );
    assert_eq!(support::http_status(port, "/"), None);
    let stopped = desk.tool_ok("project_stop").await;
    assert_eq!(stopped["stopped"], json!(false));
}

#[tokio::test]
async fn a_command_over_its_time_limit_is_stopped() {
    let _limits = short_limits(|limits| limits.command_each_ms = 500).await;
    let desk = setup().await;
    write_manifest(&desk, json!({"setup": ["exec sleep 60"]}));
    let started = Instant::now();
    let result = desk.tool_ok("project_setup").await;
    let elapsed = started.elapsed();
    assert_eq!(result["ok"], json!(false), "{result}");
    assert_eq!(result["failed"], json!("setup"));
    let commands = result["commands"].as_array().expect("commands");
    assert_eq!(commands.len(), 1, "{result}");
    assert_eq!(commands[0]["timedOut"], json!(true));
    assert_eq!(commands[0]["exitCode"], json!(null));
    assert!(elapsed < Duration::from_secs(20), "took {elapsed:?}");
    let stopped = desk.tool_ok("project_stop").await;
    assert_eq!(stopped["stopped"], json!(false));
}

#[tokio::test]
async fn a_second_setup_stops_the_old_server_before_starting_the_new_one() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let port = support::free_port();
    write_manifest(
        &desk,
        json!({
            "setup": ["echo one > one.txt"],
            "start": http_start(port),
            "readyUrl": format!("http://127.0.0.1:{port}/")
        }),
    );
    let first = desk.tool_ok("project_setup").await;
    assert_eq!(first["ok"], json!(true), "{first}");
    let first_pid = desk.fake.managed_pids(SERVER_TAG)[0];
    write_manifest(
        &desk,
        json!({
            "setup": ["echo two > two.txt"],
            "start": http_start(port),
            "readyUrl": format!("http://127.0.0.1:{port}/")
        }),
    );
    let second = desk.tool_ok("project_setup").await;
    assert_eq!(second["ok"], json!(true), "{second}");
    let pids = desk.fake.managed_pids(SERVER_TAG);
    assert_eq!(pids.len(), 2, "{pids:?}");
    assert_ne!(pids[0], first_pid);
    let events = desk.fake.managed_events();
    let stop_old = events
        .iter()
        .position(|event| event == &format!("signal:{first_pid}:15"))
        .unwrap_or_else(|| panic!("old server was not signalled: {events:?}"));
    let start_new = events
        .iter()
        .position(|event| event == &format!("start:{}:{SERVER_TAG}", pids[0]))
        .unwrap_or_else(|| panic!("new server did not start: {events:?}"));
    assert!(stop_old < start_new, "{events:?}");
    assert_eq!(support::http_status(port, "/"), Some(200));
    assert_eq!(desk.guest_read("two.txt"), b"two\n");
    assert_eq!(desk.tool_ok("project_stop").await["stopped"], json!(true));
}

#[tokio::test]
async fn missing_broken_link_folder_and_large_manifests_copy_nothing() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");

    let response = desk.tool("project_setup").await;
    expect_error(
        &response,
        400,
        "manifest_invalid",
        "This project has no .pasokon.json, so there is nothing to set up. project_sync copies it without one.",
    );
    let response = desk.tool("project_start").await;
    expect_error(
        &response,
        400,
        "manifest_invalid",
        ".pasokon.json has no start command.",
    );

    desk.host_write(".pasokon.json", b"{");
    let response = desk.tool("project_setup").await;
    expect_invalid_prefix(
        &response,
        ".pasokon.json is not valid: The file is not valid JSON (line ",
    );
    let response = desk.tool("project_start").await;
    expect_invalid_prefix(
        &response,
        ".pasokon.json is not valid: The file is not valid JSON (line ",
    );

    write_manifest(&desk, json!({"setup": []}));
    let response = desk.tool("project_setup").await;
    expect_error(
        &response,
        400,
        "manifest_invalid",
        ".pasokon.json is not valid: setup must be a command or a list of 1 to 10 commands.",
    );

    desk.host_remove(".pasokon.json");
    desk.host_symlink(".pasokon.json", "a.txt");
    let response = desk.tool("project_setup").await;
    expect_error(
        &response,
        400,
        "manifest_invalid",
        "The .pasokon.json of this project could not be read.",
    );
    let response = desk.tool("project_start").await;
    expect_error(
        &response,
        400,
        "manifest_invalid",
        "The .pasokon.json of this project could not be read.",
    );
    desk.host_remove(".pasokon.json");

    std::fs::create_dir(desk.host.join(".pasokon.json")).expect("folder manifest");
    let response = desk.tool("project_setup").await;
    expect_error(
        &response,
        400,
        "manifest_invalid",
        "The .pasokon.json of this project could not be read.",
    );
    let response = desk.tool("project_start").await;
    expect_error(
        &response,
        400,
        "manifest_invalid",
        "The .pasokon.json of this project could not be read.",
    );
    std::fs::remove_dir(desk.host.join(".pasokon.json")).expect("remove folder manifest");

    let mut large = b"{\"$schema\":\"".to_vec();
    large.extend(std::iter::repeat_n(b'a', 70_000));
    large.extend_from_slice(b"\"}");
    desk.host_write(".pasokon.json", &large);
    let response = desk.tool("project_setup").await;
    expect_error(
        &response,
        400,
        "manifest_invalid",
        "The .pasokon.json of this project could not be read.",
    );
    let response = desk.tool("project_start").await;
    expect_error(
        &response,
        400,
        "manifest_invalid",
        "The .pasokon.json of this project could not be read.",
    );
    assert_eq!(desk.fake.starts(), 0, "nothing may be copied or run");
    assert!(!desk.guest_exists("a.txt"));
}

#[tokio::test]
async fn setup_without_start_stops_a_server_left_from_before() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let port = support::free_port();
    write_manifest(
        &desk,
        json!({
            "start": http_start(port),
            "readyUrl": format!("http://127.0.0.1:{port}/")
        }),
    );
    let first = desk.tool_ok("project_setup").await;
    assert_eq!(first["ok"], json!(true), "{first}");
    assert_eq!(
        desk.fake.managed_state(SERVER_TAG).map(|state| state.0),
        Some(true)
    );
    write_manifest(&desk, json!({"setup": ["true"]}));
    let second = desk.tool_ok("project_setup").await;
    assert_eq!(second["ok"], json!(true), "{second}");
    assert_eq!(second["server"], json!(null));
    assert_eq!(
        desk.fake.managed_state(SERVER_TAG).map(|state| state.0),
        Some(false)
    );
    assert_eq!(desk.tool_ok("project_stop").await["stopped"], json!(false));
    crate::support::wait_until(
        || async { (desk.fake.active_processes() == 0).then_some(()) },
        Duration::from_secs(20),
    )
    .await;
}

#[tokio::test]
async fn every_end_releases_the_computer_for_the_next_job() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");

    write_manifest(&desk, json!({"setup": ["false"]}));
    let result = desk.tool_ok("project_setup").await;
    assert_eq!(result["failed"], json!("setup"), "{result}");
    desk.sync_ok().await;

    write_manifest(&desk, json!({"start": "exit 4"}));
    let result = desk.tool_ok("project_setup").await;
    assert_eq!(result["failed"], json!("server"), "{result}");
    desk.sync_ok().await;

    desk.host_write(".pasokon.json", b"{");
    let response = desk.tool("project_setup").await;
    expect_invalid_prefix(
        &response,
        ".pasokon.json is not valid: The file is not valid JSON (line ",
    );
    desk.sync_ok().await;

    desk.host_remove(".pasokon.json");
    let response = desk.tool("project_setup").await;
    expect_error(
        &response,
        400,
        "manifest_invalid",
        "This project has no .pasokon.json, so there is nothing to set up. project_sync copies it without one.",
    );
    desk.sync_ok().await;

    assert_eq!(desk.tool_ok("project_stop").await["stopped"], json!(false));
    write_manifest(&desk, json!({"setup": ["true"]}));
    let result = desk.tool_ok("project_setup").await;
    assert_eq!(result["ok"], json!(true), "{result}");
}

#[tokio::test]
async fn take_control_during_the_server_start_kills_it() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let port = support::free_port();
    write_manifest(
        &desk,
        json!({
            "start": http_start(port),
            "readyUrl": format!("http://127.0.0.1:{port}/")
        }),
    );
    let mut hold = desk.fake.hold_start(SERVER_TAG);
    let task = desk.spawn_tool("project_setup", "agent-a");
    hold.wait_entered().await;
    let take = desk.take().await;
    assert_eq!(take.status, 200, "take: {}", take.text());
    let response = task.await.expect("setup task");
    expect_error(&response, 409, "human_in_control", "Human is in control.");
    hold.release();
    crate::support::wait_until(
        || async { (desk.fake.active_processes() == 0).then_some(()) },
        Duration::from_secs(20),
    )
    .await;
    assert_eq!(
        desk.fake.managed_state(SERVER_TAG).map(|state| state.0),
        Some(false)
    );
}

#[tokio::test]
async fn take_control_during_sync_cancels_it_and_leaves_no_process() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    write_manifest(&desk, json!({}));
    let mut hold = desk.fake.hold_op("begin");
    let task = desk.spawn_tool("project_setup", "agent-a");
    hold.wait_entered().await;
    let take = desk.take().await;
    assert_eq!(take.status, 200, "take: {}", take.text());
    let response = task.await.expect("setup task");
    expect_error(&response, 409, "human_in_control", "Human is in control.");
    hold.release();
    crate::support::wait_until(
        || async { (desk.fake.active_processes() == 0).then_some(()) },
        Duration::from_secs(20),
    )
    .await;
    assert_eq!(desk.fake.managed_pids(SERVER_TAG).len(), 0);
    let epoch = desk
        .harness
        .hub
        .snapshot()
        .spaces
        .into_iter()
        .find(|space| space.id == desk.id)
        .expect("space")
        .lease
        .epoch;
    desk.harness
        .hub
        .hand_back(desk.id, epoch, None)
        .expect("hand back");
    desk.sync_ok().await;
}

#[tokio::test]
async fn take_control_during_a_command_cancels_it_and_leaves_no_process() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    write_manifest(
        &desk,
        json!({"setup": ["echo started > started.txt; exec sleep 60"]}),
    );
    let task = desk.spawn_tool("project_setup", "agent-a");
    crate::support::wait_until(
        || async { desk.guest_exists("started.txt").then_some(()) },
        Duration::from_secs(20),
    )
    .await;
    let take = desk.take().await;
    assert_eq!(take.status, 200, "take: {}", take.text());
    let response = task.await.expect("setup task");
    expect_error(&response, 409, "human_in_control", "Human is in control.");
    crate::support::wait_until(
        || async { (desk.fake.active_processes() == 0).then_some(()) },
        Duration::from_secs(20),
    )
    .await;
    assert_eq!(desk.fake.managed_pids(SERVER_TAG).len(), 0);
}

#[tokio::test]
async fn take_control_while_waiting_for_ready_kills_the_ready_step_and_server() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let port = support::free_port();
    write_manifest(
        &desk,
        json!({
            "start": "echo started > server.txt; exec sleep 60",
            "readyUrl": format!("http://127.0.0.1:{port}/")
        }),
    );
    let task = desk.spawn_tool("project_setup", "agent-a");
    crate::support::wait_until(
        || async { desk.guest_exists("server.txt").then_some(()) },
        Duration::from_secs(20),
    )
    .await;
    crate::support::wait_until(
        || async { (desk.fake.active_processes() >= 2).then_some(()) },
        Duration::from_secs(20),
    )
    .await;
    let take = desk.take().await;
    assert_eq!(take.status, 200, "take: {}", take.text());
    let response = task.await.expect("setup task");
    expect_error(&response, 409, "human_in_control", "Human is in control.");
    crate::support::wait_until(
        || async { (desk.fake.active_processes() == 0).then_some(()) },
        Duration::from_secs(20),
    )
    .await;
    assert_eq!(
        desk.fake.managed_state(SERVER_TAG).map(|state| state.0),
        Some(false)
    );
}

#[tokio::test]
async fn a_caller_that_goes_away_during_a_command_kills_it() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    write_manifest(
        &desk,
        json!({"setup": ["echo gone > gone.txt; exec sleep 60"]}),
    );
    let payload = json!({
        "space": {"id": desk.id.to_string()},
        "agent": {"id": "agent-a", "label": "Agent"},
        "args": {}
    })
    .to_string();
    let bytes = crate::http::encode(
        "POST",
        "/v1/agent/tools/project_setup",
        &desk.harness.agent_headers(),
        payload.as_bytes(),
    );
    let stream = crate::http::open_and_send(desk.harness.port(), &bytes).await;
    crate::support::wait_until(
        || async { desk.guest_exists("gone.txt").then_some(()) },
        Duration::from_secs(20),
    )
    .await;
    drop(stream);
    crate::support::wait_until(
        || async { (desk.fake.active_processes() == 0).then_some(()) },
        Duration::from_secs(20),
    )
    .await;
    let stopped = desk.tool("project_stop").await;
    assert_eq!(stopped.status, 200, "body: {}", stopped.text());
}

#[tokio::test]
async fn two_jobs_at_once_are_space_busy_in_both_directions() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    write_manifest(&desk, json!({"setup": ["true"]}));

    let mut hold = desk.fake.hold_op("compare");
    let task = desk.spawn_sync("agent-a");
    hold.wait_entered().await;
    let response = desk.tool("project_setup").await;
    expect_error(&response, 409, "space_busy", "The space is busy.");
    let response = desk.tool("project_stop").await;
    expect_error(&response, 409, "space_busy", "The space is busy.");
    hold.release();
    let response = task.await.expect("sync task");
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(desk.tool_ok("project_stop").await["stopped"], json!(false));

    desk.host_write("b.txt", b"b");
    let mut hold = desk.fake.hold_op("compare");
    let task = desk.spawn_tool("project_setup", "agent-a");
    hold.wait_entered().await;
    let response = desk.tool("project_sync").await;
    expect_error(&response, 409, "space_busy", "The space is busy.");
    let response = desk.tool("project_stop").await;
    expect_error(&response, 409, "space_busy", "The space is busy.");
    let response = desk.tool("project_setup").await;
    expect_error(&response, 409, "space_busy", "The space is busy.");
    hold.release();
    let response = task.await.expect("setup task");
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(response.json()["result"]["ok"], json!(true));
    assert_eq!(desk.tool_ok("project_stop").await["stopped"], json!(false));
}
