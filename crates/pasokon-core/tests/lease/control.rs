use super::{T0, agent, human_lease, human_requested_lease, note, reason, requested_lease, texts};
use pasokon_core::{
    AgentRef, CallKind, ErrorCode, Lease, MAX_REASON_CHARS, MAX_TAKEOVER_MS, MIN_TAKEOVER_MS,
    Owner, Private,
};

#[test]
fn lease_new_starts_with_agent_owner_and_epoch_one() {
    let lease = Lease::new(T0);
    assert_eq!(lease.owner(), Owner::Agent);
    assert_eq!(lease.epoch(), 1);
    assert_eq!(lease.since(), T0);
    assert_eq!(lease.request(), None);
    assert_eq!(lease.last_agent(), None);
    assert_eq!(lease.pen_holder(T0), None);
    assert!(lease.notes().is_empty());
    assert_eq!(lease.running_changes(), 0);
}

#[test]
fn take_from_agent_sets_human_bumps_epoch_and_keeps_pending_note() {
    let mut lease = Lease::new(T0);
    lease.check_call(agent("A"), CallKind::Change, T0).unwrap();
    let epoch = lease.epoch();
    let request = lease
        .request_human(agent("A"), reason(), 15_000, T0)
        .unwrap();
    assert_eq!(request, epoch + 1);
    let epoch = lease.epoch();
    lease
        .hand_back(epoch, note("please continue"), T0 + 100)
        .unwrap();
    lease
        .check_call(agent("A"), CallKind::Read, T0 + 200)
        .unwrap();
    let last_agent = lease.last_agent().cloned();
    let notes_before = lease.notes().to_vec();
    assert!(!notes_before.is_empty());
    let before_take = lease.clone();
    assert!(lease.take(T0 + 1_000));
    assert_eq!(lease.owner(), Owner::Human);
    assert_eq!(lease.epoch(), epoch + 2);
    assert_eq!(lease.since(), T0 + 1_000);
    assert_eq!(lease.request(), None);
    assert_eq!(lease.last_agent(), last_agent.as_ref());
    assert_eq!(lease.pen_holder(T0 + 1_000), None);
    assert_eq!(lease.running_changes(), 0);
    assert_eq!(lease.notes(), notes_before.as_slice());
    assert_eq!(lease.owner(), Owner::Human);
    assert_eq!(before_take.notes(), notes_before.as_slice());
}

#[test]
fn take_from_requested_human_sets_human_and_keeps_request_as_is() {
    let mut lease = requested_lease(T0);
    let request = lease.request().cloned();
    let epoch = lease.epoch();
    let before = lease.clone();
    assert!(lease.take(T0 + 5_000));
    assert_eq!(lease.owner(), Owner::Human);
    assert_eq!(lease.epoch(), epoch + 1);
    assert_eq!(lease.since(), T0 + 5_000);
    assert_eq!(lease.request(), request.as_ref());
    assert_eq!(lease.last_agent(), before.last_agent());
    assert_eq!(lease.notes(), before.notes());
    assert_eq!(lease.pen_holder(T0 + 5_000), None);
    assert_eq!(lease.running_changes(), 0);
}

#[test]
fn take_from_human_changes_nothing_and_returns_false() {
    let mut lease = human_lease(T0);
    let before = lease.clone();
    assert!(!lease.take(T0 + 5_000));
    assert_eq!(lease, before);
}

#[test]
fn request_human_from_agent_moves_to_requested_human_with_waiting_request() {
    let mut lease = Lease::new(T0);
    lease.check_call(agent("A"), CallKind::Change, T0).unwrap();
    let epoch = lease.epoch();
    let timeout = 15_000;
    let new_epoch = lease
        .request_human(agent("A"), reason(), timeout, T0 + 500)
        .unwrap();
    assert_eq!(new_epoch, epoch + 1);
    assert_eq!(lease.owner(), Owner::AgentRequestedHuman);
    assert_eq!(lease.epoch(), epoch + 1);
    assert_eq!(lease.since(), T0 + 500);
    assert_eq!(lease.pen_holder(T0 + 500), None);
    assert_eq!(lease.running_changes(), 0);
    let request = lease.request().unwrap();
    assert_eq!(request.agent, agent("A"));
    assert_eq!(request.reason, reason());
    assert_eq!(request.requested_at, T0 + 500);
    assert_eq!(request.expires_at, T0 + 500 + timeout);
    assert!(request.waiting);
}

