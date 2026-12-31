use std::time::Duration;

use serde_json::json;

use super::daemon_file::data_dir;
use super::process_support::{self, VALID_LINE};
use super::support::{parse_stdout_json, run_raw, stderr_text};

#[test]
fn a_real_daemon_answers_space_list_then_daemon_not_running() {
    let dirs = process_support::dirs();
    let data = data_dir(&dirs.home);
    let mut daemon = process_support::spawn_at(&data, &dirs.home, Some(&dirs.docker_host), &[]);
    daemon.send_line(VALID_LINE);
    let ready = process_support::read_json(&daemon.read_line(Duration::from_secs(20)));
    assert_eq!(ready["ready"], true, "ready line: {ready}");

    let cwd = dirs.temp.path().join("cwd");
    std::fs::create_dir_all(&cwd).expect("cwd");
    let cwd = std::fs::canonicalize(&cwd).expect("canonical cwd");

    let output = run_raw(&dirs.home, &cwd, &[], &["space-list", "--json"], None);
    assert!(output.status.success(), "{}", stderr_text(&output));
    assert!(output.stderr.is_empty());
    assert_eq!(parse_stdout_json(&output), json!({"spaces": []}));

    daemon.close_stdin();
    let outcome = daemon.finish(Duration::from_secs(15));
    assert_eq!(outcome.code, Some(0), "stderr: {}", outcome.stderr);

    let output = run_raw(&dirs.home, &cwd, &[], &["space-list", "--json"], None);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    assert_eq!(
        parse_stdout_json(&output),
        json!({
            "error": {
                "code": "daemon_not_running",
                "message": "The pasokon service is not running. Open Orca with the pasokon plugin on."
            }
        })
    );

    let output = run_raw(&dirs.home, &cwd, &[], &["space-list"], None);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        stderr_text(&output),
        "pasokon: The pasokon service is not running. Open Orca with the pasokon plugin on. (daemon_not_running)\n"
    );
}
