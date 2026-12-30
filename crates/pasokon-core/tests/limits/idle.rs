use pasokon_core::{Limits, Owner, Power, should_pause};

const LAST_ACTIVE: u64 = 1_000_000;
const MINUTE_MS: u64 = 60_000;

#[test]
fn should_pause_is_true_exactly_at_the_idle_limit() {
    let limits = Limits::default();
    let idle = u64::from(limits.idle_suspend_minutes) * MINUTE_MS;
    assert!(should_pause(
        Power::Running,
        Owner::Agent,
        0,
        LAST_ACTIVE,
        LAST_ACTIVE + idle,
        &limits,
    ));
    assert!(should_pause(
        Power::Running,
        Owner::Agent,
        0,
        LAST_ACTIVE,
        LAST_ACTIVE + idle + 1,
        &limits,
    ));
}

#[test]
fn should_pause_is_false_one_millisecond_before_the_limit() {
    let limits = Limits::default();
    let idle = u64::from(limits.idle_suspend_minutes) * MINUTE_MS;
    assert!(!should_pause(
        Power::Running,
        Owner::Agent,
        0,
        LAST_ACTIVE,
        LAST_ACTIVE + idle - 1,
        &limits,
    ));
}

#[test]
fn should_pause_is_false_when_power_is_not_running() {
    let limits = Limits::default();
    let now = LAST_ACTIVE + u64::from(limits.idle_suspend_minutes) * MINUTE_MS;
    assert!(!should_pause(
        Power::Paused,
        Owner::Agent,
        0,
        LAST_ACTIVE,
        now,
        &limits,
    ));
    assert!(!should_pause(
        Power::Stopped,
        Owner::Agent,
        0,
        LAST_ACTIVE,
        now,
        &limits,
    ));
}

#[test]
fn should_pause_is_false_when_owner_is_not_agent() {
    let limits = Limits::default();
    let now = LAST_ACTIVE + u64::from(limits.idle_suspend_minutes) * MINUTE_MS;
    assert!(!should_pause(
        Power::Running,
        Owner::AgentRequestedHuman,
        0,
        LAST_ACTIVE,
        now,
        &limits,
    ));
    assert!(!should_pause(
        Power::Running,
        Owner::Human,
        0,
        LAST_ACTIVE,
        now,
        &limits,
    ));
}

#[test]
fn should_pause_is_false_while_a_change_is_running() {
    let limits = Limits::default();
    let now = LAST_ACTIVE + u64::from(limits.idle_suspend_minutes) * MINUTE_MS;
    assert!(!should_pause(
        Power::Running,
        Owner::Agent,
        1,
        LAST_ACTIVE,
        now,
        &limits,
    ));
    assert!(!should_pause(
        Power::Running,
        Owner::Agent,
        2,
        LAST_ACTIVE,
        now,
        &limits,
    ));
}

#[test]
fn should_pause_is_false_when_the_clock_is_set_back() {
    let limits = Limits::default();
    assert!(!should_pause(
        Power::Running,
        Owner::Agent,
        0,
        LAST_ACTIVE,
        LAST_ACTIVE - 1,
        &limits,
    ));
    assert!(!should_pause(
        Power::Running,
        Owner::Agent,
        0,
        LAST_ACTIVE,
        0,
        &limits,
    ));
    let zero_minutes = Limits {
        idle_suspend_minutes: 0,
        ..Limits::default()
    };
    assert!(!should_pause(
        Power::Running,
        Owner::Agent,
        0,
        LAST_ACTIVE,
        LAST_ACTIVE - 1,
        &zero_minutes,
    ));
}

#[test]
fn should_pause_uses_the_configured_minutes() {
    let limits = Limits {
        idle_suspend_minutes: 1,
        ..Limits::default()
    };
    assert!(!should_pause(
        Power::Running,
        Owner::Agent,
        0,
        LAST_ACTIVE,
        LAST_ACTIVE + MINUTE_MS - 1,
        &limits,
    ));
    assert!(should_pause(
        Power::Running,
        Owner::Agent,
        0,
        LAST_ACTIVE,
        LAST_ACTIVE + MINUTE_MS,
        &limits,
    ));
}

#[test]
fn should_pause_saturates_near_the_maximum_time() {
    let limits = Limits::default();
    assert!(!should_pause(
        Power::Running,
        Owner::Agent,
        0,
        u64::MAX - 10,
        u64::MAX,
        &limits,
    ));
    assert!(!should_pause(
        Power::Running,
        Owner::Agent,
        0,
        u64::MAX,
        u64::MAX,
        &limits,
    ));
}
