use pasokon_core::{Backend, Binding, Guest, Lease, Power, Runtime, SpaceId, SpaceRecord, State};

fn id(number: u64) -> SpaceId {
    SpaceId::from_bytes(number.to_be_bytes())
}

fn record(number: u64, name: &str, backend: Backend) -> SpaceRecord {
    SpaceRecord {
        id: id(number),
        name: name.to_string(),
        backend,
        guest: Guest::Linux,
        paused_by_person: false,
        binding: None,
        removed_workspace: None,
        lease: Lease::new(1_000),
        created_at: 100,
        last_active_at: 200,
        remote_address: None,
        synced: None,
    }
}

fn with_binding(
    mut record: SpaceRecord,
    workspace_id: &str,
    name: &str,
    path: &str,
) -> SpaceRecord {
    record.binding = Some(Binding {
        workspace_id: workspace_id.to_string(),
        name: name.to_string(),
        path: path.to_string(),
    });
    record
}

fn binding(workspace_id: &str, name: &str, path: &str) -> Binding {
    Binding {
        workspace_id: workspace_id.to_string(),
        name: name.to_string(),
        path: path.to_string(),
    }
}

fn runtime(space: SpaceId, runtime_id: &str, power: Power) -> Runtime {
    Runtime {
        runtime_id: runtime_id.to_string(),
        name: space.container_name(),
        power,
        created_at: Some(500),
    }
}

fn state_with(records: Vec<SpaceRecord>) -> State {
    let mut state = State::new();
    for record in records {
        state.add(record).unwrap();
    }
    state
}

mod ids;
mod rebind;
mod reconcile;
mod remote;
mod resolve;
mod state;
mod synced;
mod workspaces;
