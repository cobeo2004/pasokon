use super::{T0, agent, human_lease, human_requested_lease, note, reason, requested_lease, texts};
use pasokon_core::{
    Backend, ErrorCode, Guest, Lease, MAX_NOTE_CHARS, Owner, Private, SpaceId, SpaceRecord, State,
};

fn add_note(lease: &mut Lease, agent_id: Option<&str>, text: &str, now: u64) {
    match agent_id {
        Some(id) => {
            lease
                .request_human(agent(id), reason(), 15_000, now)
                .unwrap();
        }
        None => {
            assert!(lease.take(now));
        }
    }
    let epoch = lease.epoch();
    lease
        .hand_back(epoch, Some(Private::new(text)), now + 1)
        .unwrap();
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
    assert_eq!(
        lease.notes().first().unwrap().for_agent,
        Some("A".to_string())
    );

    let mut lease = human_lease(T0);
    let epoch = lease.epoch();
    let returned = lease
        .hand_back(epoch, note("unasked takeover done"), T0 + 3_000)
        .unwrap();
    assert_eq!(returned, None);
    assert_eq!(lease.owner(), Owner::Agent);
    assert_eq!(lease.epoch(), epoch + 1);
    assert_eq!(lease.request(), None);
    assert_eq!(lease.notes().first().unwrap().for_agent, None);
    assert_eq!(
        texts(lease.take_notes("B")),
        vec!["unasked takeover done".to_string()]
    );
    assert!(lease.take_notes("B").is_empty());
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
    assert_eq!(
        lease.notes().first().unwrap().for_agent,
        Some("A".to_string())
    );
    assert!(lease.take_notes("B").is_empty());
    assert_eq!(texts(lease.take_notes("A")), vec!["late note".to_string()]);
}

#[test]
fn hand_back_without_note_or_whitespace_note_stores_no_note() {
    for provided in [None, Some(Private::new("")), Some(Private::new("   \n\t"))] {
        let mut lease = requested_lease(T0);
        let epoch = lease.epoch();
        let returned = lease.hand_back(epoch, provided, T0 + 1_000).unwrap();
        assert!(returned.is_some());
        assert_eq!(lease.owner(), Owner::Agent);
        assert!(lease.notes().is_empty());
        assert!(lease.take_notes("A").is_empty());
    }
}

