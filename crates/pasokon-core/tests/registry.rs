use pasokon_core::{
    AgentRef, Backend, Binding, ErrorCode, Guest, Lease, Power, Private, Reconciled, Runtime,
    STATE_VERSION, SpaceId, SpaceRecord, State, reconcile,
};
use serde_json::json;

fn id(number: u64) -> SpaceId {
    SpaceId::from_bytes(number.to_be_bytes())
}

fn record(number: u64, name: &str, backend: Backend) -> SpaceRecord {
    SpaceRecord {
        id: id(number),
        name: name.to_string(),
        backend,
        guest: Guest::Linux,
        binding: None,
        removed_workspace: None,
        lease: Lease::new(1_000),
        created_at: 100,
        last_active_at: 200,
    }
}

fn with_binding(
    mut record: SpaceRecord,
    workspace_id: &str,
    name: &str,
    path: &str,
) -> SpaceRecord {
    record.binding = Some(Binding {
        workspace_id: workspace_id.to_string(),
        name: name.to_string(),
        path: path.to_string(),
    });
    record
}

fn binding(workspace_id: &str, name: &str, path: &str) -> Binding {
    Binding {
        workspace_id: workspace_id.to_string(),
        name: name.to_string(),
        path: path.to_string(),
    }
}

fn runtime(space: SpaceId, runtime_id: &str, power: Power) -> Runtime {
    Runtime {
        runtime_id: runtime_id.to_string(),
        name: space.container_name(),
        power,
        created_at: Some(500),
    }
}

fn state_with(records: Vec<SpaceRecord>) -> State {
    let mut state = State::new();
    for record in records {
        state.add(record).unwrap();
    }
    state
}

#[test]
fn space_id_formats_parses_and_round_trips() {
    let space = SpaceId::from_bytes([0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef]);
    assert_eq!(space.to_string(), "0123456789abcdef");
    assert_eq!(space.container_name(), "pasokon-0123456789abcdef");
    assert_eq!(SpaceId::parse("0123456789abcdef").unwrap(), space);
    assert_eq!(
        SpaceId::from_container_name("pasokon-0123456789abcdef"),
        Some(space)
    );

    for bad in [
        "",
        "0123456789abcde",
        "0123456789abcdef0",
        "0123456789ABCDEF",
        "0123456789abcdeg",
        "0123456789abcde ",
        " 123456789abcdef",
        "0123456789abcdeé",
    ] {
        let error = SpaceId::parse(bad).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
        assert_eq!(
            SpaceId::from_container_name(&format!("pasokon-{bad}")),
            None
        );
    }
    for bad in [
        "",
        "pasokon-",
        "pasokon-0123456789abcde",
        "pasokon-0123456789abcdef0",
        "pasokon-0123456789ABCDEF",
        "xpasokon-0123456789abcdef",
        "PASOKON-0123456789abcdef",
        "pasokon-0123456789abcdeg",
        "pasokon-0123456789abcdef-extra",
    ] {
        assert_eq!(SpaceId::from_container_name(bad), None);
    }

    let json = serde_json::to_string(&space).unwrap();
    assert_eq!(json, "\"0123456789abcdef\"");
    let back: SpaceId = serde_json::from_str(&json).unwrap();
    assert_eq!(back, space);
    for bad in [
        "\"0123456789ABCDEF\"",
        "\"0123456789abcde\"",
        "\"not-an-id\"",
        "123",
        "null",
    ] {
        assert!(serde_json::from_str::<SpaceId>(bad).is_err());
    }
}

