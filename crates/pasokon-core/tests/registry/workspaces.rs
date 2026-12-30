use super::{binding, id, record, state_with, with_binding};
use pasokon_core::Backend;

#[test]
fn workspace_removed_only_changes_the_matching_binding() {
    let mut state = state_with(vec![
        with_binding(
            record(1, "One", Backend::Docker),
            "ws-1",
            "Project Alpha",
            "/work/one",
        ),
        with_binding(
            record(2, "Two", Backend::Docker),
            "ws-2",
            "Project Beta",
            "/work/two",
        ),
        record(3, "Standalone", Backend::Docker),
    ]);
    let other_before = state.spaces.get(&id(2)).cloned().unwrap();
    assert_eq!(state.workspace_removed("ws-1"), Some(id(1)));
    let one = state.spaces.get(&id(1)).unwrap();
    assert_eq!(one.binding, None);
    assert_eq!(one.removed_workspace, Some("Project Alpha".to_string()));
    assert_eq!(state.spaces.get(&id(2)).unwrap(), &other_before);
    assert_eq!(state.workspace_removed("ws-1"), None);
    assert_eq!(state.workspace_removed("missing"), None);
    assert_eq!(state.spaces.get(&id(3)).unwrap().removed_workspace, None);
}

#[test]
fn sync_workspaces_refreshes_bindings_and_only_complete_removes_missing() {
    let mut state = state_with(vec![
        with_binding(
            record(1, "Space One", Backend::Docker),
            "ws-1",
            "Old One",
            "/old/one",
        ),
        with_binding(
            record(2, "Space Two", Backend::Docker),
            "ws-2",
            "Old Two",
            "/old/two",
        ),
        record(3, "Standalone", Backend::Docker),
    ]);
    let list = [
        binding("ws-1", "New One", "/new/one"),
        binding("unknown", "Unknown", "/unknown"),
    ];
    let removed = state.sync_workspaces(&list, false);
    assert!(removed.is_empty());
    let one = state.spaces.get(&id(1)).unwrap();
    assert_eq!(one.name, "Space One");
    let one_binding = one.binding.as_ref().unwrap();
    assert_eq!(one_binding.name, "New One");
    assert_eq!(one_binding.path, "/new/one");
    assert_eq!(
        state
            .spaces
            .get(&id(2))
            .unwrap()
            .binding
            .as_ref()
            .unwrap()
            .name,
        "Old Two"
    );

    let removed = state.sync_workspaces(&[], false);
    assert!(removed.is_empty());
    assert!(state.spaces.get(&id(1)).unwrap().binding.is_some());
    assert!(state.spaces.get(&id(2)).unwrap().binding.is_some());

    let removed = state.sync_workspaces(&list, true);
    assert_eq!(removed, vec![id(2)]);
    assert!(state.spaces.get(&id(1)).unwrap().binding.is_some());
    let two = state.spaces.get(&id(2)).unwrap();
    assert_eq!(two.binding, None);
    assert_eq!(two.removed_workspace, Some("Old Two".to_string()));
    assert!(state.spaces.get(&id(3)).unwrap().binding.is_none());

    let removed = state.sync_workspaces(&[], true);
    assert_eq!(removed, vec![id(1)]);
    let one = state.spaces.get(&id(1)).unwrap();
    assert_eq!(one.binding, None);
    assert_eq!(one.removed_workspace, Some("New One".to_string()));
    let removed = state.sync_workspaces(&[], true);
    assert!(removed.is_empty());
}
