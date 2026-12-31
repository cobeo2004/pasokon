use std::sync::Arc;
use std::time::Duration;

use pasokon::backend::fake::FakeBackend;
use pasokon::daemon::TakeoverState;
use pasokon_core::{ErrorCode, Owner, Private};

use crate::support::{
    ManualClock, agent, create_desk, fail_disk, limits, open, restore_disk, view,
};

#[tokio::test]
async fn takeover_status_reports_waiting_then_times_out_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock.clone()).await;
    let id = create_desk(&hub, "Desk").await;
    let epoch = hub
        .request_human(id, agent("A"), Private::new("reason"), 60_000)
        .unwrap();
    assert_eq!(epoch, 2);
    let waiting = hub.takeover_status(id, "A", 0).await.unwrap();
    assert_eq!(waiting.state, TakeoverState::Waiting { expires_at: 61_000 });
    assert_eq!(waiting.epoch, 2);

    clock.set(61_000);
    let timed_out = tokio::time::timeout(
        Duration::from_millis(100),
        hub.takeover_status(id, "A", 45_000),
    )
    .await
    .expect("timed out request returns at once")
    .unwrap();
    assert_eq!(
        timed_out.state,
        TakeoverState::HumanInControl { timed_out: true }
    );
    let view = view(&hub, id);
    assert_eq!(view.lease.owner, Owner::Human);
    assert_eq!(
        view.lease.request.as_ref().map(|request| request.waiting),
        Some(false)
    );
}

#[tokio::test]
async fn takeover_status_wait_ends_on_a_change() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.request_human(id, agent("A"), Private::new("reason"), 60_000)
        .unwrap();
    let status = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move { hub.takeover_status(id, "A", 45_000).await })
    };
    tokio::task::yield_now().await;
    assert!(!status.is_finished());
    hub.take(id).await.unwrap();
    let state = status.await.unwrap().unwrap();
    assert_eq!(
        state.state,
        TakeoverState::HumanInControl { timed_out: false }
    );
    assert_eq!(state.epoch, 3);
    assert_eq!(view(&hub, id).lease.owner, Owner::Human);
}

#[tokio::test(start_paused = true)]
async fn takeover_status_waits_at_most_45_seconds() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.request_human(id, agent("A"), Private::new("reason"), 60_000)
        .unwrap();
    let start = tokio::time::Instant::now();
    let state = hub.takeover_status(id, "A", u64::MAX).await.unwrap();
    assert_eq!(state.state, TakeoverState::Waiting { expires_at: 61_000 });
    assert_eq!(start.elapsed(), Duration::from_secs(45));
}

#[tokio::test]
async fn notes_are_delivered_once_and_only_to_the_right_agent() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.request_human(id, agent("A"), Private::new("reason"), 60_000)
        .unwrap();
    let taken = hub.take(id).await.unwrap();
    hub.hand_back(id, taken.epoch, Some(Private::new("note for A")))
        .unwrap();

    let for_b = hub.takeover_status(id, "B", 0).await.unwrap();
    match for_b.state {
        TakeoverState::AgentInControl { notes } => assert!(notes.is_empty()),
        other => panic!("unexpected state {other:?}"),
    }
    let for_a = hub.takeover_status(id, "A", 0).await.unwrap();
    match for_a.state {
        TakeoverState::AgentInControl { notes } => {
            assert_eq!(notes.len(), 1);
            assert_eq!(notes[0].expose(), "note for A");
        }
        other => panic!("unexpected state {other:?}"),
    }
    let again = hub.takeover_status(id, "A", 0).await.unwrap();
    match again.state {
        TakeoverState::AgentInControl { notes } => assert!(notes.is_empty()),
        other => panic!("unexpected state {other:?}"),
    }
}

#[tokio::test]
async fn notes_are_saved_before_they_are_returned() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.request_human(id, agent("A"), Private::new("reason"), 60_000)
        .unwrap();
    let taken = hub.take(id).await.unwrap();
    hub.hand_back(id, taken.epoch, Some(Private::new("keep me")))
        .unwrap();
    fail_disk(&dir);
    let error = hub.takeover_status(id, "A", 0).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The change could not be saved.");
    restore_disk(&dir);
    let state = hub.takeover_status(id, "A", 0).await.unwrap();
    match state.state {
        TakeoverState::AgentInControl { notes } => {
            assert_eq!(notes.len(), 1);
            assert_eq!(notes[0].expose(), "keep me");
        }
        other => panic!("unexpected state {other:?}"),
    }
}

#[tokio::test]
async fn request_human_rolls_back_on_save_failure_and_rejects_bad_input() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    let error = hub
        .request_human(id, agent("A"), Private::new("reason"), 0)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(view(&hub, id).lease.owner, Owner::Agent);
    fail_disk(&dir);
    let error = hub
        .request_human(id, agent("A"), Private::new("reason"), 60_000)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The change could not be saved.");
    assert_eq!(view(&hub, id).lease.owner, Owner::Agent);
    restore_disk(&dir);
}

#[tokio::test]
async fn takeover_status_waits_while_a_person_is_in_control_and_answers_on_hand_back() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.request_human(id, agent("A"), Private::new("reason"), 600_000)
        .unwrap();
    let taken = hub.take(id).await.unwrap();
    let status = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move { hub.takeover_status(id, "A", 45_000).await })
    };
    tokio::task::yield_now().await;
    assert!(!status.is_finished());
    hub.hand_back(id, taken.epoch, Some(Private::new("note for A")))
        .unwrap();
    let state = status.await.unwrap().unwrap();
    match state.state {
        TakeoverState::AgentInControl { notes } => {
            assert_eq!(notes.len(), 1);
            assert_eq!(notes[0].expose(), "note for A");
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn takeover_status_while_human_answers_at_the_time_limit() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    hub.request_human(id, agent("A"), Private::new("reason"), 600_000)
        .unwrap();
    hub.take(id).await.unwrap();
    let start = tokio::time::Instant::now();
    let state = hub.takeover_status(id, "A", 45_000).await.unwrap();
    assert_eq!(
        state.state,
        TakeoverState::HumanInControl { timed_out: false }
    );
    assert_eq!(start.elapsed(), Duration::from_secs(45));
}

#[tokio::test]
async fn takeover_status_person_take_during_wait_answers_at_once() {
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
    hub.take(id).await.unwrap();
    let state = tokio::time::timeout(Duration::from_millis(500), status)
        .await
        .expect("status answers at once")
        .unwrap()
        .unwrap();
    assert_eq!(
        state.state,
        TakeoverState::HumanInControl { timed_out: false }
    );
}

#[tokio::test(start_paused = true)]
async fn takeover_status_answers_after_hand_back_even_with_a_new_request_at_once() {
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
    tokio::time::sleep(Duration::from_millis(100)).await;
    let epoch = view(&hub, id).lease.epoch;
    hub.hand_back(id, epoch, Some(Private::new("keep me")))
        .unwrap();
    let second = hub
        .request_human(id, agent("B"), Private::new("again"), 600_000)
        .unwrap();
    let state = tokio::time::timeout(Duration::from_millis(500), status)
        .await
        .expect("status answers at once")
        .unwrap()
        .unwrap();
    assert_eq!(
        state.state,
        TakeoverState::Waiting {
            expires_at: 601_000
        }
    );
    hub.hand_back(id, second, None).unwrap();
    match hub.takeover_status(id, "A", 0).await.unwrap().state {
        TakeoverState::AgentInControl { notes } => {
            assert_eq!(notes.len(), 1);
            assert_eq!(notes[0].expose(), "keep me");
        }
        other => panic!("unexpected {other:?}"),
    }
}
