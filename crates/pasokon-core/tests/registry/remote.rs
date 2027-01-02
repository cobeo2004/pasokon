use super::{id, record};
use pasokon_core::{Backend, ErrorCode, Private, SpaceRecord, State};
use serde_json::{Map, Value, json};

const ADDRESS: &str = "https://remote.example:8443/prefix";
const TOKEN: &str = "REMOTE_TOKEN_7f3a";

fn remote_record(number: u64, address: &str) -> SpaceRecord {
    let mut record = record(number, "Remote desk", Backend::Remote);
    record.remote_address = Some(Private::new(address));
    record
}

fn document(records: Vec<SpaceRecord>) -> String {
    let mut spaces = Map::new();
    for record in records {
        spaces.insert(
            record.id.to_string(),
            serde_json::to_value(&record).unwrap(),
        );
    }
    json!({"version": 1, "spaces": Value::Object(spaces)}).to_string()
}

#[test]
fn old_state_without_remote_address_loads() {
    let saved = record(1, "Docker desk", Backend::Docker);
    let value = serde_json::to_value(&saved).unwrap();
    assert!(value.get("remote_address").is_none());
    assert!(!value.to_string().contains(TOKEN));
    let loaded = State::load(&document(vec![saved.clone()])).unwrap();
    assert_eq!(loaded.spaces.get(&id(1)).unwrap().remote_address, None);
    assert_eq!(loaded.spaces.get(&id(1)), Some(&saved));
}

#[test]
fn remote_state_round_trips_and_never_holds_the_token() {
    let mut state = State::new();
    state.add(remote_record(1, ADDRESS)).unwrap();
    let json = state.to_json().unwrap();
    assert!(json.contains(ADDRESS), "address is saved as text");
    assert!(!json.contains(TOKEN), "the token is never saved");
    assert!(!json.contains("\"token\""));
    let loaded = State::load(&json).unwrap();
    let stored = loaded.spaces.get(&id(1)).unwrap();
    assert_eq!(stored.remote_address.as_ref().unwrap().expose(), ADDRESS);
    assert!(!format!("{loaded:?}").contains(ADDRESS));
}

#[test]
fn remote_record_without_an_address_is_unreadable() {
    let remote = record(1, "Remote desk", Backend::Remote);
    for json in [
        document(vec![remote.clone()]),
        document(vec![remote]).replace(
            "\"backend\":\"remote\"",
            "\"backend\":\"remote\",\"remote_address\":null",
        ),
    ] {
        let error = State::load(&json).unwrap_err();
        assert_eq!(error.code, ErrorCode::BackendFailed);
        assert_eq!(error.message, "The state file could not be read.");
    }
}

#[test]
fn a_non_remote_record_with_an_address_is_unreadable() {
    let mut docker = record(1, "Docker desk", Backend::Docker);
    docker.remote_address = Some(Private::new(ADDRESS));
    let error = State::load(&document(vec![docker])).unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The state file could not be read.");
}

#[test]
fn a_repeated_remote_address_is_refused() {
    let mut state = State::new();
    state.add(remote_record(1, ADDRESS)).unwrap();
    let error = state.add(remote_record(2, ADDRESS)).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(error.message, "This computer is already in pasokon.");
    state
        .add(remote_record(2, "https://other.example"))
        .unwrap();
    state.add(record(3, "Docker one", Backend::Docker)).unwrap();
    state.add(record(4, "Docker two", Backend::Docker)).unwrap();
}
