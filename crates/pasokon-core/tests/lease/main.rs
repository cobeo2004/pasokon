use pasokon_core::{AgentRef, Lease, Private};

const T0: u64 = 1_000_000;

fn agent(id: &str) -> AgentRef {
    AgentRef {
        id: id.to_string(),
        label: format!("Agent {id}"),
    }
}

fn reason() -> Private {
    Private::new("I need a person to sign in.")
}

fn note(text: &str) -> Option<Private> {
    Some(Private::new(text))
}

fn texts(notes: Vec<Private>) -> Vec<String> {
    notes
        .into_iter()
        .map(|text| text.expose().to_string())
        .collect()
}

fn requested_lease(now: u64) -> Lease {
    let mut lease = Lease::new(now);
    lease
        .request_human(agent("A"), reason(), 15_000, now)
        .unwrap();
    lease
}

fn human_requested_lease(now: u64) -> Lease {
    let mut lease = requested_lease(now);
    assert!(lease.take(now + 10));
    lease
}

fn human_lease(now: u64) -> Lease {
    let mut lease = Lease::new(now);
    assert!(lease.take(now));
    lease
}

mod control;
mod notes;
mod pen;
mod person;
mod privacy;
mod restart;
mod sequences;
