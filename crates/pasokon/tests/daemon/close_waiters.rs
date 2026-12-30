use std::sync::Arc;
use std::time::Duration;

use pasokon::backend::fake::FakeBackend;
use pasokon_core::{CallKind, CoreError, ErrorCode, Owner, Private};

use crate::support::{ManualClock, agent, create_desk, limits, open, saved_state};

fn assert_closing(error: CoreError) {
    assert_eq!(error.code, ErrorCode::DaemonNotRunning);
    assert_eq!(error.message, "pasokon is closing.");
}

#[tokio::test(start_paused = true)]
async fn an_agent_call_waiting_for_a_person_ends_when_close_begins() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.request_human(id, agent("A"), Private::new("reason"), 600_000)
        .unwrap();
    hub.take(id).await.unwrap();

    let call = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move {
            hub.run_call::<(), _, _>(id, agent("A"), CallKind::Read, |_context| async { Ok(()) })
                .await
        })
    };
    tokio::task::yield_now().await;
    assert!(!call.is_finished());
    let started = tokio::time::Instant::now();
    hub.close(Duration::from_secs(30)).await;
    let result = call.await.unwrap();
    assert_closing(result.map(|_| ()).unwrap_err());
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "call waited {:?}",
        started.elapsed()
    );
}

#[tokio::test(start_paused = true)]
async fn takeover_status_waiting_on_a_request_ends_when_close_begins() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.request_human(id, agent("A"), Private::new("reason"), 600_000)
        .unwrap();

    let status = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move { hub.takeover_status(id, "A", 45_000).await })
    };
    tokio::task::yield_now().await;
    assert!(!status.is_finished());
    let started = tokio::time::Instant::now();
    hub.close(Duration::from_secs(30)).await;
    let result = status.await.unwrap();
    assert_closing(result.unwrap_err());
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "status waited {:?}",
        started.elapsed()
    );
}

#[tokio::test(start_paused = true)]
async fn takeover_status_while_human_ends_when_close_begins() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.request_human(id, agent("A"), Private::new("reason"), 600_000)
        .unwrap();
    hub.take(id).await.unwrap();

    let status = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move { hub.takeover_status(id, "A", 45_000).await })
    };
    tokio::task::yield_now().await;
    assert!(!status.is_finished());
    let started = tokio::time::Instant::now();
    hub.close(Duration::from_secs(30)).await;
    let result = status.await.unwrap();
    assert_closing(result.unwrap_err());
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "status waited {:?}",
        started.elapsed()
    );
}

#[tokio::test(start_paused = true)]
async fn a_note_survives_when_a_waiting_status_is_refused_while_closing() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.request_human(id, agent("A"), Private::new("reason"), 600_000)
        .unwrap();
    let taken = hub.take(id).await.unwrap();
    assert_eq!(taken.epoch, 3);

    let status = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move { hub.takeover_status(id, "A", 45_000).await })
    };
    tokio::task::yield_now().await;
    assert!(
        !status.is_finished(),
        "status is waiting while a person holds control"
    );
    hub.close(Duration::from_secs(30)).await;
    hub.hand_back(id, taken.epoch, Some(Private::new("keep me")))
        .expect("hand back works while closing");

    let result = status.await.unwrap();
    assert_closing(result.unwrap_err());

    let state = saved_state(&dir).expect("state was saved");
    let record = state.spaces.get(&id).expect("saved space");
    assert_eq!(record.lease.owner(), Owner::Agent);
    let notes = record.lease.notes();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].text.expose(), "keep me");
    assert_eq!(notes[0].for_agent.as_deref(), Some("A"));
    let snapshot = hub.snapshot();
    let view = snapshot
        .spaces
        .iter()
        .find(|space| space.id == id)
        .expect("space view");
    assert_eq!(view.lease.owner, Owner::Agent);
}
