use super::{id, record, with_binding};
use pasokon_core::{AgentRef, Backend, ErrorCode, Lease, Private, STATE_VERSION, State};
use serde_json::json;

#[test]
fn state_new_and_json_round_trip_preserves_records_and_leases() {
    let empty = State::new();
    assert_eq!(empty.version, STATE_VERSION);
    assert_eq!(STATE_VERSION, 1);
    assert!(empty.spaces.is_empty());
    let json = empty.to_json().unwrap();
    assert_eq!(State::load(&json).unwrap(), empty);

    let mut lease = Lease::new(1_000);
    let agent = AgentRef {
        id: "A".to_string(),
        label: "Agent A".to_string(),
    };
    lease
        .request_human(agent, Private::new("reason"), 15_000, 1_000)
        .unwrap();
    assert!(lease.take(2_000));
    let mut state = State::new();
    let mut docker = record(1, "Docker desk", Backend::Docker);
    docker.lease = lease;
    state
        .add(with_binding(docker, "ws-1", "Workspace", "/work/one"))
        .unwrap();
    state
        .add(record(2, "Remote desk", Backend::Remote))
        .unwrap();
    let json = state.to_json().unwrap();
    let loaded = State::load(&json).unwrap();
    assert_eq!(loaded, state);
    assert_eq!(
        loaded.spaces.get(&id(1)).unwrap().lease.owner(),
        pasokon_core::Owner::Human
    );
}

#[test]
fn state_load_rejects_bad_json_version_and_mismatched_keys() {
    for bad in [
        "",
        "{not json",
        "null",
        "[]",
        "{\"version\":1}",
        "{\"version\":2,\"spaces\":{}}",
        "{\"version\":0,\"spaces\":{}}",
        "{\"version\":\"1\",\"spaces\":{}}",
    ] {
        let error = State::load(bad).unwrap_err();
        assert_eq!(error.code, ErrorCode::BackendFailed);
        assert_eq!(error.message, "The state file could not be read.");
    }

    let stored = record(1, "Desk", Backend::Docker);
    let stored_value = serde_json::to_value(&stored).unwrap();
    let mut spaces = serde_json::Map::new();
    spaces.insert(id(2).to_string(), stored_value.clone());
    let doc = json!({"version": 1, "spaces": spaces});
    let error = State::load(&doc.to_string()).unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The state file could not be read.");

    let mut bad_key_spaces = serde_json::Map::new();
    bad_key_spaces.insert("not-an-id".to_string(), stored_value.clone());
    let doc = json!({"version": 1, "spaces": bad_key_spaces});
    let error = State::load(&doc.to_string()).unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);

    let mut bad_record = stored_value;
    bad_record["id"] = json!("not-an-id");
    let mut bad_id_spaces = serde_json::Map::new();
    bad_id_spaces.insert(id(1).to_string(), bad_record);
    let doc = json!({"version": 1, "spaces": bad_id_spaces});
    let error = State::load(&doc.to_string()).unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
}

#[test]
fn state_add_trims_name_and_rejects_bad_names_duplicate_ids_and_workspaces() {
    let mut state = State::new();
    state
        .add(record(1, "  Desk one  ", Backend::Docker))
        .unwrap();
    assert_eq!(state.spaces.get(&id(1)).unwrap().name, "Desk one");
    assert_eq!(state.spaces.len(), 1);

    state.add(record(2, "a", Backend::Docker)).unwrap();
    let eighty = "x".repeat(80);
    state.add(record(3, &eighty, Backend::Docker)).unwrap();
    assert_eq!(state.spaces.get(&id(3)).unwrap().name.len(), 80);

    let len_before = state.spaces.len();
    for bad_name in [
        String::new(),
        "   ".to_string(),
        "x".repeat(81),
        "é".repeat(81),
    ] {
        let error = state
            .add(record(10, &bad_name, Backend::Docker))
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
    }
    assert_eq!(state.spaces.len(), len_before);
    let eighty_unicode = "é".repeat(80);
    state
        .add(record(4, &eighty_unicode, Backend::Docker))
        .unwrap();
    assert_eq!(state.spaces.get(&id(4)).unwrap().name.chars().count(), 80);

    let error = state
        .add(record(1, "Duplicate", Backend::Docker))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(state.spaces.get(&id(1)).unwrap().name, "Desk one");

    state
        .add(with_binding(
            record(5, "Bound A", Backend::Docker),
            "ws-1",
            "Workspace One",
            "/work/one",
        ))
        .unwrap();
    let error = state
        .add(with_binding(
            record(6, "Bound B", Backend::Docker),
            "ws-1",
            "Workspace One",
            "/work/one",
        ))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert!(!state.spaces.contains_key(&id(6)));
    state
        .add(with_binding(
            record(7, "Bound C", Backend::Docker),
            "ws-2",
            "Workspace Two",
            "/work/two",
        ))
        .unwrap();
    state.add(record(8, "Standalone", Backend::Docker)).unwrap();
    state.add(record(9, "Standalone", Backend::Docker)).unwrap();
}

#[test]
fn state_keep_clears_removed_workspace_and_remove_returns_the_record() {
    let mut state = State::new();
    state
        .add(with_binding(
            record(1, "Desk", Backend::Docker),
            "ws-1",
            "Workspace One",
            "/work/one",
        ))
        .unwrap();
    assert_eq!(state.workspace_removed("ws-1"), Some(id(1)));
    assert_eq!(
        state.spaces.get(&id(1)).unwrap().removed_workspace,
        Some("Workspace One".to_string())
    );
    state.keep(id(1)).unwrap();
    assert_eq!(state.spaces.get(&id(1)).unwrap().removed_workspace, None);
    state.keep(id(1)).unwrap();
    let error = state.keep(id(99)).unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceNotFound);

    let stored = state.spaces.get(&id(1)).cloned().unwrap();
    let removed = state.remove(id(1)).unwrap();
    assert_eq!(removed, stored);
    assert!(!state.spaces.contains_key(&id(1)));
    let error = state.remove(id(1)).unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceNotFound);
    let error = state.remove(id(99)).unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceNotFound);
}
