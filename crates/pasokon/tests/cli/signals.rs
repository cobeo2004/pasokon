use std::os::unix::process::ExitStatusExt;
use std::process::{Command, Stdio};
use std::time::Duration;

use cua_spacesd_client::pb;

use super::harness;
use super::support::{Env, stderr_text};
use super::wait::wait_until;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ctrl_c_during_exec_ends_the_command_on_the_desktop() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let env = Env::new();
    env.write_harness(&harness);
    let space = id.to_string();
    // Reset SIGINT so the child still dies from it when cargo test is a background job.
    let script = "import os, signal, sys; signal.signal(signal.SIGINT, signal.SIG_DFL); os.execv(sys.argv[1], sys.argv[1:])";
    let child = Command::new("/usr/bin/python3")
        .env_clear()
        .env("HOME", &env.home)
        .current_dir(&env.cwd)
        .arg("-I")
        .arg("-c")
        .arg(script)
        .arg(env!("CARGO_BIN_EXE_pasokon"))
        .args([
            "--space",
            &space,
            "exec",
            "--timeout-seconds",
            "600",
            "sleep 300000",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn pasokon");
    let child_pid = child.id();
    wait_until(
        || async {
            (harness.mock.state.last_pid().is_some()
                && !harness.mock.state.started_processes().is_empty())
            .then_some(())
        },
        Duration::from_secs(5),
    )
    .await;
    let command_pid = harness.mock.state.last_pid().expect("pid");
    let status = Command::new("kill")
        .arg("-INT")
        .arg(child_pid.to_string())
        .status()
        .expect("run kill");
    assert!(status.success(), "kill -INT failed");
    let handle =
        tokio::task::spawn_blocking(move || child.wait_with_output().expect("wait pasokon"));
    let output = tokio::time::timeout(Duration::from_secs(10), handle)
        .await
        .expect("pasokon did not exit after Ctrl-C")
        .expect("join wait");
    assert_eq!(
        output.status.signal(),
        Some(2),
        "stderr: {}",
        stderr_text(&output)
    );
    wait_until(
        || async {
            harness
                .mock
                .state
                .signals()
                .contains(&(command_pid, pb::Signal::Kill as i32, true))
                .then_some(())
        },
        Duration::from_secs(5),
    )
    .await;
}