#[test]
fn request_human_accepts_timeout_limits_and_saturates_expiry() {
    for timeout in [MIN_TAKEOVER_MS, MAX_TAKEOVER_MS] {
        let mut lease = Lease::new(T0);
        lease
            .request_human(agent("A"), reason(), timeout, T0)
            .unwrap();
        assert_eq!(lease.request().unwrap().expires_at, T0 + timeout);
    }
    let mut lease = Lease::new(T0);
    lease
        .request_human(agent("A"), reason(), MAX_TAKEOVER_MS, u64::MAX - 10)
        .unwrap();
    assert_eq!(lease.request().unwrap().expires_at, u64::MAX);
}

#[test]
fn request_human_from_same_agent_changes_nothing_and_returns_current_epoch() {
    let mut lease = requested_lease(T0);
    let before = lease.clone();
    let epoch = lease
        .request_human(
            AgentRef {
                id: "A".to_string(),
                label: "Different label".to_string(),
            },
            Private::new("another reason"),
            30_000,
            T0 + 1_000,
        )
        .unwrap();
    assert_eq!(epoch, before.epoch());
    assert_eq!(lease, before);
}

#[test]
fn request_human_from_other_agent_or_human_is_human_in_control() {
    let mut lease = requested_lease(T0);
    let before = lease.clone();
    let error = lease
        .request_human(agent("B"), reason(), 15_000, T0 + 1)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::HumanInControl);
    assert_eq!(lease, before);

    let mut lease = human_lease(T0);
    let before = lease.clone();
    let error = lease
        .request_human(agent("A"), reason(), 15_000, T0 + 1)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::HumanInControl);
    assert_eq!(lease, before);

    let mut lease = human_requested_lease(T0);
    let before = lease.clone();
    let error = lease
        .request_human(agent("B"), reason(), 15_000, T0 + 1)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::HumanInControl);
    assert_eq!(lease, before);
}

#[test]
fn request_human_rejects_bad_reason_or_timeout_before_checking_owner() {
    for bad_reason in [
        String::new(),
        "   ".to_string(),
        "x".repeat(MAX_REASON_CHARS + 1),
        "é".repeat(MAX_REASON_CHARS + 1),
    ] {
        let mut lease = human_lease(T0);
        let before = lease.clone();
        let error = lease
            .request_human(agent("A"), Private::new(bad_reason), 0, T0 + 1)
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
        assert_eq!(lease, before);
    }
    for timeout in [MIN_TAKEOVER_MS - 1, MAX_TAKEOVER_MS + 1, 0, u64::MAX] {
        let mut lease = requested_lease(T0);
        let before = lease.clone();
        let error = lease
            .request_human(agent("B"), reason(), timeout, T0 + 1)
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
        assert_eq!(lease, before);
    }
    let mut lease = human_lease(T0);
    let before = lease.clone();
    let error = lease
        .request_human(agent("A"), Private::new("x"), MIN_TAKEOVER_MS - 1, T0)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(lease, before);
    let error = lease
        .request_human(agent("A"), Private::new("   "), 15_000, T0)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(lease, before);
}

#[test]
fn request_human_accepts_reason_at_max_chars() {
    let mut lease = Lease::new(T0);
    let text = "x".repeat(MAX_REASON_CHARS);
    lease
        .request_human(agent("A"), Private::new(text), 15_000, T0)
        .unwrap();
    assert_eq!(lease.owner(), Owner::AgentRequestedHuman);
}

