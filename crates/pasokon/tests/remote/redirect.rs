use pasokon_core::ErrorCode;

use crate::prepared::{Prepared, Reply};
use crate::support::{Harness, TOKEN};

#[tokio::test]
async fn a_redirect_is_not_followed() {
    let h = Harness::start().await;
    let second = Prepared::start(|_, _| Reply::Cut).await;
    let target = format!("http://127.0.0.1:{}/", second.port);
    let redirect = format!(
        "HTTP/1.1 307 Temporary Redirect\r\nLocation: {target}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    )
    .into_bytes();
    let first = Prepared::start(move |_, _| Reply::Bytes(redirect.clone())).await;
    let error = h
        .hub
        .create_remote(
            "Remote",
            None,
            &format!("http://127.0.0.1:{}", first.port),
            TOKEN,
        )
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The computer is not answering.");
    assert_eq!(second.count(), 0, "the redirect target got a request");
    assert!(h.hub.snapshot().spaces.is_empty());
}
