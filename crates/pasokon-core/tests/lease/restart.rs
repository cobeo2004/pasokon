use super::{T0, agent, human_requested_lease, note, reason, requested_lease};
use pasokon_core::{CallKind, ErrorCode, Lease, Owner, Request, WRITER_HOLD_MS};

#[test]
fn restart_while_human_keeps_human_and_epoch() {
    let lease = human_requested_lease(T0);
    let json = serde_json::to_string(&lease).unwrap();
    let loaded: Lease = serde_json::from_str(&json).unwrap();
    assert_eq!(loaded.owner(), Owner::Human);
    assert_eq!(loaded.epoch(), lease.epoch());
    assert_eq!(loaded.since(), lease.since());
    assert_eq!(loaded.request(), lease.request());
    assert_eq!(loaded.running_changes(), 0);
    let mut loaded = loaded;
    let error = loaded
        .check_call(agent("A"), CallKind::Read, T0 + 1)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::HumanInControl);
}

#[test]
fn restart_while_requested_keeps_requested_and_epoch() {
    let lease = requested_lease(T0);
    let json = serde_json::to_string(&lease).unwrap();
    let loaded: Lease = serde_json::from_str(&json).unwrap();
    assert_eq!(loaded.owner(), Owner::AgentRequestedHuman);
    assert_eq!(loaded.epoch(), lease.epoch());
    assert_eq!(loaded.since(), lease.since());
    assert_eq!(loaded.request(), lease.request());
    assert_eq!(loaded.running_changes(), 0);
}

#[test]
fn restart_with_a_pen_held_keeps_owner_epoch_and_writer_with_zero_running_changes() {
    let mut lease = Lease::new(T0);
    lease
        .check_call(agent("A"), CallKind::Change, T0 + 100)
        .unwrap();
    let json = serde_json::to_string(&lease).unwrap();
    let mut loaded: Lease = serde_json::from_str(&json).unwrap();
    assert_eq!(loaded.owner(), Owner::Agent);
    assert_eq!(loaded.epoch(), lease.epoch());
    assert_eq!(loaded.since(), lease.since());
    assert_eq!(loaded.pen_holder(T0 + 100 + WRITER_HOLD_MS - 1), Some("A"));
    assert_eq!(loaded.pen_holder(T0 + 100 + WRITER_HOLD_MS), None);
    assert_eq!(loaded.running_changes(), 0);
    let error = loaded
        .check_call(agent("B"), CallKind::Change, T0 + 100 + WRITER_HOLD_MS - 1)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceBusy);
    loaded
        .check_call(agent("B"), CallKind::Change, T0 + 100 + WRITER_HOLD_MS)
        .unwrap();
    assert_eq!(loaded.pen_holder(T0 + 100 + WRITER_HOLD_MS), Some("B"));
}

#[test]
fn hand_back_note_fields_are_private_and_saved() {
    let mut lease = Lease::new(T0);
    lease
        .request_human(agent("A"), reason(), 15_000, T0)
        .unwrap();
    let request: Request = lease.request().cloned().unwrap();
    let epoch = lease.epoch();
    lease.hand_back(epoch, note("saved note"), T0 + 1).unwrap();
    let json = serde_json::to_string(&lease).unwrap();
    assert!(json.contains("\"saved note\""));
    assert!(json.contains(request.agent.id.as_str()));
    let loaded: Lease = serde_json::from_str(&json).unwrap();
    assert_eq!(loaded.notes(), lease.notes());
    assert_eq!(
        loaded.notes().first().unwrap().for_agent,
        Some("A".to_string())
    );
}
