use super::{id, record, state_with, with_binding};
use pasokon_core::{Backend, ErrorCode};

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
