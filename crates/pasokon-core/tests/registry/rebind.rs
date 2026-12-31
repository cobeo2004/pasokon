use super::{binding, id, record, state_with, with_binding};
use pasokon_core::{Backend, Binding, State};

fn single_bound(workspace_id: &str, name: &str, path: &str) -> State {
    state_with(vec![with_binding(
        record(1, "Desk", Backend::Docker),
        workspace_id,
        name,
        path,
    )])
}

fn bound(state: &State) -> Option<&Binding> {
    state.spaces.get(&id(1)).unwrap().binding.as_ref()
}

#[test]
fn raw_id_rebinds_to_identity_with_complete_true_and_false() {
    for complete in [false, true] {
        let mut state = single_bound("project::/work/one", "Old", "/work/one");
        let list = [binding("identity:key", "New", "/work/one")];
        assert!(state.sync_workspaces(&list, complete).is_empty());
        let binding = bound(&state).unwrap();
        assert_eq!(binding.workspace_id, "identity:key");
        assert_eq!(binding.name, "New");
        assert_eq!(binding.path, "/work/one");
    }
}

#[test]
fn rebind_refreshes_the_workspace_name() {
    let mut state = single_bound("project::/work/one", "Old name", "/work/one");
    let list = [binding("identity:key", "New name", "/work/one")];
    assert!(state.sync_workspaces(&list, true).is_empty());
    assert_eq!(bound(&state).unwrap().name, "New name");
}

#[test]
fn path_with_double_colon_still_rebinds() {
    let mut state = single_bound("project::/work/a::b", "Old", "/work/a::b");
    let list = [binding("identity:key", "New", "/work/a::b")];
    assert!(state.sync_workspaces(&list, true).is_empty());
    assert_eq!(bound(&state).unwrap().workspace_id, "identity:key");
}

#[test]
fn two_identity_entries_for_the_path_do_not_rebind() {
    let mut state = single_bound("project::/work/one", "Old", "/work/one");
    let list = [
        binding("identity:a", "One", "/work/one"),
        binding("identity:b", "Two", "/work/one"),
    ];
    assert!(state.sync_workspaces(&list, false).is_empty());
    assert_eq!(bound(&state).unwrap().workspace_id, "project::/work/one");
    assert_eq!(state.sync_workspaces(&list, true), vec![id(1)]);
    assert!(bound(&state).is_none());
    assert_eq!(
        state
            .spaces
            .get(&id(1))
            .unwrap()
            .removed_workspace
            .as_deref(),
        Some("Old")
    );
}

#[test]
fn space_already_bound_to_identity_id_blocks_rebind() {
    let mut state = state_with(vec![
        with_binding(
            record(1, "One", Backend::Docker),
            "project::/work/one",
            "Old",
            "/work/one",
        ),
        with_binding(
            record(2, "Two", Backend::Docker),
            "identity:key",
            "Two",
            "/work/one",
        ),
    ]);
    let list = [binding("identity:key", "New", "/work/one")];
    assert!(state.sync_workspaces(&list, false).is_empty());
    assert_eq!(bound(&state).unwrap().workspace_id, "project::/work/one");
    assert_eq!(state.sync_workspaces(&list, true), vec![id(1)]);
    assert_eq!(
        state
            .spaces
            .get(&id(2))
            .unwrap()
            .binding
            .as_ref()
            .unwrap()
            .workspace_id,
        "identity:key"
    );
}

#[test]
fn rebind_in_same_pass_blocks_a_second_space() {
    let mut state = state_with(vec![
        with_binding(
            record(1, "One", Backend::Docker),
            "p1::/work/one",
            "Old one",
            "/work/one",
        ),
        with_binding(
            record(2, "Two", Backend::Docker),
            "p2::/work/one",
            "Old two",
            "/work/one",
        ),
    ]);
    let list = [binding("identity:key", "New", "/work/one")];
    assert!(state.sync_workspaces(&list, false).is_empty());
    assert_eq!(
        state
            .spaces
            .get(&id(1))
            .unwrap()
            .binding
            .as_ref()
            .unwrap()
            .workspace_id,
        "identity:key"
    );
    assert_eq!(
        state
            .spaces
            .get(&id(2))
            .unwrap()
            .binding
            .as_ref()
            .unwrap()
            .workspace_id,
        "p2::/work/one"
    );
    assert_eq!(state.sync_workspaces(&list, true), vec![id(2)]);
}