#[test]
fn backend_and_guest_serialize_to_snake_case_names() {
    assert_eq!(
        serde_json::to_value(Backend::Docker).unwrap(),
        json!("docker")
    );
    assert_eq!(
        serde_json::to_value(Backend::Remote).unwrap(),
        json!("remote")
    );
    assert_eq!(serde_json::to_value(Backend::Lume).unwrap(), json!("lume"));
    assert_eq!(serde_json::to_value(Guest::Linux).unwrap(), json!("linux"));
    assert_eq!(serde_json::to_value(Guest::Macos).unwrap(), json!("macos"));
    assert_eq!(
        serde_json::to_value(Guest::Windows).unwrap(),
        json!("windows")
    );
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

#[test]
fn resolve_prefers_explicit_then_env_then_cwd_without_falling_through() {
    let state = state_with(vec![
        with_binding(
            record(1, "One", Backend::Docker),
            "ws-1",
            "Workspace One",
            "/work/one",
        ),
        with_binding(
            record(2, "Two", Backend::Docker),
            "ws-2",
            "Workspace Two",
            "/work/two",
        ),
        record(3, "Standalone", Backend::Docker),
    ]);
    let one_text = id(1).to_string();
    let two_text = id(2).to_string();
    let unknown_text = id(99).to_string();

    assert_eq!(
        state
            .resolve(Some(&one_text), Some(&two_text), Some("/work/two/deep"))
            .unwrap(),
        id(1)
    );
    assert_eq!(
        state
            .resolve(None, Some(&two_text), Some("/work/one"))
            .unwrap(),
        id(2)
    );
    assert_eq!(
        state.resolve(None, None, Some("/work/one/child")).unwrap(),
        id(1)
    );
    assert_eq!(
        state
            .resolve(None, Some(""), Some("/work/one/child"))
            .unwrap(),
        id(1)
    );

    for bad_explicit in ["not-an-id", "0123456789abcdef", "", unknown_text.as_str()] {
        let error = state
            .resolve(Some(bad_explicit), Some(&two_text), Some("/work/one"))
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::SpaceNotFound);
    }
    for bad_env in ["not-an-id", "   ", unknown_text.as_str()] {
        let error = state
            .resolve(None, Some(bad_env), Some("/work/one"))
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::SpaceNotFound);
    }
    for error in [
        state.resolve(None, None, None).unwrap_err(),
        state.resolve(None, Some(""), None).unwrap_err(),
        state.resolve(None, None, Some("/nowhere")).unwrap_err(),
        state.resolve(None, None, Some("work/one")).unwrap_err(),
    ] {
        assert_eq!(error.code, ErrorCode::SpaceNotFound);
    }
}

#[test]
fn resolve_cwd_matches_whole_components_and_the_longest_path() {
    let whole = state_with(vec![with_binding(
        record(1, "Deep", Backend::Docker),
        "ws-1",
        "Workspace",
        "/a/b",
    )]);
    assert_eq!(whole.resolve(None, None, Some("/a/b")).unwrap(), id(1));
    assert_eq!(whole.resolve(None, None, Some("/a/b/")).unwrap(), id(1));
    assert_eq!(whole.resolve(None, None, Some("/a/b/c")).unwrap(), id(1));
    assert_eq!(
        whole.resolve(None, None, Some("/a/bc")).unwrap_err().code,
        ErrorCode::SpaceNotFound
    );
    assert_eq!(
        whole.resolve(None, None, Some("/a")).unwrap_err().code,
        ErrorCode::SpaceNotFound
    );

    let nested = state_with(vec![
        with_binding(
            record(1, "Shallow", Backend::Docker),
            "ws-1",
            "Shallow Workspace",
            "/a/b",
        ),
        with_binding(
            record(2, "Deep", Backend::Docker),
            "ws-2",
            "Deep Workspace",
            "/a/b/c",
        ),
    ]);
    assert_eq!(nested.resolve(None, None, Some("/a/b/c/d")).unwrap(), id(2));
    assert_eq!(nested.resolve(None, None, Some("/a/b/d")).unwrap(), id(1));
    assert_eq!(nested.resolve(None, None, Some("/a/b")).unwrap(), id(1));
    assert_eq!(nested.resolve(None, None, Some("/a/b/c")).unwrap(), id(2));
}

