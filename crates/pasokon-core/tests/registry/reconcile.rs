use super::{id, record, runtime, state_with};
use pasokon_core::{Backend, Power, Reconciled, Runtime, reconcile};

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
