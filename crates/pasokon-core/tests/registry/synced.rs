use pasokon_core::{Backend, SpaceRecord, State, Synced};

use super::{binding, record};

fn synced(workspace_id: &str, name: &str, path: &str, ready: bool) -> Synced {
    Synced {
        workspace: binding(workspace_id, name, path),
        at: 500,
        files: 3,
        bytes: 1200,
        ready,
    }
}

fn record_with_synced(number: u64, name: &str, synced: Option<Synced>) -> SpaceRecord {
    let mut record = record(number, name, Backend::Docker);
    record.synced = synced;
    record
}

#[test]
fn state_without_synced_loads_and_round_trips_old_shape() {
    let mut state = State::new();
    state.add(record(1, "Desk", Backend::Docker)).unwrap();
    let json = state.to_json().unwrap();
    let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
    let space = value["spaces"]
        .as_object_mut()
        .unwrap()
        .values_mut()
        .next()
        .unwrap();
    space.as_object_mut().unwrap().remove("synced");
    let state = State::load(&value.to_string()).unwrap();
    let loaded = state.spaces.values().next().unwrap();
    assert_eq!(loaded.synced, None);
}

#[test]
fn state_with_synced_keeps_version_one_and_old_shape_rules() {
    let mut state = State::new();
    let mut one = record_with_synced(1, "Desk", Some(synced("ws-1", "One", "/host/one", true)));
    one.binding = Some(binding("ws-1", "One", "/host/one"));
    state.add(one).unwrap();
    let json = state.to_json().unwrap();
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(value["version"], serde_json::json!(1));
    let loaded = State::load(&json).unwrap();
    assert_eq!(loaded, state);
    let mut bad: serde_json::Value = serde_json::from_str(&json).unwrap();
    bad["version"] = serde_json::json!(2);
    assert!(State::load(&bad.to_string()).is_err());
}

#[test]
fn synced_workspace_may_match_the_bound_workspace_and_other_records() {
    let mut state = State::new();
    let mut one = record_with_synced(1, "Desk", Some(synced("ws-1", "One", "/host/one", false)));
    one.binding = Some(binding("ws-1", "One", "/host/one"));
    state.add(one).unwrap();
    let mut two = record(2, "Other", Backend::Docker);
    two.synced = Some(synced("ws-1", "One", "/host/one", false));
    state.add(two).unwrap();
    let json = state.to_json().unwrap();
    assert!(State::load(&json).is_ok());
}

#[test]
fn sync_workspaces_refreshes_synced_workspace_name_and_path_by_id() {
    let mut state = State::new();
    let one = record_with_synced(1, "Desk", Some(synced("ws-1", "Old", "/old", true)));
    state.add(one).unwrap();
    let list = vec![binding("ws-1", "New", "/new")];
    let removed = state.sync_workspaces(&list, true);
    assert!(removed.is_empty());
    let record = state.spaces.values().next().unwrap();
    assert_eq!(record.binding, None);
    let synced = record.synced.as_ref().unwrap();
    assert_eq!(synced.workspace.workspace_id, "ws-1");
    assert_eq!(synced.workspace.name, "New");
    assert_eq!(synced.workspace.path, "/new");
    assert!(synced.ready);
}

#[test]
fn synced_debug_hides_workspace_name_and_path() {
    let value = synced("ws-secret", "Secret Name", "/secret/path", true);
    let text = format!("{value:?}");
    for private in ["Secret Name", "/secret/path", "ws-secret"] {
        assert!(!text.contains(private), "{text}");
    }
    assert!(text.contains("[private]"), "{text}");
}

#[test]
fn synced_serde_round_trips() {
    let record: SpaceRecord =
        record_with_synced(1, "Desk", Some(synced("ws-1", "One", "/host/one", true)));
    let json = serde_json::to_string(&record).unwrap();
    let back: SpaceRecord = serde_json::from_str(&json).unwrap();
    assert_eq!(back, record);
}