#[test]
fn resolve_cwd_rejects_relative_paths_and_dot_dot() {
    let relative_bound = state_with(vec![with_binding(
        record(1, "Relative", Backend::Docker),
        "ws-1",
        "Workspace",
        "a/b",
    )]);
    assert_eq!(
        relative_bound
            .resolve(None, None, Some("/a/b/c"))
            .unwrap_err()
            .code,
        ErrorCode::SpaceNotFound
    );
    assert_eq!(
        relative_bound
            .resolve(None, None, Some("a/b/c"))
            .unwrap_err()
            .code,
        ErrorCode::SpaceNotFound
    );

    let dotdot_bound = state_with(vec![with_binding(
        record(1, "Dotdot", Backend::Docker),
        "ws-1",
        "Workspace",
        "/a/b/../c",
    )]);
    assert_eq!(
        dotdot_bound
            .resolve(None, None, Some("/a/c"))
            .unwrap_err()
            .code,
        ErrorCode::SpaceNotFound
    );

    let normal = state_with(vec![with_binding(
        record(1, "Normal", Backend::Docker),
        "ws-1",
        "Workspace",
        "/a/b",
    )]);
    assert_eq!(
        normal
            .resolve(None, None, Some("/a/b/../c"))
            .unwrap_err()
            .code,
        ErrorCode::SpaceNotFound
    );
    assert_eq!(normal.resolve(None, None, Some("/a/b/./c")).unwrap(), id(1));
}

#[test]
fn reconcile_attaches_docker_spaces_and_reports_missing_and_orphans() {
    let state = state_with(vec![
        record(1, "Docker one", Backend::Docker),
        record(2, "Docker two", Backend::Docker),
        record(3, "Remote", Backend::Remote),
        record(4, "Lume", Backend::Lume),
    ]);
    let attached_runtime = runtime(id(1), "rt-1", Power::Paused);
    let unknown = runtime(id(9), "rt-9", Power::Running);
    let wrong_name = Runtime {
        runtime_id: "rt-wrong".to_string(),
        name: format!("{}-extra", id(2).container_name()),
        power: Power::Running,
        created_at: None,
    };
    let runtimes = vec![
        attached_runtime.clone(),
        unknown.clone(),
        wrong_name.clone(),
    ];
    let state_before = state.clone();
    let runtimes_before = runtimes.clone();
    let result: Reconciled = reconcile(&state, &runtimes);
    assert_eq!(result.attached.get(&id(1)), Some(&attached_runtime));
    assert_eq!(result.attached.len(), 1);
    assert_eq!(result.missing, vec![id(2)]);
    assert_eq!(result.orphans, vec![unknown, wrong_name]);
    assert_eq!(state, state_before);
    assert_eq!(runtimes, runtimes_before);
}

#[test]
fn reconcile_duplicate_container_names_leave_both_orphaned_and_space_missing() {
    let state = state_with(vec![
        record(1, "Docker one", Backend::Docker),
        record(2, "Docker two", Backend::Docker),
    ]);
    let dup_one = runtime(id(1), "rt-1a", Power::Running);
    let dup_two = Runtime {
        runtime_id: "rt-1b".to_string(),
        name: id(1).container_name(),
        power: Power::Stopped,
        created_at: None,
    };
    let good = runtime(id(2), "rt-2", Power::Running);
    let unknown_dup_one = Runtime {
        runtime_id: "rt-9a".to_string(),
        name: id(9).container_name(),
        power: Power::Stopped,
        created_at: None,
    };
    let unknown_dup_two = Runtime {
        runtime_id: "rt-9b".to_string(),
        name: id(9).container_name(),
        power: Power::Stopped,
        created_at: None,
    };
    let runtimes = vec![
        dup_one.clone(),
        dup_two.clone(),
        good.clone(),
        unknown_dup_one.clone(),
        unknown_dup_two.clone(),
    ];
    let state_before = state.clone();
    let result = reconcile(&state, &runtimes);
    assert_eq!(result.attached.len(), 1);
    assert_eq!(result.attached.get(&id(2)), Some(&good));
    assert_eq!(result.missing, vec![id(1)]);
    assert_eq!(
        result.orphans,
        vec![dup_one, dup_two, unknown_dup_one, unknown_dup_two,]
    );
    assert_eq!(state, state_before);
}

#[test]
fn reconcile_never_attaches_or_marks_non_docker_spaces_missing() {
    let state = state_with(vec![
        record(1, "Remote", Backend::Remote),
        record(2, "Lume", Backend::Lume),
    ]);
    let remote_runtime = runtime(id(1), "rt-1", Power::Running);
    let lume_runtime = runtime(id(2), "rt-2", Power::Running);
    let runtimes = vec![remote_runtime.clone(), lume_runtime.clone()];
    let result = reconcile(&state, &runtimes);
    assert!(result.attached.is_empty());
    assert!(result.missing.is_empty());
    assert_eq!(result.orphans, vec![remote_runtime, lume_runtime]);
}
