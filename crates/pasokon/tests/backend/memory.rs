use std::collections::HashMap;

use pasokon::backend::cua::memory::{
    counts_for_others, list_space_memory_mb, missing_usage_holds_memory, space_memory_mb,
    sum_mb_up, total_mb, usage_bytes,
};
use pasokon_core::ErrorCode;

const MIB: u64 = 1024 * 1024;
const HOME: &str = "0123456789ab";
const NAME: &str = "pasokon-0123456789abcdef";

fn labels(home: &str, kind: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    map.insert("ai.cua.home".to_string(), home.to_string());
    map.insert("ai.cua.kind".to_string(), kind.to_string());
    map
}

#[test]
fn total_is_rounded_down_and_space_limits_are_rounded_up() {
    assert_eq!(total_mb(8 * MIB + MIB - 1), 8);
    assert_eq!(total_mb(8 * MIB), 8);
    assert_eq!(space_memory_mb((MIB + 1) as i64, 999), 2);
    assert_eq!(space_memory_mb(MIB as i64, 999), 1);
    assert_eq!(space_memory_mb((2048 * MIB) as i64, 999), 2048);
    assert_eq!(sum_mb_up(&[MIB + 1]), 2);
    assert_eq!(sum_mb_up(&[1, 1]), 1);
    assert_eq!(sum_mb_up(&[MIB / 2, MIB / 2]), 1);
    assert_eq!(sum_mb_up(&[MIB / 2, MIB / 2 + 1]), 2);
}

#[test]
fn cache_larger_than_usage_never_goes_below_zero() {
    assert_eq!(usage_bytes(100, Some(500)), 0);
    assert_eq!(usage_bytes(500, Some(100)), 400);
    assert_eq!(usage_bytes(100, None), 100);
}

#[test]
fn no_limit_counts_as_dockers_total() {
    assert_eq!(space_memory_mb(0, 7777), 7777);
    assert_eq!(space_memory_mb(-1, 7777), 7777);
    assert_eq!(list_space_memory_mb(0, Some(7777)).unwrap(), 7777);
    assert_eq!(list_space_memory_mb(2048 * MIB as i64, None).unwrap(), 2048);
    let error = list_space_memory_mb(0, None).unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert!(error.message.contains("total memory"));
}

#[test]
fn our_sandbox_is_left_out_while_helpers_and_other_containers_count() {
    let running = "running";
    assert!(!counts_for_others(
        running,
        NAME,
        &labels(HOME, "sandbox"),
        HOME
    ));
    assert!(counts_for_others(
        running,
        "not-a-space",
        &labels(HOME, "sandbox"),
        HOME
    ));
    assert!(counts_for_others(
        running,
        "pasokon-nothex",
        &labels(HOME, "sandbox"),
        HOME
    ));
    assert!(counts_for_others(
        running,
        NAME,
        &labels(HOME, "helper"),
        HOME
    ));
    assert!(counts_for_others(
        running,
        "other",
        &labels(HOME, "helper"),
        HOME
    ));
    assert!(counts_for_others(
        running,
        NAME,
        &labels(HOME, "sidecar"),
        HOME
    ));
    assert!(counts_for_others(
        running,
        NAME,
        &labels("other-home", "sandbox"),
        HOME
    ));
    let mut missing_kind = HashMap::new();
    missing_kind.insert("ai.cua.home".to_string(), HOME.to_string());
    assert!(counts_for_others(running, NAME, &missing_kind, HOME));
}

#[test]
fn every_state_except_created_exited_and_dead_is_sampled() {
    let helper = labels(HOME, "helper");
    for state in [
        "running",
        "paused",
        "restarting",
        "stopping",
        "removing",
        "weird",
        "",
    ] {
        assert!(
            counts_for_others(state, "other", &helper, HOME),
            "state {state:?}"
        );
    }
    for state in ["created", "exited", "dead"] {
        assert!(
            !counts_for_others(state, "other", &helper, HOME),
            "state {state:?}"
        );
    }
    assert!(!counts_for_others(
        "paused",
        NAME,
        &labels(HOME, "sandbox"),
        HOME
    ));
}

#[test]
fn missing_usage_holds_memory_only_when_running_paused_or_unknown() {
    assert!(missing_usage_holds_memory(Some("running")));
    assert!(missing_usage_holds_memory(Some("paused")));
    assert!(missing_usage_holds_memory(None));
    for state in [
        "created",
        "exited",
        "dead",
        "restarting",
        "stopping",
        "removing",
        "",
    ] {
        assert!(!missing_usage_holds_memory(Some(state)), "state {state:?}");
    }
}

#[test]
fn our_removing_space_counts_while_running_paused_and_stopped_states_do_not() {
    let ours = labels(HOME, "sandbox");
    assert!(counts_for_others("removing", NAME, &ours, HOME));
    for state in ["running", "paused"] {
        assert!(
            !counts_for_others(state, NAME, &ours, HOME),
            "state {state:?}"
        );
    }
    for state in ["created", "exited", "dead"] {
        assert!(
            !counts_for_others(state, NAME, &ours, HOME),
            "state {state:?}"
        );
    }
}
