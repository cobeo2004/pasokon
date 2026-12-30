use pasokon::backend::cua::check_engine;
use pasokon_core::ErrorCode;

#[test]
fn check_engine_allows_the_first_or_same_engine_and_refuses_another() {
    assert!(check_engine(None, "unix:///var/run/docker.sock").is_ok());
    assert!(
        check_engine(
            Some("unix:///var/run/docker.sock"),
            "unix:///var/run/docker.sock"
        )
        .is_ok()
    );
    let error =
        check_engine(Some("unix:///var/run/docker.sock"), "tcp://127.0.0.1:2375").unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(
        error.message,
        "Docker now points to another engine. Switch back or restart pasokon."
    );
}
