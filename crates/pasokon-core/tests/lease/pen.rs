use super::{T0, agent, human_lease, requested_lease};
use pasokon_core::{CallKind, ErrorCode, Lease, Owner, Seen, WRITER_HOLD_MS};

#[test]
fn check_call_when_owner_is_not_agent_is_human_in_control() {
    for owner in [Owner::Human, Owner::AgentRequestedHuman] {
        let mut lease = if owner == Owner::Human {
            human_lease(T0)
        } else {
            requested_lease(T0)
        };
        let before = lease.clone();
        for kind in [CallKind::Read, CallKind::Change] {
            let error = lease.check_call(agent("A"), kind, T0 + 1).unwrap_err();
            assert_eq!(error.code, ErrorCode::HumanInControl);
            assert_eq!(lease, before);
        }
    }
}

#[test]
fn check_call_change_while_another_agent_holds_the_pen_is_space_busy() {
    let mut lease = Lease::new(T0);
    lease.check_call(agent("A"), CallKind::Change, T0).unwrap();
    let before = lease.clone();
    let error = lease
        .check_call(agent("B"), CallKind::Change, T0 + 1)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceBusy);
    assert_eq!(lease, before);
}

#[test]
fn check_call_read_updates_last_agent_without_taking_the_pen() {
    let mut lease = Lease::new(T0);
    let epoch = lease.epoch();
    let returned = lease
        .check_call(agent("A"), CallKind::Read, T0 + 10)
        .unwrap();
    assert_eq!(returned, epoch);
    assert_eq!(
        lease.last_agent(),
        Some(&Seen {
            agent: agent("A"),
            at: T0 + 10,
        })
    );
    assert_eq!(lease.pen_holder(T0 + 10), None);
    assert_eq!(lease.running_changes(), 0);
    assert_eq!(lease.owner(), Owner::Agent);
    assert_eq!(lease.epoch(), epoch);
    assert_eq!(lease.since(), T0);
}

#[test]
fn check_call_returns_the_epoch_needed_by_end_change() {
    let mut lease = Lease::new(T0);
    let read_epoch = lease.check_call(agent("A"), CallKind::Read, T0).unwrap();
    let change_epoch = lease
        .check_call(agent("A"), CallKind::Change, T0 + 1)
        .unwrap();
    assert_eq!(read_epoch, lease.epoch());
    assert_eq!(change_epoch, lease.epoch());
    lease.end_change("A", change_epoch, T0 + 2);
    assert_eq!(lease.running_changes(), 0);
}

#[test]
fn check_call_change_makes_the_writer_and_counts_running_changes() {
    let mut lease = Lease::new(T0);
    let epoch = lease.epoch();
    assert_eq!(
        lease
            .check_call(agent("A"), CallKind::Change, T0 + 10)
            .unwrap(),
        epoch
    );
    assert_eq!(lease.pen_holder(T0 + 10), Some("A"));
    assert_eq!(lease.running_changes(), 1);
    assert_eq!(
        lease.last_agent(),
        Some(&Seen {
            agent: agent("A"),
            at: T0 + 10,
        })
    );
    assert_eq!(lease.owner(), Owner::Agent);
    assert_eq!(lease.epoch(), epoch);
    assert_eq!(lease.since(), T0);

    assert_eq!(
        lease
            .check_call(agent("A"), CallKind::Change, T0 + 20)
            .unwrap(),
        epoch
    );
    assert_eq!(lease.running_changes(), 2);
    assert_eq!(lease.pen_holder(T0 + 20), Some("A"));
}

#[test]
fn check_call_reading_is_allowed_while_another_agent_holds_the_pen() {
    let mut lease = Lease::new(T0);
    lease.check_call(agent("A"), CallKind::Change, T0).unwrap();
    lease
        .check_call(agent("B"), CallKind::Read, T0 + 1)
        .unwrap();
    assert_eq!(lease.last_agent().unwrap().agent, agent("B"));
    assert_eq!(lease.pen_holder(T0 + 1), Some("A"));
    assert_eq!(lease.running_changes(), 1);
}

