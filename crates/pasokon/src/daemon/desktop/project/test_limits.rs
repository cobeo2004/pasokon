//! Test hook to shorten the project setup and server time limits.

pub fn set_test_limits(
    command_each_ms: u64,
    command_all_ms: u64,
    ready_ms: u64,
    ready_runner_ms: u64,
    no_ready_ms: u64,
    watch_ms: u64,
    attach_ms: u64,
    stop_term_ms: u64,
    stop_kill_ms: u64,
    stop_poll_ms: u64,
) {
    super::timing::set(
        command_each_ms,
        command_all_ms,
        ready_ms,
        ready_runner_ms,
        no_ready_ms,
        watch_ms,
        attach_ms,
        stop_term_ms,
        stop_kill_ms,
        stop_poll_ms,
    );
}
