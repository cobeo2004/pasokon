use super::{id, record, with_binding};
use pasokon_core::{AgentRef, Backend, ErrorCode, Lease, Private, STATE_VERSION, State};
use serde_json::{Value, json};

const MARKER: &str = "STATE_FILE_MARKER_9b2c";

fn full_state_json() -> Value {
    let record = json!({
        "id": id(1).to_string(),
        "name": format!("Desk {MARKER}"),
        "backend": "docker",
        "guest": "linux",
        "paused_by_person": false,
        "binding": {"workspace_id": "ws-1", "name": "Workspace", "path": "/work/one"},
        "removed_workspace": format!("Old {MARKER}"),
        "lease": {
            "owner": "agent",
            "epoch": 2,
            "since": 1000,
            "request": {
                "agent": {"id": "A", "label": "Agent A"},
                "reason": MARKER,
                "requested_at": 1000,
                "expires_at": 16000,
                "waiting": true
            },
            "last_agent": {"agent": {"id": "A", "label": "Agent A"}, "at": 1000},
            "writer": {"agent_id": "A", "last_change_at": 1000},
            "notes": [{"for_agent": "A", "text": MARKER}]
        },
        "created_at": 100,
        "last_active_at": 200
    });
    let mut spaces = serde_json::Map::new();
    spaces.insert(id(1).to_string(), record);
    json!({"version": 1, "spaces": spaces})
}

fn collect_removable_keys(value: &Value, pointer: &str, pointers: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                let path = format!("{pointer}/{key}");
                if pointer != "/spaces" {
                    pointers.push(path.clone());
                }
                collect_removable_keys(child, &path, pointers);
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                collect_removable_keys(item, &format!("{pointer}/{index}"), pointers);
            }
        }
        _ => {}
    }
}

fn remove_pointer_key(document: &mut Value, pointer: &str) -> bool {
    let Some((parent, key)) = pointer.rsplit_once('/') else {
        return false;
    };
    let parent_value = if parent.is_empty() {
        document
    } else {
        match document.pointer_mut(parent) {
            Some(value) => value,
            None => return false,
        }
    };
    parent_value
        .as_object_mut()
        .is_some_and(|object| object.remove(key).is_some())
}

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
    let mut remote = record(2, "Remote desk", Backend::Remote);
    remote.remote_address = Some(pasokon_core::Private::new("https://remote.example"));
    state.add(remote).unwrap();
    let json = state.to_json().unwrap();
    let loaded = State::load(&json).unwrap();
    assert_eq!(loaded, state);
    assert_eq!(
        loaded.spaces.get(&id(1)).unwrap().lease.owner(),
        pasokon_core::Owner::Human
    );
}

#[test]
fn state_round_trip_preserves_paused_by_person() {
    let mut state = State::new();
    let mut paused = record(1, "Paused desk", Backend::Docker);
    paused.paused_by_person = true;
    state.add(paused).unwrap();
    let loaded = State::load(&state.to_json().unwrap()).unwrap();
    let stored = loaded.spaces.get(&id(1)).unwrap();
    assert!(stored.paused_by_person);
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

#[test]
fn state_load_requires_every_saved_field_even_when_nullable() {
    let full = full_state_json();
    assert!(State::load(&full.to_string()).is_ok());
    let mut pointers = Vec::new();
    collect_removable_keys(&full, "", &mut pointers);
    assert!(pointers.len() > 25);
    for pointer in pointers {
        let mut document = full.clone();
        assert!(remove_pointer_key(&mut document, &pointer), "{pointer}");
        let error = State::load(&document.to_string()).unwrap_err();
        assert_eq!(error.code, ErrorCode::BackendFailed, "{pointer}");
        assert_eq!(
            error.message, "The state file could not be read.",
            "{pointer}"
        );
        assert!(!error.message.contains(MARKER), "{pointer}");
    }
}

#[test]
fn state_load_accepts_null_for_every_nullable_field() {
    let mut document = full_state_json();
    let space = id(1).to_string();
    for pointer in [
        format!("/spaces/{space}/binding"),
        format!("/spaces/{space}/removed_workspace"),
        format!("/spaces/{space}/lease/request"),
        format!("/spaces/{space}/lease/last_agent"),
        format!("/spaces/{space}/lease/writer"),
        format!("/spaces/{space}/lease/notes/0/for_agent"),
    ] {
        let Some(value) = document.pointer_mut(&pointer) else {
            panic!("missing {pointer}");
        };
        *value = Value::Null;
    }
    let loaded = State::load(&document.to_string()).unwrap();
    let record = loaded.spaces.get(&id(1)).unwrap();
    assert_eq!(record.binding, None);
    assert_eq!(record.removed_workspace, None);
    assert_eq!(record.lease.request(), None);
    assert_eq!(record.lease.last_agent(), None);
    assert_eq!(record.lease.pen_holder(1000), None);
    assert_eq!(record.lease.notes().len(), 1);
    assert_eq!(record.lease.notes().first().unwrap().for_agent, None);
    assert_eq!(record.lease.notes().first().unwrap().text.expose(), MARKER);
}

#[test]
fn state_load_refuses_two_spaces_bound_to_one_workspace() {
    let mut document = full_state_json();
    let first = id(1).to_string();
    let mut second = document["spaces"][&first].clone();
    second["id"] = json!(id(2).to_string());
    second["name"] = json!("Second desk");
    let spaces = document["spaces"].as_object_mut().unwrap();
    spaces.insert(id(2).to_string(), second);
    let error = State::load(&document.to_string()).unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The state file could not be read.");
    assert!(!error.message.contains(MARKER));
    assert!(!error.message.contains("ws-1"));
}