#[test]
fn hand_back_accepts_note_at_max_chars_and_rejects_one_more() {
    let exact = "x".repeat(MAX_NOTE_CHARS);
    let mut lease = requested_lease(T0);
    let epoch = lease.epoch();
    lease
        .hand_back(epoch, Some(Private::new(exact)), T0 + 1)
        .unwrap();
    let delivered = lease.take_notes("A");
    assert_eq!(delivered.len(), 1);
    assert_eq!(
        delivered.first().unwrap().expose().chars().count(),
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
fn take_notes_is_delivered_once_and_only_to_the_right_agent() {
    let mut lease = requested_lease(T0);
    let epoch = lease.epoch();
    lease
        .hand_back(epoch, note("for A only"), T0 + 100)
        .unwrap();
    assert!(lease.take_notes("B").is_empty());
    assert_eq!(
        lease.notes().first().unwrap().for_agent,
        Some("A".to_string())
    );
    assert_eq!(texts(lease.take_notes("A")), vec!["for A only".to_string()]);
    assert!(lease.take_notes("A").is_empty());
    assert!(lease.notes().is_empty());
}

#[test]
fn take_notes_without_for_agent_goes_to_the_first_agent_once() {
    let mut lease = human_lease(T0);
    let epoch = lease.epoch();
    lease.hand_back(epoch, note("anyone"), T0 + 100).unwrap();
    assert_eq!(texts(lease.take_notes("A")), vec!["anyone".to_string()]);
    assert!(lease.take_notes("B").is_empty());
}

#[test]
fn take_and_hand_back_leave_notes_alone() {
    for provided in [None, Some(Private::new("")), Some(Private::new("   \n"))] {
        let mut lease = requested_lease(T0);
        let epoch = lease.epoch();
        lease.hand_back(epoch, note("pending"), T0 + 100).unwrap();
        let notes = lease.notes().to_vec();
        assert!(lease.take(T0 + 200));
        assert_eq!(lease.owner(), Owner::Human);
        assert_eq!(lease.notes(), notes.as_slice());
        let epoch = lease.epoch();
        lease.hand_back(epoch, provided, T0 + 300).unwrap();
        assert_eq!(lease.notes(), notes.as_slice());
        assert_eq!(texts(lease.take_notes("A")), vec!["pending".to_string()]);
    }
}

#[test]
fn take_notes_does_not_deliver_when_owner_is_not_agent() {
    let mut lease = requested_lease(T0);
    let epoch = lease.epoch();
    lease.hand_back(epoch, note("pending"), T0 + 100).unwrap();
    let request_epoch = lease
        .request_human(agent("A"), reason(), 15_000, T0 + 200)
        .unwrap();
    assert_eq!(lease.owner(), Owner::AgentRequestedHuman);
    assert!(lease.take_notes("A").is_empty());
    assert_eq!(lease.notes().len(), 1);
    assert_eq!(lease.epoch(), request_epoch);
    assert!(lease.take(T0 + 300));
    assert_eq!(lease.owner(), Owner::Human);
    assert!(lease.take_notes("A").is_empty());
    assert_eq!(lease.notes().len(), 1);
    assert_eq!(lease.epoch(), request_epoch + 1);
}

#[test]
fn take_notes_returns_notes_for_agent_and_any_oldest_first() {
    let mut lease = Lease::new(T0);
    add_note(&mut lease, None, "any", T0);
    add_note(&mut lease, Some("A"), "for A", T0 + 10);
    add_note(&mut lease, Some("B"), "for B", T0 + 20);
    assert_eq!(
        texts(lease.take_notes("A")),
        vec!["any".to_string(), "for A".to_string()]
    );
    assert_eq!(lease.notes().len(), 1);
    assert_eq!(
        lease.notes().first().unwrap().for_agent,
        Some("B".to_string())
    );
    assert!(lease.take_notes("A").is_empty());
    assert_eq!(texts(lease.take_notes("B")), vec!["for B".to_string()]);
    assert!(lease.notes().is_empty());
}

#[test]
fn a_note_survives_b_request_and_hand_back_and_b_never_sees_it() {
    let mut lease = Lease::new(T0);
    add_note(&mut lease, Some("A"), "for A", T0);
    let notes_before = lease.notes().to_vec();
    lease
        .request_human(agent("B"), reason(), 15_000, T0 + 10)
        .unwrap();
    assert_eq!(lease.owner(), Owner::AgentRequestedHuman);
    assert_eq!(lease.notes(), notes_before.as_slice());
    assert!(lease.take_notes("A").is_empty());
    assert!(lease.take_notes("B").is_empty());
    let epoch = lease.epoch();
    lease.hand_back(epoch, note("for B"), T0 + 20).unwrap();
    assert_eq!(lease.notes().len(), 2);
    assert_eq!(
        lease.notes().first().unwrap().for_agent,
        Some("A".to_string())
    );
    assert_eq!(
        lease.notes().get(1).unwrap().for_agent,
        Some("B".to_string())
    );
    assert_eq!(texts(lease.take_notes("B")), vec!["for B".to_string()]);
    assert_eq!(lease.notes().len(), 1);
    assert_eq!(texts(lease.take_notes("A")), vec!["for A".to_string()]);
}

#[test]
fn new_note_replaces_only_the_unread_note_for_the_same_recipient() {
    let mut lease = Lease::new(T0);
    add_note(&mut lease, None, "any one", T0);
    add_note(&mut lease, Some("A"), "A old", T0 + 10);
    add_note(&mut lease, Some("B"), "B only", T0 + 20);
    add_note(&mut lease, Some("A"), "A new", T0 + 30);
    let recipients: Vec<Option<&str>> = lease
        .notes()
        .iter()
        .map(|note| note.for_agent.as_deref())
        .collect();
    assert_eq!(recipients, vec![None, Some("B"), Some("A")]);
    assert_eq!(lease.notes().last().unwrap().text.expose(), "A new");
    add_note(&mut lease, None, "any two", T0 + 40);
    let recipients: Vec<Option<&str>> = lease
        .notes()
        .iter()
        .map(|note| note.for_agent.as_deref())
        .collect();
    assert_eq!(recipients, vec![Some("B"), Some("A"), None]);
    assert_eq!(lease.notes().last().unwrap().text.expose(), "any two");
    assert_eq!(
        texts(lease.take_notes("A")),
        vec!["A new".to_string(), "any two".to_string()]
    );
    assert_eq!(texts(lease.take_notes("B")), vec!["B only".to_string()]);
}

#[test]
fn no_more_than_eight_notes_are_kept_and_a_ninth_drops_the_oldest() {
    let mut lease = Lease::new(T0);
    for index in 1..=9u64 {
        let id = format!("A{index}");
        add_note(
            &mut lease,
            Some(&id),
            &format!("note {index}"),
            T0 + index * 10,
        );
    }
    assert_eq!(lease.notes().len(), 8);
    assert_eq!(
        lease.notes().first().unwrap().for_agent,
        Some("A2".to_string())
    );
    assert_eq!(
        lease.notes().last().unwrap().for_agent,
        Some("A9".to_string())
    );
    assert!(lease.take_notes("A1").is_empty());
    assert_eq!(texts(lease.take_notes("A2")), vec!["note 2".to_string()]);
}

#[test]
fn notes_survive_a_save_and_load() {
    let mut lease = Lease::new(T0);
    add_note(&mut lease, Some("A"), "first", T0);
    add_note(&mut lease, None, "second", T0 + 10);
    let expected = lease.notes().to_vec();
    let space = SpaceId::from_bytes([1; 8]);
    let record = SpaceRecord {
        id: space,
        name: "Desk".to_string(),
        backend: Backend::Docker,
        guest: Guest::Linux,
        paused_by_person: false,
        binding: None,
        removed_workspace: None,
        lease,
        created_at: 1,
        last_active_at: 2,
        remote_address: None,
        synced: None,
    };
    let mut state = State::new();
    state.add(record).unwrap();
    let loaded = State::load(&state.to_json().unwrap()).unwrap();
    let mut loaded_lease = loaded.spaces.get(&space).unwrap().lease.clone();
    assert_eq!(loaded_lease.notes(), expected.as_slice());
    assert_eq!(
        texts(loaded_lease.take_notes("A")),
        vec!["first".to_string(), "second".to_string()]
    );
    assert!(loaded_lease.notes().is_empty());
}

#[test]
fn has_note_for_checks_owner_recipient_and_take() {
    let mut lease = Lease::new(T0);
    assert!(!lease.has_note_for("A"));

    add_note(&mut lease, Some("A"), "for A", T0 + 10);
    assert!(lease.has_note_for("A"));
    assert!(!lease.has_note_for("B"));
    assert_eq!(texts(lease.take_notes("A")), vec!["for A".to_string()]);
    assert!(!lease.has_note_for("A"));

    let mut lease = Lease::new(T0);
    add_note(&mut lease, None, "any", T0 + 10);
    assert!(lease.has_note_for("A"));
    assert!(lease.has_note_for("B"));
    assert_eq!(texts(lease.take_notes("B")), vec!["any".to_string()]);
    assert!(!lease.has_note_for("A"));

    let mut lease = Lease::new(T0);
    add_note(&mut lease, Some("A"), "for A", T0 + 10);
    assert!(lease.take(T0 + 20));
    assert!(!lease.has_note_for("A"));
    assert!(!lease.has_note_for("B"));
    let epoch = lease.epoch();
    lease.hand_back(epoch, None, T0 + 30).unwrap();
    assert!(lease.has_note_for("A"));

    let mut lease = Lease::new(T0);
    add_note(&mut lease, Some("A"), "for A", T0 + 10);
    lease
        .request_human(agent("B"), reason(), 15_000, T0 + 20)
        .unwrap();
    assert!(!lease.has_note_for("A"));
}

#[test]
fn has_note_for_does_not_take_notes_when_asked_twice() {
    let mut lease = Lease::new(T0);
    add_note(&mut lease, None, "any", T0 + 10);
    let before = lease.clone();
    assert!(lease.has_note_for("A"));
    assert!(lease.has_note_for("A"));
    assert_eq!(lease, before);
    assert_eq!(texts(lease.take_notes("A")), vec!["any".to_string()]);
}
