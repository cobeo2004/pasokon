use std::time::{Duration, Instant};

use pasokon_core::{DockerMemory, Limits, SpaceId, StartGate};

use crate::fake_docker::{DockerConfig, FakeDocker, ImageReply, hung_docker};
use crate::fake_service::FakeService;
use crate::support::{TestEnv, VERSION, check, json_output, stderr_text, stdout_text};

#[test]
fn docker_missing_fails_and_skips_memory_and_image() {
    let env = TestEnv::new();
    env.link_current_exe();
    let service = FakeService::start();
    env.write_info(service.port, std::process::id(), VERSION, "TOKEN");
    let output = env.run(&["doctor", "--json"]);
    assert_eq!(output.status.code(), Some(1));
    let value = json_output(&output);
    assert_eq!(value["ok"], false);
    assert_eq!(
        check(&value, "docker")["detail"],
        "Docker is not running. Start Docker and try again."
    );
    assert_eq!(check(&value, "docker")["status"], "failed");
    for id in ["memory", "image"] {
        assert_eq!(check(&value, id)["status"], "skipped");
        assert_eq!(check(&value, id)["detail"], "Docker has to run first.");
        assert_eq!(check(&value, id)["command"], serde_json::Value::Null);
    }
    let plain = stdout_text(&env.run(&["doctor"]));
    assert!(
        plain.contains("fix       Docker: Docker is not running. Start Docker and try again.\n")
    );
    assert!(plain.contains("skipped   Docker memory: Docker has to run first.\n"));
}

#[test]
fn hung_docker_ends_within_twelve_seconds() {
    let mut env = TestEnv::new();
    env.link_current_exe();
    env.docker_host = hung_docker(&env.root.join("hung.sock"));
    let started = Instant::now();
    let output = env.run_within(&["doctor", "--json"], Duration::from_secs(12));
    let elapsed = started.elapsed();
    assert!(elapsed < Duration::from_secs(12), "took {elapsed:?}");
    assert_eq!(output.status.code(), Some(1));
    let value = json_output(&output);
    assert_eq!(check(&value, "docker")["status"], "failed");
    assert_eq!(
        check(&value, "docker")["detail"],
        "Docker did not answer in time."
    );
    assert_eq!(check(&value, "memory")["status"], "skipped");
    assert_eq!(check(&value, "image")["status"], "skipped");
}

#[test]
fn memory_is_ok_exactly_when_the_start_gate_lets_a_first_computer_start() {
    for total_mb in [2048, 2559, 2560] {
        let mut env = TestEnv::new();
        env.link_current_exe();
        let docker = FakeDocker::start(
            &env.root.join("docker.sock"),
            DockerConfig {
                mem_total: Some(total_mb * 1024 * 1024),
                image: ImageReply::Present,
            },
        );
        env.docker_host = docker.host.clone();
        let value = json_output(&env.run(&["doctor", "--json"]));
        let starts = StartGate::default()
            .reserve(
                SpaceId::from_bytes([1; 8]),
                &[],
                Some(DockerMemory {
                    total_mb,
                    used_by_others_mb: 0,
                }),
                &Limits::default(),
            )
            .is_ok();
        let status = if starts { "ok" } else { "failed" };
        assert_eq!(check(&value, "memory")["status"], status, "{total_mb} MB");
    }
}

#[test]
fn low_memory_fails_with_the_needed_amount() {
    let mut env = TestEnv::new();
    env.link_current_exe();
    let docker = FakeDocker::start(
        &env.root.join("docker.sock"),
        DockerConfig {
            mem_total: Some(1024 * 1024 * 1024),
            image: ImageReply::Present,
        },
    );
    let service = FakeService::start();
    env.write_info(service.port, std::process::id(), VERSION, "TOKEN");
    env.docker_host = docker.host.clone();
    let output = env.run(&["doctor", "--json"]);
    assert_eq!(output.status.code(), Some(1));
    let value = json_output(&output);
    assert_eq!(value["ok"], false);
    let memory = check(&value, "memory");
    assert_eq!(memory["status"], "failed");
    assert_eq!(
        memory["detail"],
        "Docker has 1024 MB of memory. A computer needs 2560 MB. Give Docker more memory in its settings."
    );
    assert_eq!(memory["command"], serde_json::Value::Null);
    let plain = stdout_text(&env.run(&["doctor"]));
    assert!(plain.contains(
        "fix       Docker memory: Docker has 1024 MB of memory. A computer needs 2560 MB. Give Docker more memory in its settings.\n"
    ));
}

