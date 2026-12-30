use pasokon_core::{
    AgentRef, CallKind, ErrorCode, Lease, MAX_NOTE_CHARS, MAX_REASON_CHARS, MAX_TAKEOVER_MS,
    MIN_TAKEOVER_MS, Owner, Private, Request, Seen, WRITER_HOLD_MS, Writer,
};

const T0: u64 = 1_000_000;

fn agent(id: &str) -> AgentRef {
    AgentRef {
        id: id.to_string(),
        label: format!("Agent {id}"),
    }
}

fn reason() -> Private {
    Private::new("I need a person to sign in.")
}

fn note(text: &str) -> Option<Private> {
    Some(Private::new(text))
}

fn requested_lease(now: u64) -> Lease {
    let mut lease = Lease::new(now);
    lease
        .request_human(agent("A"), reason(), 15_000, now)
        .unwrap();
    lease
}

fn human_requested_lease(now: u64) -> Lease {
    let mut lease = requested_lease(now);
    assert!(lease.take(now + 10));
    lease
}

fn human_lease(now: u64) -> Lease {
    let mut lease = Lease::new(now);
    assert!(lease.take(now));
    lease
}

#[test]
fn lease_new_starts_with_agent_owner_and_epoch_one() {
    let lease = Lease::new(T0);
    assert_eq!(lease.owner(), Owner::Agent);
    assert_eq!(lease.epoch(), 1);
    assert_eq!(lease.since(), T0);
    assert_eq!(lease.request(), None);
    assert_eq!(lease.last_agent(), None);
    assert_eq!(lease.writer(), None);
    assert_eq!(lease.note(), None);
    assert_eq!(lease.running_changes(), 0);
}

// take

#[test]
fn take_from_agent_sets_human_bumps_epoch_and_clears_pending_note() {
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
    assert!(lease.note().is_some());
    let before_take = lease.clone();
    assert!(lease.take(T0 + 1_000));
    assert_eq!(lease.owner(), Owner::Human);
    assert_eq!(lease.epoch(), epoch + 2);
    assert_eq!(lease.since(), T0 + 1_000);
    assert_eq!(lease.request(), None);
    assert_eq!(lease.last_agent(), last_agent.as_ref());
    assert_eq!(lease.writer(), None);
    assert_eq!(lease.running_changes(), 0);
    assert_eq!(lease.note(), None);
    assert_eq!(lease.owner(), Owner::Human);
    assert_ne!(before_take.note(), None);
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
    assert_eq!(lease.note(), before.note());
    assert_eq!(lease.writer(), None);
    assert_eq!(lease.running_changes(), 0);
}

#[test]
fn take_from_human_changes_nothing_and_returns_false() {
    let mut lease = human_lease(T0);
    let before = lease.clone();
    assert!(!lease.take(T0 + 5_000));
    assert_eq!(lease, before);
}

// request_human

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
    assert_eq!(lease.writer(), None);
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

// expire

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
    assert_eq!(lease.writer(), None);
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

// hand_back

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
    assert_eq!(lease.writer(), None);
    assert_eq!(lease.running_changes(), 0);
    let stored = lease.note().unwrap();
    assert_eq!(stored.for_agent, Some("A".to_string()));
    assert_eq!(stored.text.expose(), "done, thanks");
    assert_eq!(
        lease.take_note("A").map(|text| text.expose().to_string()),
        Some("done, thanks".to_string())
    );
    assert_eq!(lease.note(), None);
}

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

// check_call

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
    lease
        .check_call(agent("A"), CallKind::Read, T0 + 10)
        .unwrap();
    assert_eq!(
        lease.last_agent(),
        Some(&Seen {
            agent: agent("A"),
            at: T0 + 10,
        })
    );
    assert_eq!(lease.writer(), None);
    assert_eq!(lease.running_changes(), 0);
    assert_eq!(lease.owner(), Owner::Agent);
    assert_eq!(lease.epoch(), epoch);
    assert_eq!(lease.since(), T0);
}

#[test]
fn check_call_change_makes_the_writer_and_counts_running_changes() {
    let mut lease = Lease::new(T0);
    let epoch = lease.epoch();
    lease
        .check_call(agent("A"), CallKind::Change, T0 + 10)
        .unwrap();
    assert_eq!(
        lease.writer(),
        Some(&Writer {
            agent_id: "A".to_string(),
            last_change_at: T0 + 10,
        })
    );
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

    lease
        .check_call(agent("A"), CallKind::Change, T0 + 20)
        .unwrap();
    assert_eq!(lease.running_changes(), 2);
    assert_eq!(
        lease.writer(),
        Some(&Writer {
            agent_id: "A".to_string(),
            last_change_at: T0 + 20,
        })
    );
}

#[test]
fn check_call_reading_is_allowed_while_another_agent_holds_the_pen() {
    let mut lease = Lease::new(T0);
    lease.check_call(agent("A"), CallKind::Change, T0).unwrap();
    lease
        .check_call(agent("B"), CallKind::Read, T0 + 1)
        .unwrap();
    assert_eq!(lease.last_agent().unwrap().agent, agent("B"));
    assert_eq!(lease.writer().unwrap().agent_id, "A");
    assert_eq!(lease.running_changes(), 1);
}

// end_change

#[test]
fn end_change_with_matching_epoch_and_writer_decrements_and_updates_time() {
    let mut lease = Lease::new(T0);
    let epoch = lease.epoch();
    lease
        .check_call(agent("A"), CallKind::Change, T0 + 10)
        .unwrap();
    lease
        .check_call(agent("A"), CallKind::Change, T0 + 20)
        .unwrap();
    lease.end_change("A", epoch, T0 + 100);
    assert_eq!(lease.running_changes(), 1);
    assert_eq!(lease.writer().unwrap().last_change_at, T0 + 100);
    assert_eq!(lease.owner(), Owner::Agent);
    assert_eq!(lease.epoch(), epoch);
    assert_eq!(lease.last_agent().unwrap().at, T0 + 20);
    lease.end_change("A", epoch, T0 + 200);
    assert_eq!(lease.running_changes(), 0);
    assert_eq!(lease.writer().unwrap().last_change_at, T0 + 200);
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
    assert_eq!(lease.writer(), None);
    assert_eq!(lease.running_changes(), 0);
}

// check_input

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

// take_note and notes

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

// pen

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
    assert_eq!(lease.writer().unwrap().agent_id, "A");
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
    assert_eq!(lease.writer().unwrap().agent_id, "B");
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
    assert_eq!(lease.writer().unwrap().agent_id, "B");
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

// restart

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
    assert_eq!(loaded.writer(), lease.writer());
    assert_eq!(loaded.running_changes(), 0);
    let error = loaded
        .check_call(agent("B"), CallKind::Change, T0 + 100 + WRITER_HOLD_MS - 1)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceBusy);
    loaded
        .check_call(agent("B"), CallKind::Change, T0 + 100 + WRITER_HOLD_MS)
        .unwrap();
    assert_eq!(loaded.writer().unwrap().agent_id, "B");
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
    assert_eq!(loaded.note(), lease.note());
    assert_eq!(loaded.note().unwrap().for_agent, Some("A".to_string()));
}