#[test]
fn end_change_with_matching_epoch_and_writer_decrements_and_updates_time() {
    let mut lease = Lease::new(T0);
    let epoch = lease.epoch();
    lease
        .check_call(agent("A"), CallKind::Change, T0 + 10)
        .unwrap();
    lease.end_change("A", epoch, T0 + 100);
    assert_eq!(lease.running_changes(), 0);
    assert_eq!(lease.owner(), Owner::Agent);
    assert_eq!(lease.epoch(), epoch);
    assert_eq!(lease.last_agent().unwrap().at, T0 + 10);
    assert_eq!(lease.pen_holder(T0 + 100 + WRITER_HOLD_MS - 1), Some("A"));
    assert_eq!(lease.pen_holder(T0 + 100 + WRITER_HOLD_MS), None);

    lease
        .check_call(agent("A"), CallKind::Change, T0 + 200)
        .unwrap();
    lease
        .check_call(agent("A"), CallKind::Change, T0 + 210)
        .unwrap();
    assert_eq!(lease.running_changes(), 2);
    lease.end_change("A", epoch, T0 + 300);
    assert_eq!(lease.running_changes(), 1);
    assert_eq!(lease.pen_holder(T0 + 400), Some("A"));
    lease.end_change("A", epoch, T0 + 400);
    assert_eq!(lease.running_changes(), 0);
    assert_eq!(lease.pen_holder(T0 + 400 + WRITER_HOLD_MS - 1), Some("A"));
    assert_eq!(lease.pen_holder(T0 + 400 + WRITER_HOLD_MS), None);
}

#[test]
fn end_change_with_wrong_epoch_writer_or_no_running_change_does_nothing() {
    let mut lease = Lease::new(T0);
    let epoch = lease.epoch();
    lease
        .check_call(agent("A"), CallKind::Change, T0 + 10)
        .unwrap();
    let before = lease.clone();
    lease.end_change("A", epoch - 1, T0 + 20);
    assert_eq!(lease, before);
    lease.end_change("B", epoch, T0 + 20);
    assert_eq!(lease, before);
    lease.end_change("A", epoch + 1, T0 + 20);
    assert_eq!(lease, before);

    lease.end_change("A", epoch, T0 + 30);
    let after_end = lease.clone();
    assert_eq!(lease.running_changes(), 0);
    lease.end_change("A", epoch, T0 + 40);
    assert_eq!(lease, after_end);
}

#[test]
fn end_change_from_before_a_takeover_does_nothing() {
    let mut lease = Lease::new(T0);
    let old_epoch = lease.epoch();
    lease
        .check_call(agent("A"), CallKind::Change, T0 + 10)
        .unwrap();
    assert_eq!(lease.running_changes(), 1);
    assert!(lease.take(T0 + 20));
    let after_take = lease.clone();
    lease.end_change("A", old_epoch, T0 + 30);
    assert_eq!(lease, after_take);
    assert_eq!(lease.owner(), Owner::Human);
    assert_eq!(lease.epoch(), old_epoch + 1);
    assert_eq!(lease.pen_holder(T0 + 30), None);
    assert_eq!(lease.running_changes(), 0);
}

#[test]
fn two_agents_cannot_change_at_once_but_can_read() {
    let mut lease = Lease::new(T0);
    lease
        .check_call(agent("A"), CallKind::Change, T0 + 10)
        .unwrap();
    lease
        .check_call(agent("B"), CallKind::Read, T0 + 20)
        .unwrap();
    let error = lease
        .check_call(agent("B"), CallKind::Change, T0 + 30)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceBusy);
    assert_eq!(lease.pen_holder(T0 + 30), Some("A"));
    assert_eq!(lease.running_changes(), 1);
}

#[test]
fn pen_is_held_during_a_running_change_past_thirty_seconds() {
    let mut lease = Lease::new(T0);
    let epoch = lease.epoch();
    lease
        .check_call(agent("A"), CallKind::Change, T0 + 10)
        .unwrap();
    let past_hold = T0 + 10 + WRITER_HOLD_MS + 1;
    let error = lease
        .check_call(agent("B"), CallKind::Change, past_hold)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceBusy);
    lease.end_change("A", epoch, past_hold);
    let error = lease
        .check_call(agent("B"), CallKind::Change, past_hold + WRITER_HOLD_MS - 1)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceBusy);
    lease
        .check_call(agent("B"), CallKind::Change, past_hold + WRITER_HOLD_MS)
        .unwrap();
    assert_eq!(lease.pen_holder(past_hold + WRITER_HOLD_MS), Some("B"));
    assert_eq!(lease.running_changes(), 1);
}