#[test]
fn another_program_first_on_path_fails_without_printing_a_path() {
    let mut env = TestEnv::new();
    let first = env.root.join("first");
    env.make_executable(&first.join("pasokon"), "#!/bin/sh\nexit 0\n");
    env.link_current_exe();
    env.path = format!("{}:{}", first.to_string_lossy(), env.bin.to_string_lossy());
    let docker = FakeDocker::start(&env.root.join("docker.sock"), DockerConfig::default());
    let service = FakeService::start();
    env.write_info(service.port, std::process::id(), VERSION, "TOKEN");
    env.docker_host = docker.host.clone();
    let output = env.run(&["doctor", "--json"]);
    assert_eq!(output.status.code(), Some(1));
    let value = json_output(&output);
    assert_eq!(check(&value, "path")["status"], "failed");
    assert_eq!(
        check(&value, "path")["detail"],
        "Your terminal finds another pasokon program first."
    );
    let all = stdout_text(&output) + &stderr_text(&output);
    assert!(!all.contains(&first.to_string_lossy().to_string()));
    assert!(!all.contains("/pasokon"));
}

#[test]
fn no_program_on_path_fails_without_printing_anything_about_path() {
    let mut env = TestEnv::new();
    let empty = env.root.join("empty");
    std::fs::create_dir_all(&empty).expect("empty");
    env.path = empty.to_string_lossy().into_owned();
    let docker = FakeDocker::start(&env.root.join("docker.sock"), DockerConfig::default());
    let service = FakeService::start();
    env.write_info(service.port, std::process::id(), VERSION, "TOKEN");
    env.docker_host = docker.host.clone();
    let output = env.run(&["doctor", "--json"]);
    assert_eq!(output.status.code(), Some(1));
    let value = json_output(&output);
    assert_eq!(check(&value, "path")["status"], "failed");
    assert_eq!(
        check(&value, "path")["detail"],
        "Your terminal can't find the pasokon command."
    );
    assert!(!stdout_text(&output).contains(&empty.to_string_lossy().to_string()));
}

#[test]
fn service_not_running_and_wrong_version_fail_with_plain_messages() {
    let mut env = TestEnv::new();
    env.link_current_exe();
    let docker = FakeDocker::start(&env.root.join("docker.sock"), DockerConfig::default());
    env.docker_host = docker.host.clone();
    let output = env.run(&["doctor", "--json"]);
    assert_eq!(output.status.code(), Some(1));
    let value = json_output(&output);
    assert_eq!(check(&value, "service")["status"], "failed");
    assert_eq!(
        check(&value, "service")["detail"],
        "The pasokon service is not running. Open Orca with the pasokon plugin on."
    );

    let mut env = TestEnv::new();
    env.link_current_exe();
    let docker = FakeDocker::start(&env.root.join("docker.sock"), DockerConfig::default());
    env.write_info(1234, std::process::id(), "9.9.9", "TOKEN");
    env.docker_host = docker.host.clone();
    let output = env.run(&["doctor", "--json"]);
    assert_eq!(output.status.code(), Some(1));
    let value = json_output(&output);
    assert_eq!(check(&value, "service")["status"], "failed");
    assert_eq!(
        check(&value, "service")["detail"],
        "The running service is another version. Restart it in the Pasokon panel in Orca."
    );
}

#[test]
fn path_token_port_and_docker_error_markers_reach_no_output() {
    const PATH_MARKER: &str = "PATH-MARKER-7f3a2b";
    const TOKEN_MARKER: &str = "TOKEN-MARKER-9b2c3d";
    const DOCKER_MARKER: &str = "DOCKER-ERROR-TEXT-MARKER-4e5f6a";
    let mut env = TestEnv::new_in(PATH_MARKER);
    env.link_current_exe();
    let docker = FakeDocker::start(
        &env.root.join("docker.sock"),
        DockerConfig {
            mem_total: Some(4 * 1024 * 1024 * 1024),
            image: ImageReply::Error {
                status: 500,
                body: format!("{{\"message\":\"{DOCKER_MARKER}\"}}"),
            },
        },
    );
    let service = FakeService::start();
    env.write_info(service.port, std::process::id(), VERSION, TOKEN_MARKER);
    env.docker_host = docker.host.clone();
    for args in [vec!["doctor"], vec!["doctor", "--json"]] {
        let output = env.run(&args);
        let all = stdout_text(&output) + &stderr_text(&output);
        assert!(!all.contains(PATH_MARKER), "args {args:?}: {all}");
        assert!(!all.contains(TOKEN_MARKER), "args {args:?}: {all}");
        assert!(!all.contains(DOCKER_MARKER), "args {args:?}: {all}");
        assert!(
            !all.contains(&service.port.to_string()),
            "args {args:?}: {all}"
        );
    }
    let value = json_output(&env.run(&["doctor", "--json"]));
    assert_eq!(check(&value, "image")["status"], "failed");
    assert_eq!(
        check(&value, "image")["detail"],
        "Docker could not complete the operation."
    );
}
