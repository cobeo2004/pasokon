use std::sync::Arc;

use pasokon::backend::fake::FakeBackend;
use pasokon_core::Private;

use crate::support::{ManualClock, agent, binding, create_bound, limits, open, view};

#[tokio::test]
async fn privacy_never_leaks_reason_note_or_workspace_path() {
    const REASON: &str = "PRIVATE_REASON_MARKER_31d1";
    const NOTE: &str = "PRIVATE_NOTE_MARKER_72e4";
    const PATH: &str = "/private/workspace/MARKER_PATH_a19f";
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_bound(&hub, "Desk", binding("ws-1", "Workspace", PATH)).await;
    hub.request_human(id, agent("A"), Private::new(REASON), 60_000)
        .unwrap();
    let while_requested = format!("{:?}", hub.snapshot());
    assert!(!while_requested.contains(REASON));
    assert!(!while_requested.contains(NOTE));
    assert!(!while_requested.contains(PATH));
    assert!(while_requested.contains("[private]"));
    let taken = hub.take(id).await.unwrap();
    hub.hand_back(id, taken.epoch, Some(Private::new(NOTE)))
        .unwrap();
    let debug = format!("{:?}", hub.snapshot());
    assert!(!debug.contains(REASON));
    assert!(!debug.contains(NOTE));
    assert!(!debug.contains(PATH));
    assert!(debug.contains("[private]"));
    assert_eq!(
        view(&hub, id)
            .binding
            .as_ref()
            .map(|binding| binding.path.as_str()),
        Some(PATH)
    );
    let errors = [
        hub.request_human(id, agent("A"), Private::new(REASON), 0)
            .unwrap_err(),
        hub.hand_back(id, u64::MAX, Some(Private::new(NOTE)))
            .unwrap_err(),
        hub.create(
            "Duplicate",
            pasokon_core::Guest::Linux,
            Some(binding("ws-1", "Workspace", PATH)),
        )
        .await
        .err()
        .expect("duplicate workspace error"),
    ];
    for error in errors {
        let text = format!("{error:?} {error}");
        assert!(!text.contains(REASON));
        assert!(!text.contains(NOTE));
        assert!(!text.contains(PATH));
    }
}
