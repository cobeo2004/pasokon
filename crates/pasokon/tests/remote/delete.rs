use pasokon::backend::fake::Op;

use crate::support::{Harness, TOKEN, mock_calls, mock_with_token};

#[tokio::test]
async fn delete_removes_the_record_and_remote_without_calling_it() {
    let h = Harness::start().await;
    let mock = mock_with_token(TOKEN).await;
    let id = h.create_remote("Remote", &mock.url(), TOKEN).await;
    let before_mock = mock_calls(&mock);
    h.hub
        .delete(id)
        .await
        .expect("delete starts")
        .wait()
        .await
        .expect("delete finishes");
    assert!(h.hub.snapshot().spaces.is_empty());
    assert!(h.saved_state().is_none_or(|state| state.spaces.is_empty()));
    assert_eq!(
        mock_calls(&mock),
        before_mock,
        "the remote computer saw a new call"
    );
    assert!(
        !h.fake.calls().iter().any(|(op, _)| *op == Op::Delete),
        "Docker's delete was called for a remote computer"
    );
    let again = h.create_remote("Remote again", &mock.url(), TOKEN).await;
    assert_eq!(h.hub.snapshot().spaces.len(), 1);
    assert_ne!(again, id);
}
