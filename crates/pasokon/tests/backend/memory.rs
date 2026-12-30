use std::collections::HashMap;

use pasokon::backend::cua::memory::{
    counts_for_others, space_memory_mb, sum_mb_up, total_mb, usage_bytes,
};

const MIB: u64 = 1024 * 1024;
const HOME: &str = "0123456789ab";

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
}

#[test]
fn our_sandbox_is_left_out_while_helpers_and_other_containers_count() {
    let running = "running";
    assert!(!counts_for_others(running, &labels(HOME, "sandbox"), HOME));
    assert!(counts_for_others(running, &labels(HOME, "helper"), HOME));
    assert!(counts_for_others(running, &labels(HOME, "sidecar"), HOME));
    assert!(counts_for_others(
        running,
        &labels("other-home", "sandbox"),
        HOME
    ));
    let mut missing_kind = HashMap::new();
    missing_kind.insert("ai.cua.home".to_string(), HOME.to_string());
    assert!(counts_for_others(running, &missing_kind, HOME));
}

#[test]
fn paused_containers_count_and_stopped_containers_do_not() {
    let helper = labels(HOME, "helper");
    assert!(counts_for_others("paused", &helper, HOME));
    assert!(counts_for_others("restarting", &helper, HOME));
    assert!(!counts_for_others("exited", &helper, HOME));
    assert!(!counts_for_others("created", &helper, HOME));
    assert!(!counts_for_others("dead", &helper, HOME));
    assert!(!counts_for_others("removing", &helper, HOME));
    assert!(!counts_for_others("paused", &labels(HOME, "sandbox"), HOME));
}
