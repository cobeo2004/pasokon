use super::{T0, agent, human_lease, human_requested_lease, note, reason, requested_lease};
use pasokon_core::{ErrorCode, Lease, MAX_NOTE_CHARS, Owner, Private};

#[test]
fn hand_back_from_human_returns_request_or_none_and_sets_for_agent() {
    let mut lease = human_requested_lease(T0);
    let request = lease.request().cloned().unwrap();
    let epoch = lease.epoch();
    let returned = lease
        .hand_back(epoch, note("over to you"), T0 + 2_000)
        .unwrap();
    assert_eq!(returned, Some(request));
    assert_eq!(lease.owner(), Owner::Agent);
    assert_eq!(lease.epoch(), epoch + 1);
    assert_eq!(lease.since(), T0 + 2_000);
    assert_eq!(lease.note().unwrap().for_agent, Some("A".to_string()));

    let mut lease = human_lease(T0);
    let epoch = lease.epoch();
    let returned = lease
        .hand_back(epoch, note("unasked takeover done"), T0 + 3_000)
        .unwrap();
    assert_eq!(returned, None);
    assert_eq!(lease.owner(), Owner::Agent);
    assert_eq!(lease.epoch(), epoch + 1);
    assert_eq!(lease.request(), None);
    let stored = lease.note().unwrap();
    assert_eq!(stored.for_agent, None);
    assert_eq!(
        lease.take_note("B").map(|text| text.expose().to_string()),
        Some("unasked takeover done".to_string())
    );
    assert_eq!(lease.take_note("B"), None);
}

#[test]
fn hand_back_note_for_timed_out_request_still_names_requesting_agent() {
    let mut lease = requested_lease(T0);
    let expires_at = lease.request().unwrap().expires_at;
    assert_eq!(lease.expire(expires_at), Some(agent("A")));
    let epoch = lease.epoch();
    let returned = lease
        .hand_back(epoch, note("late note"), expires_at + 100)
        .unwrap();
    let returned = returned.unwrap();
    assert_eq!(returned.agent, agent("A"));
    assert!(!returned.waiting);
    assert_eq!(lease.owner(), Owner::Agent);
    assert_eq!(lease.note().unwrap().for_agent, Some("A".to_string()));
    assert_eq!(lease.take_note("B"), None);
    assert_eq!(
        lease.take_note("A").map(|text| text.expose().to_string()),
        Some("late note".to_string())
    );
}

#[test]
fn hand_back_without_note_or_whitespace_note_stores_no_note() {
    for provided in [None, Some(Private::new("")), Some(Private::new("   \n\t"))] {
        let mut lease = requested_lease(T0);
        let epoch = lease.epoch();
        let returned = lease.hand_back(epoch, provided, T0 + 1_000).unwrap();
        assert!(returned.is_some());
        assert_eq!(lease.owner(), Owner::Agent);
        assert_eq!(lease.note(), None);
        assert_eq!(lease.take_note("A"), None);
    }
}

#[test]
fn hand_back_accepts_note_at_max_chars_and_rejects_one_more() {
    let exact = "x".repeat(MAX_NOTE_CHARS);
    let mut lease = requested_lease(T0);
    let epoch = lease.epoch();
    lease
        .hand_back(epoch, Some(Private::new(exact.clone())), T0 + 1)
        .unwrap();
    assert_eq!(
        lease.take_note("A").unwrap().expose().chars().count(),
        MAX_NOTE_CHARS
    );
    let too_long = "x".repeat(MAX_NOTE_CHARS + 1);
    let mut lease = requested_lease(T0);
    let before = lease.clone();
    let error = lease
        .hand_back(lease.epoch(), Some(Private::new(too_long)), T0 + 1)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(lease, before);
}

#[test]
fn hand_back_checks_note_length_before_stale_lease() {
    let too_long = Some(Private::new("x".repeat(MAX_NOTE_CHARS + 1)));
    let mut lease = Lease::new(T0);
    let before = lease.clone();
    let error = lease
        .hand_back(lease.epoch() - 1, too_long.clone(), T0 + 1)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(lease, before);

    let mut lease = human_lease(T0);
    let before = lease.clone();
    let error = lease.hand_back(0, too_long, T0 + 1).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(lease, before);
}

#[test]
fn take_note_is_delivered_once_and_only_to_the_right_agent() {
    let mut lease = requested_lease(T0);
    let epoch = lease.epoch();
    lease
        .hand_back(epoch, note("for A only"), T0 + 100)
        .unwrap();
    assert_eq!(lease.take_note("B"), None);
    assert_eq!(
        lease.note().map(|stored| stored.for_agent.clone()),
        Some(Some("A".to_string()))
    );
    assert_eq!(
        lease.take_note("A").map(|text| text.expose().to_string()),
        Some("for A only".to_string())
    );
    assert_eq!(lease.take_note("A"), None);
    assert_eq!(lease.note(), None);
}

#[test]
fn take_note_without_for_agent_goes_to_the_first_agent_once() {
    let mut lease = human_lease(T0);
    let epoch = lease.epoch();
    lease.hand_back(epoch, note("anyone"), T0 + 100).unwrap();
    assert_eq!(
        lease.take_note("A").map(|text| text.expose().to_string()),
        Some("anyone".to_string())
    );
    assert_eq!(lease.take_note("B"), None);
}

#[test]
fn next_take_clears_a_pending_note() {
    let mut lease = requested_lease(T0);
    let epoch = lease.epoch();
    lease.hand_back(epoch, note("pending"), T0 + 100).unwrap();
    assert!(lease.note().is_some());
    assert!(lease.take(T0 + 200));
    assert_eq!(lease.owner(), Owner::Human);
    assert_eq!(lease.note(), None);
    assert_eq!(lease.take_note("A"), None);
    let epoch = lease.epoch();
    lease.hand_back(epoch, None, T0 + 300).unwrap();
    assert_eq!(lease.take_note("A"), None);
}

#[test]
fn take_note_does_not_deliver_when_owner_is_not_agent() {
    let mut lease = requested_lease(T0);
    let epoch = lease.epoch();
    lease.hand_back(epoch, note("pending"), T0 + 100).unwrap();
    let request_epoch = lease
        .request_human(agent("A"), reason(), 15_000, T0 + 200)
        .unwrap();
    assert_eq!(lease.owner(), Owner::AgentRequestedHuman);
    assert_eq!(lease.take_note("A"), None);
    assert!(lease.note().is_some());
    assert_eq!(lease.epoch(), request_epoch);
}
