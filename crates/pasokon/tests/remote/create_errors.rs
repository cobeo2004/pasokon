use std::time::{Duration, Instant};

use cua_spacesd_client::pb;
use pasokon_core::ErrorCode;

use crate::prepared::{Prepared, Reply};
use crate::support::{Harness, TOKEN, mock_with_token};

#[tokio::test]
async fn wrong_token_is_refused_without_saving() {
    let h = Harness::start().await;
    let mock = mock_with_token(TOKEN).await;
    let error = h
        .hub
        .create_remote("Remote", None, &mock.url(), "wrong-token")
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(error.message, "The computer refused the token.");
    assert!(h.hub.snapshot().spaces.is_empty());
    assert!(h.saved_state().is_none_or(|state| state.spaces.is_empty()));
}

#[tokio::test]
async fn nothing_listening_is_not_answering() {
    let h = Harness::start().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let port = listener.local_addr().expect("addr").port();
    drop(listener);
    let error = h
        .hub
        .create_remote("Remote", None, &format!("http://127.0.0.1:{port}"), TOKEN)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The computer is not answering.");
    assert!(h.hub.snapshot().spaces.is_empty());
}

#[tokio::test]
async fn no_desktop_is_refused() {
    let h = Harness::start().await;
    let mock = mock_with_token(TOKEN).await;
    *mock.state.os.lock().expect("os lock") = Some(None);
    let error = h
        .hub
        .create_remote("Remote", None, &mock.url(), TOKEN)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The computer has no desktop ready.");

    let desktopless = mock_with_token(TOKEN).await;
    *desktopless
        .state
        .desktop_health
        .lock()
        .expect("health lock") = Some(pb::ComponentHealth {
        name: "desktop".to_string(),
        status: pb::HealthStatus::NotServing as i32,
        detail: "no display".to_string(),
    });
    let started = Instant::now();
    let error = h
        .hub
        .create_remote("Remote", None, &desktopless.url(), TOKEN)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The computer has no desktop ready.");
    assert!(started.elapsed() < Duration::from_secs(4));
}

#[tokio::test]
async fn a_server_that_never_answers_ends_within_its_limit() {
    let h = Harness::start().await;
    let server = Prepared::start(|_, _| Reply::Hold).await;
    let started = Instant::now();
    let url = format!("http://127.0.0.1:{}", server.port);
    let error = h
        .hub
        .create_remote("Remote", None, &url, TOKEN)
        .await
        .unwrap_err();
    let elapsed = started.elapsed();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The computer is not answering.");
    assert!(
        elapsed < Duration::from_secs(4),
        "took {elapsed:?}; the test limit was not applied"
    );
    assert!(h.hub.snapshot().spaces.is_empty());
}