#[test]
fn expire_requested_human_moves_to_human_and_marks_request_not_waiting() {
    let mut lease = requested_lease(T0);
    let expires_at = lease.request().unwrap().expires_at;
    let epoch = lease.epoch();
    let before = lease.clone();
    let expired = lease.expire(expires_at);
    assert_eq!(expired, Some(agent("A")));
    assert_eq!(lease.owner(), Owner::Human);
    assert_eq!(lease.epoch(), epoch + 1);
    assert_eq!(lease.since(), expires_at);
    let request = lease.request().unwrap();
    assert!(!request.waiting);
    assert_eq!(request.agent, before.request().unwrap().agent);
    assert_eq!(request.reason, before.request().unwrap().reason);
    assert_eq!(request.requested_at, before.request().unwrap().requested_at);
    assert_eq!(request.expires_at, before.request().unwrap().expires_at);
    assert_eq!(lease.last_agent(), before.last_agent());
    assert_eq!(lease.pen_holder(expires_at), None);
    assert_eq!(lease.running_changes(), 0);
    assert_eq!(lease.expire(expires_at + 1), None);
}

#[test]
fn expire_human_waiting_request_keeps_owner_and_epoch() {
    let mut lease = human_requested_lease(T0);
    let expires_at = lease.request().unwrap().expires_at;
    let epoch = lease.epoch();
    let since = lease.since();
    let before = lease.clone();
    let expired = lease.expire(expires_at);
    assert_eq!(expired, Some(agent("A")));
    assert_eq!(lease.owner(), Owner::Human);
    assert_eq!(lease.epoch(), epoch);
    assert_eq!(lease.since(), since);
    assert!(!lease.request().unwrap().waiting);
    assert_eq!(
        lease.request().unwrap().reason,
        before.request().unwrap().reason
    );
    assert_eq!(lease.expire(expires_at + 1), None);
}

#[test]
fn expire_returns_none_and_changes_nothing_otherwise() {
    let mut agent_lease = Lease::new(T0);
    let before = agent_lease.clone();
    assert_eq!(agent_lease.expire(T0 + 1_000_000), None);
    assert_eq!(agent_lease, before);

    let mut lease = requested_lease(T0);
    let before = lease.clone();
    assert_eq!(lease.expire(T0 + 14_999), None);
    assert_eq!(lease, before);

    let mut lease = human_requested_lease(T0);
    let before = lease.clone();
    assert_eq!(lease.expire(T0 + 14_999), None);
    assert_eq!(lease, before);

    let mut lease = requested_lease(T0);
    let expires_at = lease.request().unwrap().expires_at;
    assert!(lease.expire(expires_at).is_some());
    let before = lease.clone();
    assert_eq!(lease.expire(expires_at + 1), None);
    assert_eq!(lease, before);
}

#[test]
fn hand_back_from_requested_human_returns_request_and_stores_note() {
    let mut lease = requested_lease(T0);
    let request = lease.request().cloned().unwrap();
    let epoch = lease.epoch();
    let last_agent = lease.last_agent().cloned();
    let returned = lease
        .hand_back(epoch, note("done, thanks"), T0 + 5_000)
        .unwrap();
    assert_eq!(returned, Some(request));
    assert_eq!(lease.owner(), Owner::Agent);
    assert_eq!(lease.epoch(), epoch + 1);
    assert_eq!(lease.since(), T0 + 5_000);
    assert_eq!(lease.request(), None);
    assert_eq!(lease.last_agent(), last_agent.as_ref());
    assert_eq!(lease.pen_holder(T0 + 5_000), None);
    assert_eq!(lease.running_changes(), 0);
    let stored = lease.notes().first().unwrap();
    assert_eq!(stored.for_agent, Some("A".to_string()));
    assert_eq!(stored.text.expose(), "done, thanks");
    assert_eq!(
        texts(lease.take_notes("A")),
        vec!["done, thanks".to_string()]
    );
    assert!(lease.notes().is_empty());
}

#[test]
fn hand_back_with_stale_epoch_or_agent_owner_is_stale_lease() {
    let mut lease = requested_lease(T0);
    let epoch = lease.epoch();
    let before = lease.clone();
    let error = lease
        .hand_back(epoch - 1, note("late"), T0 + 1)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::StaleLease);
    assert_eq!(lease, before);
    let error = lease
        .hand_back(epoch + 1, note("late"), T0 + 1)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::StaleLease);
    assert_eq!(lease, before);

    let mut lease = Lease::new(T0);
    let before = lease.clone();
    let error = lease
        .hand_back(lease.epoch(), note("not yours"), T0 + 1)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::StaleLease);
    assert_eq!(lease, before);
}
