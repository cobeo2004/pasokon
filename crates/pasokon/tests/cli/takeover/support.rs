use std::process::Child;
use std::time::Duration;

use pasokon_core::Owner;

use super::super::harness;

pub(super) async fn wait_output(child: Child) -> std::process::Output {
    let handle =
        tokio::task::spawn_blocking(move || child.wait_with_output().expect("wait pasokon"));
    tokio::time::timeout(Duration::from_secs(15), handle)
        .await
        .expect("pasokon did not finish in time")
        .expect("join wait")
}

pub(super) async fn owner_is(
    harness: &harness::Harness,
    id: pasokon_core::SpaceId,
    owner: Owner,
) -> bool {
    harness
        .hub
        .snapshot()
        .spaces
        .into_iter()
        .find(|view| view.id == id)
        .is_some_and(|view| view.lease.owner == owner)
}
