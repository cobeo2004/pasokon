use std::sync::Arc;

use pasokon::backend::fake::FakeBackend;
use pasokon::daemon::SpaceStatus;
use pasokon_core::ErrorCode;

use crate::support::{
    ManualClock, binding, create_bound, create_desk, fail_disk, limits, open, restore_disk,
    saved_state, status, view,
};

#[tokio::test]
async fn sync_workspaces_updates_bindings_and_never_deletes_spaces() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_bound(&hub, "Bound", binding("ws-1", "Old name", "/work/old")).await;
    let removed = hub
        .sync_workspaces(&[binding("ws-1", "New name", "/work/new")], true)
        .unwrap();
    assert!(removed.is_empty());
    let first = view(&hub, id);
    let bound = first.binding.unwrap();
    assert_eq!(bound.name, "New name");
    assert_eq!(bound.path, "/work/new");
    let saved = saved_state(&dir).unwrap();
    assert_eq!(
        saved
            .spaces
            .get(&id)
            .unwrap()
            .binding
            .as_ref()
            .unwrap()
            .path,
        "/work/new"
    );

    let removed = hub.sync_workspaces(&[], true).unwrap();
    assert_eq!(removed, vec![id]);
    let after = view(&hub, id);
    assert!(after.binding.is_none());
    assert_eq!(after.removed_workspace.as_deref(), Some("New name"));
    assert_eq!(after.status, SpaceStatus::Running);
    assert!(saved_state(&dir).unwrap().spaces.contains_key(&id));
}

#[tokio::test]
async fn incomplete_sync_and_removed_workspace_keep_the_space() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_bound(&hub, "Bound", binding("ws-1", "Workspace", "/work/one")).await;
    let removed = hub.sync_workspaces(&[], false).unwrap();
    assert!(removed.is_empty());
    assert!(view(&hub, id).binding.is_some());

    let removed = hub.workspace_removed("ws-1").unwrap();
    assert_eq!(removed, Some(id));
    let view_now = view(&hub, id);
    assert!(view_now.binding.is_none());
    assert_eq!(view_now.removed_workspace.as_deref(), Some("Workspace"));
    assert_eq!(hub.workspace_removed("ws-1").unwrap(), None);
    hub.keep(id).unwrap();
    assert_eq!(view(&hub, id).removed_workspace, None);
    let error = hub
        .keep(pasokon_core::SpaceId::from_bytes([9; 8]))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceNotFound);
}

#[tokio::test]
async fn keep_and_rename_save_before_answering() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.rename(id, "  Renamed  ").unwrap();
    assert_eq!(view(&hub, id).name, "Renamed");
    assert_eq!(
        saved_state(&dir).unwrap().spaces.get(&id).unwrap().name,
        "Renamed"
    );
    let long = "x".repeat(81);
    for bad in ["", "   ", long.as_str()] {
        let error = hub.rename(id, bad).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
    }
    assert_eq!(view(&hub, id).name, "Renamed");
}

#[tokio::test]
async fn rename_and_workspace_changes_roll_back_on_save_failure() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_bound(&hub, "Desk", binding("ws-1", "Old", "/work/old")).await;
    fail_disk(&dir);
    let error = hub.rename(id, "New").unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The change could not be saved.");
    assert_eq!(view(&hub, id).name, "Desk");
    let error = hub.workspace_removed("ws-1").unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert!(view(&hub, id).binding.is_some());
    let error = hub
        .sync_workspaces(&[binding("ws-1", "New", "/work/new")], true)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(view(&hub, id).binding.unwrap().path, "/work/old");
    restore_disk(&dir);
    hub.rename(id, "Saved").unwrap();
    assert_eq!(view(&hub, id).name, "Saved");
    assert_eq!(
        saved_state(&dir).unwrap().spaces.get(&id).unwrap().name,
        "Saved"
    );
}

#[tokio::test]
async fn workspace_lifecycle_does_not_pause_or_delete_the_space() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_bound(&hub, "Desk", binding("ws-1", "Workspace", "/work/one")).await;
    hub.sync_workspaces(&[], true).unwrap();
    assert_eq!(status(&hub, id), SpaceStatus::Running);
    hub.keep(id).unwrap();
    assert_eq!(view(&hub, id).removed_workspace, None);
    assert_eq!(hub.snapshot().spaces.len(), 1);
}
