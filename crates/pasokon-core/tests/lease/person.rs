use pasokon_core::{CallKind, ErrorCode, Lease, Owner, PERSON_AGENT_ID, WRITER_HOLD_MS};

use super::{T0, agent, human_lease, requested_lease};

#[test]
fn begin_person_run_refuses_every_owner_but_agent() {
    for mut lease in [human_lease(T0), requested_lease(T0)] {
        let before = lease.clone();
        let error = lease.begin_person_run(T0 + 1).unwrap_err();
        assert_eq!(error.code, ErrorCode::HumanInControl);
        assert_eq!(error.message, "Human is in control.");
        assert_eq!(lease, before);
    }
    let mut lease = Lease::new(T0);
    let epoch = lease.begin_person_run(T0).unwrap();
    assert_eq!(epoch, lease.epoch());
    assert_eq!(lease.owner(), Owner::Agent);
    assert_eq!(lease.pen_holder(T0), None);
    assert_eq!(lease.running_changes(), 1);
}

#[test]
fn begin_person_run_refuses_a_running_agent_change() {
    let mut lease = Lease::new(T0);
    lease.check_call(agent("A"), CallKind::Change, T0).unwrap();
    let before = lease.clone();
    let error = lease.begin_person_run(T0 + 1).unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceBusy);
    assert_eq!(
        error.message,
        "An agent is working on this computer. Try again in a moment."
    );
    assert_eq!(lease, before);
    assert_eq!(lease.pen_holder(T0 + 1), Some("A"));
}

#[test]
fn the_short_hold_after_an_agent_change_does_not_block_a_person() {
    let mut lease = Lease::new(T0);
    lease.check_call(agent("A"), CallKind::Change, T0).unwrap();
    lease.end_change("A", lease.epoch(), T0 + 10);
    assert_eq!(lease.pen_holder(T0 + 20), Some("A"));
    let last_agent = lease.last_agent().cloned();
    lease.begin_person_run(T0 + 20).unwrap();
    assert_eq!(lease.last_agent().cloned(), last_agent);
    assert_eq!(lease.pen_holder(T0 + 20), None);
    assert_eq!(lease.running_changes(), 1);
}

#[test]
fn agent_changes_are_busy_while_a_person_run_works_but_reads_work() {
    let mut lease = Lease::new(T0);
    lease.begin_person_run(T0).unwrap();
    let error = lease
        .check_call(agent("A"), CallKind::Change, T0 + 1)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceBusy);
    assert_eq!(
        error.message,
        "A person is setting up this computer's project. Try again in a moment."
    );
    assert_eq!(lease.pen_holder(T0 + 1), None);
    lease
        .check_call(agent("A"), CallKind::Read, T0 + 2)
        .unwrap();
    assert_eq!(lease.last_agent().unwrap().agent.id, "A");
    let error = lease.begin_person_run(T0 + 3).unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceBusy);
}

#[test]
fn end_person_run_gives_the_pen_back_at_once_with_no_hold() {
    let mut lease = Lease::new(T0);
    let epoch = lease.begin_person_run(T0).unwrap();
    lease.end_person_run(epoch);
    assert_eq!(lease.pen_holder(T0), None);
    assert_eq!(lease.running_changes(), 0);
    lease.check_call(agent("B"), CallKind::Change, T0).unwrap();
    assert_eq!(lease.pen_holder(T0), Some("B"));
}

#[test]
fn end_person_run_with_another_epoch_or_no_run_does_nothing() {
    let mut lease = Lease::new(T0);
    let epoch = lease.begin_person_run(T0).unwrap();
    let before = lease.clone();
    lease.end_person_run(epoch + 1);
    assert_eq!(lease, before);
    lease.end_person_run(epoch);
    let ended = lease.clone();
    lease.end_person_run(epoch);
    assert_eq!(lease, ended);
    assert_eq!(ended.pen_holder(T0 + WRITER_HOLD_MS), None);
}

#[test]
fn an_agent_named_like_the_person_is_invalid_input() {
    let mut lease = Lease::new(T0);
    let reserved = pasokon_core::AgentRef {
        id: PERSON_AGENT_ID.to_string(),
        label: "Impostor".to_string(),
    };
    for kind in [CallKind::Read, CallKind::Change] {
        let error = lease.check_call(reserved.clone(), kind, T0).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
    }
    let error = lease
        .request_human(reserved, super::reason(), 10_000, T0)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(lease.pen_holder(T0), None);
    assert_eq!(lease.last_agent(), None);
}
