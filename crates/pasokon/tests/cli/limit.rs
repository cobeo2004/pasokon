use std::time::Duration;

#[test]
fn exec_client_limit_is_the_commands_own_time_plus_120_seconds() {
    assert_eq!(pasokon::cli::exec_limit(None), Duration::from_secs(180));
    assert_eq!(pasokon::cli::exec_limit(Some(1)), Duration::from_secs(121));
    assert_eq!(pasokon::cli::exec_limit(Some(30)), Duration::from_secs(150));
    assert_eq!(
        pasokon::cli::exec_limit(Some(600)),
        Duration::from_secs(720)
    );
    assert_eq!(
        pasokon::cli::exec_limit(Some(u32::MAX)),
        Duration::from_secs(86_400)
    );
}