#[test]
fn different_path_does_not_rebind() {
    let mut state = single_bound("project::/work/one", "Old", "/work/one");
    let list = [binding("identity:key", "Other", "/work/two")];
    assert!(state.sync_workspaces(&list, false).is_empty());
    assert_eq!(bound(&state).unwrap().workspace_id, "project::/work/one");
    assert_eq!(state.sync_workspaces(&list, true), vec![id(1)]);
}

#[test]
fn different_letter_case_does_not_rebind() {
    let mut state = single_bound("project::/work/One", "Old", "/work/One");
    let list = [binding("identity:key", "Other", "/work/one")];
    assert!(state.sync_workspaces(&list, false).is_empty());
    assert_eq!(bound(&state).unwrap().workspace_id, "project::/work/One");
    let mut raw_case = single_bound("project::/work/One", "Old", "/work/one");
    let list = [binding("identity:key", "New", "/work/one")];
    assert!(raw_case.sync_workspaces(&list, false).is_empty());
    assert_eq!(bound(&raw_case).unwrap().workspace_id, "project::/work/One");
}

#[test]
fn trailing_slash_does_not_rebind() {
    let mut state = single_bound("project::/work/one", "Old", "/work/one");
    let list = [binding("identity:key", "Other", "/work/one/")];
    assert!(state.sync_workspaces(&list, false).is_empty());
    assert_eq!(bound(&state).unwrap().workspace_id, "project::/work/one");
    let mut reversed = single_bound("project::/work/one/", "Old", "/work/one/");
    let list = [binding("identity:key", "Other", "/work/one")];
    assert!(reversed.sync_workspaces(&list, false).is_empty());
    assert_eq!(
        bound(&reversed).unwrap().workspace_id,
        "project::/work/one/"
    );
}

#[test]
fn folder_id_never_rebinds() {
    let mut state = single_bound("folder:abc", "Old", "/work/one");
    let list = [binding("identity:key", "New", "/work/one")];
    assert!(state.sync_workspaces(&list, false).is_empty());
    assert_eq!(bound(&state).unwrap().workspace_id, "folder:abc");
    assert_eq!(state.sync_workspaces(&list, true), vec![id(1)]);
    assert!(bound(&state).is_none());
}

#[test]
fn identity_id_never_rebinds_to_raw_id() {
    let mut state = single_bound("identity:key", "Old", "/work/one");
    let list = [binding("project::/work/one", "Raw", "/work/one")];
    assert!(state.sync_workspaces(&list, false).is_empty());
    assert_eq!(bound(&state).unwrap().workspace_id, "identity:key");
    assert_eq!(state.sync_workspaces(&list, true), vec![id(1)]);
    assert!(bound(&state).is_none());
    assert_eq!(
        state
            .spaces
            .get(&id(1))
            .unwrap()
            .removed_workspace
            .as_deref(),
        Some("Old")
    );
}

#[test]
fn empty_complete_list_removes_raw_binding_as_today() {
    let mut state = single_bound("project::/work/one", "Old", "/work/one");
    assert_eq!(state.sync_workspaces(&[], true), vec![id(1)]);
    assert!(bound(&state).is_none());
    assert_eq!(
        state
            .spaces
            .get(&id(1))
            .unwrap()
            .removed_workspace
            .as_deref(),
        Some("Old")
    );
}

#[test]
fn old_id_in_list_wins_over_identity_entry() {
    for complete in [false, true] {
        let mut state = single_bound("project::/work/one", "Old", "/work/one");
        let list = [
            binding("project::/work/one", "Raw", "/work/one"),
            binding("identity:key", "Identity", "/work/one"),
        ];
        assert!(state.sync_workspaces(&list, complete).is_empty());
        let binding = bound(&state).unwrap();
        assert_eq!(binding.workspace_id, "project::/work/one");
        assert_eq!(binding.name, "Raw");
    }
}
