use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use pasokon::backend::cua::create::DESKTOP_IMAGE;

use crate::fake_docker::{DockerConfig, FakeDocker, ImageReply};
use crate::fake_service::FakeService;
use crate::support::{TestEnv, VERSION, check, ids, json_output, stdout_text};

fn ok_setup(env: &TestEnv) -> (FakeDocker, FakeService) {
    env.link_current_exe();
    let docker = FakeDocker::start(&env.root.join("docker.sock"), DockerConfig::default());
    let service = FakeService::start();
    env.write_info(service.port, std::process::id(), VERSION, "TOKEN-MARKER");
    (docker, service)
}

#[test]
fn all_checks_pass_with_a_fake_docker_and_service() {
    let mut env = TestEnv::new();
    let (docker, service) = ok_setup(&env);
    env.docker_host = docker.host.clone();
    let output = env.run(&["doctor", "--json"]);
    assert!(output.status.success(), "{}", stdout_text(&output));
    assert!(output.stderr.is_empty());
    let value = json_output(&output);
    assert_eq!(value["ok"], true, "{value}");
    assert_eq!(
        ids(&value),
        [
            "program", "path", "service", "docker", "memory", "image", "scripts"
        ]
    );
    for (id, title) in [
        ("program", "pasokon program"),
        ("path", "pasokon on PATH"),
        ("service", "pasokon service"),
        ("docker", "Docker"),
        ("memory", "Docker memory"),
        ("image", "Desktop image"),
        ("scripts", "Script engine"),
    ] {
        let item = check(&value, id);
        assert_eq!(item["title"], title);
        assert_eq!(item["status"], "ok", "{id}: {item}");
        assert_eq!(item["command"], serde_json::Value::Null);
        assert_eq!(
            item["detail"],
            if id == "program" {
                format!("Version {VERSION}.")
            } else {
                String::new()
            }
        );
        assert_eq!(item.as_object().map(|object| object.len()), Some(5));
    }
    assert_eq!(
        service.targets.lock().expect("targets").as_slice(),
        ["/v1/agent/tools/space_list"]
    );
    let targets = docker.targets.lock().expect("docker targets");
    assert!(targets.iter().any(|target| target.contains("/_ping")));
    assert!(targets.iter().any(|target| target.contains("/info")));
    assert!(targets.iter().any(|target| target.contains("/images/")));
}

#[test]
fn plain_output_has_one_line_per_check() {
    let mut env = TestEnv::new();
    let (docker, _service) = ok_setup(&env);
    env.docker_host = docker.host.clone();
    let output = env.run(&["doctor"]);
    assert!(output.status.success());
    assert_eq!(
        stdout_text(&output),
        concat!(
            "ok        pasokon program: Version 0.1.0.\n",
            "ok        pasokon on PATH\n",
            "ok        pasokon service\n",
            "ok        Docker\n",
            "ok        Docker memory\n",
            "ok        Desktop image\n",
            "ok        Script engine\n"
        )
    );
}

#[test]
fn json_is_exactly_one_line_and_stderr_is_empty() {
    let mut env = TestEnv::new();
    let (docker, _service) = ok_setup(&env);
    env.docker_host = docker.host.clone();
    for args in [
        vec!["doctor", "--json"],
        vec!["--space", "ignored", "doctor", "--json"],
    ] {
        let output = env.run(&args);
        assert!(output.stderr.is_empty(), "args: {args:?}");
        let text = stdout_text(&output);
        assert!(text.ends_with('\n'), "args: {args:?}: {text:?}");
        assert_eq!(text.matches('\n').count(), 1, "args: {args:?}: {text:?}");
        assert!(!text.contains('\r'));
        let _ = json_output(&output);
    }
}

#[test]
fn doctor_creates_and_changes_no_files() {
    let mut env = TestEnv::new();
    let (docker, _service) = ok_setup(&env);
    env.docker_host = docker.host.clone();
    let before = snapshot(&env.root);
    let output = env.run(&["doctor", "--json"]);
    assert!(output.status.success(), "{}", stdout_text(&output));
    let after = snapshot(&env.root);
    assert_eq!(before, after);
}

#[test]
fn missing_image_is_optional_missing_with_a_pull_command_and_exit_zero() {
    let mut env = TestEnv::new();
    env.link_current_exe();
    let docker = FakeDocker::start(
        &env.root.join("docker.sock"),
        DockerConfig {
            mem_total: Some(4 * 1024 * 1024 * 1024),
            image: ImageReply::Missing("{\"message\":\"No such image\"}".to_string()),
        },
    );
    let service = FakeService::start();
    env.write_info(service.port, std::process::id(), VERSION, "TOKEN");
    env.docker_host = docker.host.clone();

    let output = env.run(&["doctor", "--json"]);
    assert!(output.status.success());
    let value = json_output(&output);
    assert_eq!(value["ok"], true, "{value}");
    let image = check(&value, "image");
    assert_eq!(image["status"], "optional_missing");
    assert_eq!(
        image["detail"],
        "Not downloaded yet. The first computer downloads it, about 5 GB."
    );
    assert_eq!(image["command"], format!("docker pull {DESKTOP_IMAGE}"));

    let plain = stdout_text(&env.run(&["doctor"]));
    assert!(plain.contains("optional  Desktop image: Not downloaded yet. The first computer downloads it, about 5 GB.\n"));
    assert!(plain.contains(&format!("  Run: docker pull {DESKTOP_IMAGE}\n")));
}

fn snapshot(root: &Path) -> Vec<(PathBuf, String)> {
    let mut entries = Vec::new();
    walk(root, root, &mut entries);
    entries.sort();
    entries
}

fn walk(root: &Path, current: &Path, entries: &mut Vec<(PathBuf, String)>) {
    for entry in fs::read_dir(current).expect("read_dir") {
        let entry = entry.expect("entry");
        let path = entry.path();
        let relative = path.strip_prefix(root).expect("relative").to_path_buf();
        let metadata = fs::symlink_metadata(&path).expect("metadata");
        let kind = metadata.file_type();
        let description = if kind.is_symlink() {
            format!("symlink:{:?}", fs::read_link(&path).expect("read link"))
        } else if kind.is_file() {
            format!(
                "file:{}:{}:{}:{:?}",
                metadata.len(),
                metadata.mtime(),
                metadata.mtime_nsec(),
                fs::read(&path).expect("read file")
            )
        } else if kind.is_dir() {
            "dir".to_string()
        } else {
            format!("other:{}:{}", metadata.len(), metadata.mtime())
        };
        entries.push((relative, description));
        if kind.is_dir() {
            walk(root, &path, entries);
        }
    }
}
