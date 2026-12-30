//! The protocol Lease shape built from a hub LeaseView.

use pasokon_core::Owner;
use serde::Serialize;

use crate::daemon::LeaseView;

/// A lease exactly as the plugin protocol declares it.
#[derive(Serialize)]
#[serde(tag = "owner", rename_all = "snake_case")]
pub(crate) enum LeaseWire {
    Agent {
        epoch: u64,
        agent: Option<AgentSeen>,
    },
    AgentRequestedHuman {
        epoch: u64,
        agent: AgentLabel,
        reason: String,
        #[serde(rename = "requestedAt")]
        requested_at: u64,
        #[serde(rename = "expiresAt")]
        expires_at: u64,
    },
    Human {
        epoch: u64,
        since: u64,
        request: Option<HumanRequest>,
    },
}

#[derive(Serialize)]
pub(crate) struct AgentSeen {
    label: String,
    #[serde(rename = "lastActionAt")]
    last_action_at: u64,
}

#[derive(Serialize)]
pub(crate) struct AgentLabel {
    label: String,
}

#[derive(Serialize)]
pub(crate) struct HumanRequest {
    #[serde(rename = "agentLabel")]
    agent_label: String,
    reason: String,
    waiting: bool,
}

pub(crate) fn from_view(view: &LeaseView) -> LeaseWire {
    match view.owner {
        Owner::Agent => LeaseWire::Agent {
            epoch: view.epoch,
            agent: agent_seen(view),
        },
        Owner::AgentRequestedHuman => match &view.request {
            Some(request) => LeaseWire::AgentRequestedHuman {
                epoch: view.epoch,
                agent: AgentLabel {
                    label: request.agent.label.clone(),
                },
                reason: request.reason.expose().to_string(),
                requested_at: request.requested_at,
                expires_at: request.expires_at,
            },
            None => LeaseWire::Agent {
                epoch: view.epoch,
                agent: agent_seen(view),
            },
        },
        Owner::Human => LeaseWire::Human {
            epoch: view.epoch,
            since: view.since,
            request: view.request.as_ref().map(|request| HumanRequest {
                agent_label: request.agent.label.clone(),
                reason: request.reason.expose().to_string(),
                waiting: request.waiting,
            }),
        },
    }
}

fn agent_seen(view: &LeaseView) -> Option<AgentSeen> {
    view.last_agent.as_ref().map(|seen| AgentSeen {
        label: seen.agent.label.clone(),
        last_action_at: seen.at,
    })
}
