use std::time::Duration;

use serde_json::json;

#[test]
fn exec_limit_is_its_own_time_plus_120_seconds_capped_at_a_day() {
    assert_eq!(
        pasokon::client::limit::exec_limit(None),
        Duration::from_secs(180)
    );
    assert_eq!(
        pasokon::client::limit::exec_limit(Some(1)),
        Duration::from_secs(121)
    );
    assert_eq!(
        pasokon::client::limit::exec_limit(Some(30)),
        Duration::from_secs(150)
    );
    assert_eq!(
        pasokon::client::limit::exec_limit(Some(600)),
        Duration::from_secs(720)
    );
    assert_eq!(
        pasokon::client::limit::exec_limit(Some(u32::MAX)),
        Duration::from_secs(86_400)
    );
}

#[test]
fn tool_limit_uses_exec_time_and_180_seconds_for_the_rest() {
    assert_eq!(
        pasokon::client::limit::tool_limit("click", &json!({"x": 1})),
        Duration::from_secs(180)
    );
    assert_eq!(
        pasokon::client::limit::tool_limit("exec", &json!({"command": "ls"})),
        Duration::from_secs(180)
    );
    assert_eq!(
        pasokon::client::limit::tool_limit("exec", &json!({"timeoutSeconds": 30})),
        Duration::from_secs(150)
    );
    assert_eq!(
        pasokon::client::limit::tool_limit("exec", &json!({"timeoutSeconds": 600})),
        Duration::from_secs(720)
    );
    assert_eq!(
        pasokon::client::limit::tool_limit("exec", &json!({"timeoutSeconds": "30"})),
        Duration::from_secs(180)
    );
    assert_eq!(
        pasokon::client::limit::tool_limit("exec", &json!({"timeoutSeconds": 5_000_000_000u64})),
        Duration::from_secs(86_400)
    );
}
