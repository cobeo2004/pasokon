use pasokon_core::{
    Backend, Binding, CallKind, CoreError, ErrorCode, Guest, Lease, Limits, Private, SpaceId,
    SpaceRecord, State,
};

const MARKER: &str = "MARKER_PRIVATE_REASON_NOTE_7a4e";

fn agent(id: &str) -> pasokon_core::AgentRef {
    pasokon_core::AgentRef {
        id: id.to_string(),
        label: format!("Agent {id}"),
    }
}

fn record_with_lease(id: SpaceId, lease: Lease) -> SpaceRecord {
    SpaceRecord {
        id,
        name: "Desk".to_string(),
        backend: Backend::Docker,
        guest: Guest::Linux,
        binding: Some(Binding {
            workspace_id: "ws".to_string(),
            name: "Workspace".to_string(),
            path: "/tmp/ws".to_string(),
        }),
        removed_workspace: None,
        lease,
        created_at: 1,
        last_active_at: 2,
    }
}

#[test]
fn private_debug_prints_only_the_placeholder() {
    let value = Private::new("secret text");
    assert_eq!(value.expose(), "secret text");
    assert_eq!(format!("{value:?}"), "[private]");
    assert!(!format!("{value:?}").contains("secret"));
}

#[test]
fn private_serializes_transparently() {
    let value = Private::new("abc");
    let json = serde_json::to_string(&value).unwrap();
    assert_eq!(json, "\"abc\"");
    let back: Private = serde_json::from_str(&json).unwrap();
    assert_eq!(back, value);
}

#[test]
fn debug_of_lease_and_state_never_contains_reason_or_note_marker() {
    let mut lease = Lease::new(1_000);
    lease
        .request_human(agent("A"), Private::new(MARKER), 15_000, 1_000)
        .unwrap();
    let lease_debug = format!("{lease:?}");
    assert!(!lease_debug.contains(MARKER));
    assert!(lease_debug.contains("[private]"));

    let epoch = lease.epoch();
    lease
        .hand_back(epoch, Some(Private::new(MARKER)), 2_000)
        .unwrap();
    let lease_debug = format!("{lease:?}");
    assert!(!lease_debug.contains(MARKER));

    let mut state = State::new();
    state
        .add(record_with_lease(SpaceId::from_bytes([1; 8]), lease))
        .unwrap();
    let mut requested = Lease::new(1_000);
    requested
        .request_human(agent("A"), Private::new(MARKER), 15_000, 1_000)
        .unwrap();
    let mut requested_record = record_with_lease(SpaceId::from_bytes([2; 8]), requested);
    requested_record.binding = None;
    state.add(requested_record).unwrap();
    let state_debug = format!("{state:?}");
    assert!(!state_debug.contains(MARKER));
    assert!(state_debug.contains("[private]"));
}

#[test]
fn core_errors_from_private_inputs_never_contain_the_marker() {
    let mut lease = Lease::new(1_000);

    let invalid_timeout = lease
        .request_human(agent("A"), Private::new(MARKER), 999, 1_000)
        .unwrap_err();
    assert_eq!(invalid_timeout.code, ErrorCode::InvalidInput);
    assert_no_marker(&invalid_timeout);

    let long_reason = MARKER.repeat(20);
    let too_long_reason = lease
        .request_human(agent("A"), Private::new(long_reason), 15_000, 1_000)
        .unwrap_err();
    assert_eq!(too_long_reason.code, ErrorCode::InvalidInput);
    assert_no_marker(&too_long_reason);

    lease
        .request_human(agent("A"), Private::new(MARKER), 15_000, 1_000)
        .unwrap();
    let human_control = lease
        .request_human(agent("B"), Private::new(MARKER), 15_000, 1_000)
        .unwrap_err();
    assert_eq!(human_control.code, ErrorCode::HumanInControl);
    assert_no_marker(&human_control);

    let stale = lease
        .hand_back(lease.epoch() - 1, Some(Private::new(MARKER)), 2_000)
        .unwrap_err();
    assert_eq!(stale.code, ErrorCode::StaleLease);
    assert_no_marker(&stale);

    let long_note = MARKER.repeat(80);
    let too_long_note = lease
        .hand_back(lease.epoch(), Some(Private::new(long_note)), 2_000)
        .unwrap_err();
    assert_eq!(too_long_note.code, ErrorCode::InvalidInput);
    assert_no_marker(&too_long_note);

    let epoch = lease.epoch();
    lease
        .hand_back(epoch, Some(Private::new(MARKER)), 2_000)
        .unwrap();
    lease
        .check_call(agent("A"), CallKind::Change, 3_000)
        .unwrap();
    let busy = lease
        .check_call(agent("B"), CallKind::Change, 3_000)
        .unwrap_err();
    assert_eq!(busy.code, ErrorCode::SpaceBusy);
    assert_no_marker(&busy);

    lease.take(4_000);
    let stale_input = lease.check_input(lease.epoch() - 1).unwrap_err();
    assert_eq!(stale_input.code, ErrorCode::StaleLease);
    assert_no_marker(&stale_input);

    let blocked = lease
        .check_call(agent("A"), CallKind::Read, 4_000)
        .unwrap_err();
    assert_eq!(blocked.code, ErrorCode::HumanInControl);
    assert_no_marker(&blocked);

    let unreadable = State::load(&format!("{{\"version\":1,\"spaces\":{{{MARKER}")).unwrap_err();
    assert_eq!(unreadable.code, ErrorCode::BackendFailed);
    assert_no_marker(&unreadable);

    let invalid_limits = Limits {
        max_running: 0,
        ..Limits::default()
    }
    .validate()
    .unwrap_err();
    assert_eq!(invalid_limits.code, ErrorCode::InvalidInput);
    assert_no_marker(&invalid_limits);
}

fn assert_no_marker(error: &CoreError) {
    let debug = format!("{error:?}");
    let display = format!("{error}");
    assert!(!debug.contains(MARKER));
    assert!(!display.contains(MARKER));
}
