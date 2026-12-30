use std::collections::HashMap;

use pasokon::backend::cua::owned::{ContainerRow, find_one, is_ours, map_power, normalize_name};
use pasokon_core::{ErrorCode, Power};

const HOME: &str = "0123456789ab";

fn labels(home: Option<&str>, kind: Option<&str>) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if let Some(home) = home {
        map.insert("ai.cua.home".to_string(), home.to_string());
    }
    if let Some(kind) = kind {
        map.insert("ai.cua.kind".to_string(), kind.to_string());
    }
    map
}

fn row(id: &str, name: &str, labels: HashMap<String, String>, state: &str) -> ContainerRow {
    ContainerRow {
        id: id.to_string(),
        name: name.to_string(),
        labels,
        state: state.to_string(),
        created_at: Some(0),
    }
}

#[test]
fn is_ours_requires_both_home_and_sandbox_kind() {
    assert!(is_ours(&labels(Some(HOME), Some("sandbox")), HOME));
    assert!(!is_ours(&labels(None, Some("sandbox")), HOME));
    assert!(!is_ours(&labels(Some("other-home"), Some("sandbox")), HOME));
    assert!(!is_ours(&labels(Some(HOME), Some("helper")), HOME));
    assert!(!is_ours(&labels(Some(HOME), Some("sidecar")), HOME));
    assert!(!is_ours(&labels(Some(HOME), None), HOME));
    assert!(!is_ours(&labels(Some(HOME), Some("build")), HOME));
}

#[test]
fn map_power_covers_every_docker_state() {
    assert_eq!(map_power("running"), Some(Power::Running));
    assert_eq!(map_power("restarting"), Some(Power::Running));
    assert_eq!(map_power("paused"), Some(Power::Paused));
    assert_eq!(map_power("created"), Some(Power::Stopped));
    assert_eq!(map_power("exited"), Some(Power::Stopped));
    assert_eq!(map_power("dead"), Some(Power::Stopped));
    assert_eq!(map_power("removing"), None);
    assert_eq!(map_power("stopping"), None);
    assert_eq!(map_power(""), None);
    assert_eq!(map_power("mystery"), None);
}

#[test]
fn normalize_name_removes_only_dockers_leading_slash() {
    assert_eq!(normalize_name("/pasokon-abc"), "pasokon-abc");
    assert_eq!(normalize_name("pasokon-abc"), "pasokon-abc");
    assert_eq!(normalize_name("//pasokon-abc"), "/pasokon-abc");
}

#[test]
fn find_one_requires_exactly_one_ours_container_with_the_exact_name() {
    let name = "pasokon-0123456789abcdef";
    let ours = labels(Some(HOME), Some("sandbox"));

    let one = vec![row("id-1", name, ours.clone(), "running")];
    assert_eq!(find_one(&one, name, HOME).unwrap(), "id-1");

    let slash = vec![row("id-1", &format!("/{name}"), ours.clone(), "running")];
    assert_eq!(find_one(&slash, name, HOME).unwrap(), "id-1");

    let prefix_only = vec![row(
        "id-1",
        &format!("{name}-extra"),
        ours.clone(),
        "running",
    )];
    let error = find_one(&prefix_only, name, HOME).unwrap_err();
    assert_eq!(error.code, ErrorCode::SpaceNotFound);

    let missing_home = vec![row("id-1", name, labels(None, Some("sandbox")), "running")];
    assert_eq!(
        find_one(&missing_home, name, HOME).unwrap_err().code,
        ErrorCode::SpaceNotFound
    );

    let helper_only = vec![row(
        "helper",
        "cua-runsc-helper",
        labels(Some(HOME), Some("helper")),
        "running",
    )];
    assert_eq!(
        find_one(&helper_only, name, HOME).unwrap_err().code,
        ErrorCode::SpaceNotFound
    );

    let wrong_kind = vec![row(
        "id-1",
        name,
        labels(Some(HOME), Some("sidecar")),
        "running",
    )];
    assert_eq!(
        find_one(&wrong_kind, name, HOME).unwrap_err().code,
        ErrorCode::SpaceNotFound
    );

    let two = vec![
        row("id-1", name, ours.clone(), "running"),
        row("id-2", &format!("/{name}"), ours.clone(), "paused"),
    ];
    assert_eq!(
        find_one(&two, name, HOME).unwrap_err().code,
        ErrorCode::BackendFailed
    );

    let one_ours_one_helper = vec![
        row("id-1", name, ours, "running"),
        row("id-2", name, labels(Some(HOME), Some("helper")), "running"),
    ];
    assert_eq!(find_one(&one_ours_one_helper, name, HOME).unwrap(), "id-1");

    for state in [
        "created",
        "running",
        "paused",
        "restarting",
        "exited",
        "dead",
    ] {
        let rows = vec![row(
            "id-1",
            name,
            labels(Some(HOME), Some("sandbox")),
            state,
        )];
        assert_eq!(
            find_one(&rows, name, HOME).unwrap(),
            "id-1",
            "state {state}"
        );
    }
    for state in ["removing", "stopping", "mystery"] {
        let rows = vec![row(
            "id-1",
            name,
            labels(Some(HOME), Some("sandbox")),
            state,
        )];
        assert_eq!(
            find_one(&rows, name, HOME).unwrap_err().code,
            ErrorCode::BackendFailed,
            "state {state}"
        );
    }
}
