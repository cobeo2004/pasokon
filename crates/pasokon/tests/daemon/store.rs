use pasokon::daemon::Store;
use pasokon_core::{Backend, Guest, Lease, SpaceId, SpaceRecord, State};
use std::fs;
use std::path::Path;

fn record(number: u64, name: &str) -> SpaceRecord {
    SpaceRecord {
        id: SpaceId::from_bytes(number.to_be_bytes()),
        name: name.to_string(),
        backend: Backend::Docker,
        guest: Guest::Linux,
        paused_by_person: false,
        binding: None,
        removed_workspace: None,
        lease: Lease::new(1_000),
        created_at: 100,
        last_active_at: 200,
        remote_address: None,
        synced: None,
    }
}

fn state_with(number: u64, name: &str) -> State {
    let mut state = State::new();
    state.add(record(number, name)).unwrap();
    state
}

fn temp_files(dir: &Path) -> Vec<String> {
    let mut names = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.contains(".state.tmp-") {
            names.push(name);
        }
    }
    names
}

#[test]
fn store_saves_with_mode_0600_and_no_temp_file_left() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.json");
    let store = Store::new(&path);
    store.save(&state_with(1, "Desk one")).unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    assert!(temp_files(dir.path()).is_empty());
    let loaded = store.load().unwrap();
    assert!(loaded.set_aside.is_none());
    assert_eq!(loaded.state, state_with(1, "Desk one"));

    store.save(&state_with(2, "Desk two")).unwrap();
    let loaded = store.load().unwrap();
    assert_eq!(loaded.state, state_with(2, "Desk two"));
    assert!(temp_files(dir.path()).is_empty());
}

#[test]
fn store_missing_file_is_empty_state() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("state.json"));
    let loaded = store.load().unwrap();
    assert_eq!(loaded.state, State::new());
    assert!(loaded.set_aside.is_none());
}

#[test]
fn store_sets_a_refused_file_aside_without_losing_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.json");
    let bytes = b"{\"version\":1,\"spaces\":{\"broken\": true}}";
    fs::write(&path, bytes).unwrap();
    let store = Store::new(&path);
    let loaded = store.load().unwrap();
    assert_eq!(loaded.state, State::new());
    let set_aside = loaded.set_aside.expect("broken file set aside");
    assert_eq!(set_aside.parent(), Some(dir.path()));
    let name = set_aside.file_name().unwrap().to_string_lossy().to_string();
    assert!(name.starts_with("state.broken-"), "{name}");
    assert!(name.ends_with(".json"), "{name}");
    assert_eq!(fs::read(&set_aside).unwrap(), bytes);
    assert!(!path.exists());
}

#[test]
fn store_failed_rename_keeps_the_old_target_and_removes_the_temp_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.json");
    fs::create_dir(&path).unwrap();
    let marker = path.join("keep");
    fs::write(&marker, b"old").unwrap();
    let store = Store::new(&path);
    let error = store.save(&state_with(1, "Desk")).unwrap_err();
    assert_eq!(error.code, pasokon_core::ErrorCode::BackendFailed);
    assert_eq!(fs::read(&marker).unwrap(), b"old");
    assert!(path.is_dir());
    assert!(temp_files(dir.path()).is_empty());
}

#[cfg(unix)]
#[test]
fn store_failed_save_keeps_old_file_intact() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.json");
    let store = Store::new(&path);
    store.save(&state_with(1, "Old")).unwrap();
    let old = fs::read(&path).unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).unwrap();
    let result = store.save(&state_with(2, "New"));
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
    assert!(result.is_err());
    assert_eq!(fs::read(&path).unwrap(), old);
    assert!(temp_files(dir.path()).is_empty());
}

#[cfg(unix)]
#[test]
fn store_permission_error_is_not_an_empty_state() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.json");
    let store = Store::new(&path);
    store.save(&state_with(1, "Desk")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    let result = store.load();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    let error = result.unwrap_err();
    assert_eq!(error.code, pasokon_core::ErrorCode::BackendFailed);
    assert_eq!(error.message, "The state file could not be read.");
    assert!(path.exists());
}

#[cfg(unix)]
#[test]
fn store_ignores_a_folder_sync_failure_after_rename() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.json");
    let store = Store::new(&path);
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o300)).unwrap();
    let result = store.save(&state_with(1, "Desk"));
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    assert!(result.is_ok(), "folder sync failure must not fail save");
    let loaded = store.load().unwrap();
    assert_eq!(loaded.state, state_with(1, "Desk"));
}