#[test]
fn pen_is_free_at_exactly_thirty_seconds_after_the_last_change() {
    let mut lease = Lease::new(T0);
    let epoch = lease.epoch();
    let change_at = T0 + 10;
    lease
        .check_call(agent("A"), CallKind::Change, change_at)
        .unwrap();
    let end_at = change_at + 5_000;
    lease.end_change("A", epoch, end_at);
    let error = lease
        .check_call(agent("B"), CallKind::Change, end_at + WRITER_HOLD_MS - 1)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceBusy);
    lease
        .check_call(agent("B"), CallKind::Change, end_at + WRITER_HOLD_MS)
        .unwrap();
    assert_eq!(lease.pen_holder(end_at + WRITER_HOLD_MS), Some("B"));
}

#[test]
fn pen_does_not_expire_early_when_the_clock_is_set_back() {
    let mut lease = Lease::new(T0);
    lease
        .check_call(agent("A"), CallKind::Change, T0 + 50_000)
        .unwrap();
    lease.end_change("A", lease.epoch(), T0 + 50_000);
    let error = lease
        .check_call(agent("B"), CallKind::Change, T0)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceBusy);
}

#[test]
fn clock_steps_back_at_change_start_and_end_does_not_shorten_the_pen() {
    let mut lease = Lease::new(T0);
    let epoch = lease.epoch();
    let latest = T0 + 120_000;
    lease
        .check_call(agent("A"), CallKind::Change, T0 + 100_000)
        .unwrap();
    lease.end_change("A", epoch, latest);
    lease
        .check_call(agent("A"), CallKind::Change, T0 + 90_000)
        .unwrap();
    lease.end_change("A", epoch, T0 + 80_000);
    assert_eq!(lease.running_changes(), 0);
    assert_eq!(lease.pen_holder(latest + WRITER_HOLD_MS - 1), Some("A"));
    assert_eq!(lease.pen_holder(latest + WRITER_HOLD_MS), None);
    let error = lease
        .check_call(agent("B"), CallKind::Change, latest + WRITER_HOLD_MS - 1)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceBusy);
    lease
        .check_call(agent("B"), CallKind::Change, latest + WRITER_HOLD_MS)
        .unwrap();
    assert_eq!(lease.pen_holder(latest + WRITER_HOLD_MS), Some("B"));
}

#[test]
fn pen_holder_reports_holder_during_change_and_exactly_at_thirty_seconds() {
    let mut lease = Lease::new(T0);
    assert_eq!(lease.pen_holder(T0), None);
    let epoch = lease.epoch();
    lease
        .check_call(agent("A"), CallKind::Change, T0 + 10)
        .unwrap();
    assert_eq!(lease.pen_holder(T0 + 10 + WRITER_HOLD_MS * 10), Some("A"));
    lease.end_change("A", epoch, T0 + 100);
    assert_eq!(lease.pen_holder(T0 + 100 + WRITER_HOLD_MS - 1), Some("A"));
    assert_eq!(lease.pen_holder(T0 + 100 + WRITER_HOLD_MS), None);
}

#[test]
fn pen_holder_is_none_after_take() {
    let mut lease = Lease::new(T0);
    lease
        .check_call(agent("A"), CallKind::Change, T0 + 10)
        .unwrap();
    assert_eq!(lease.pen_holder(T0 + 11), Some("A"));
    assert!(lease.take(T0 + 20));
    assert_eq!(lease.pen_holder(T0 + 20), None);
    assert_eq!(lease.pen_holder(T0), None);
}

#[test]
fn check_input_succeeds_only_for_human_with_matching_epoch() {
    let lease = human_lease(T0);
    let epoch = lease.epoch();
    let before = lease.clone();
    assert_eq!(lease.check_input(epoch), Ok(()));
    assert_eq!(lease, before);
    let error = lease.check_input(epoch - 1).unwrap_err();
    assert_eq!(error.code, ErrorCode::StaleLease);
    let error = lease.check_input(epoch + 1).unwrap_err();
    assert_eq!(error.code, ErrorCode::StaleLease);

    let lease = Lease::new(T0);
    let error = lease.check_input(lease.epoch()).unwrap_err();
    assert_eq!(error.code, ErrorCode::StaleLease);

    let lease = requested_lease(T0);
    let error = lease.check_input(lease.epoch()).unwrap_err();
    assert_eq!(error.code, ErrorCode::StaleLease);
}
