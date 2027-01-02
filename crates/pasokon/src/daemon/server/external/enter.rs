//! Turning a one-time nonce into an installed page session and its redirect.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::header::LOCATION;
use axum::http::{HeaderValue, StatusCode};
use axum::response::Response;
use cua_spacesd_client::pb;
use pasokon_core::Owner;

use super::super::router::AppState;
use super::headers::{closed_error, closed_page, wrong_page};
use crate::daemon::auth::Token;
use crate::daemon::desktop::connection::Connection;
use crate::daemon::external::{PageError, Session, spawn_watch};

const TICKET_SECONDS: i64 = 12 * 60 * 60;
// Cua keeps input for one identity until 5 s after its last key; one fixed identity lets a person's next page in at once.
const PERSON_ID: &str = "pasokon-person";

pub(crate) async fn enter(State(state): State<AppState>, Path(token): Path<String>) -> Response {
    let external = state.connections.external();
    let Some(nonce) = external.take_nonce(&token) else {
        return closed_page();
    };
    if state.hub.now() >= nonce.expires_at {
        return closed_page();
    }
    if state.hub.viewer_admit(nonce.space).is_err() {
        return closed_page();
    }
    let Some((owner, epoch)) = state.hub.lease_now(nonce.space) else {
        return closed_page();
    };
    if epoch != nonce.epoch {
        return closed_page();
    }
    let human = owner == Owner::Human;
    let connection = match state.connections.acquire(nonce.space).await {
        Ok(connection) => connection,
        Err(_) => return closed_error(),
    };
    match external.page_files(&connection).await {
        Ok(_) => {}
        Err(PageError::WrongHash) => return wrong_page(),
        Err(PageError::Fetch) => return closed_error(),
    }
    let ticket = match create_ticket(&connection, human).await {
        Ok(ticket) => ticket,
        Err(()) => return closed_error(),
    };
    let (Ok(sid), Ok(key)) = (Token::generate(), Token::generate()) else {
        return closed_error();
    };
    let session = Arc::new(Session::new(
        sid,
        key,
        nonce.space,
        epoch,
        human,
        ticket,
        connection.client().clone(),
    ));
    match external.install(Arc::clone(&session), &state.hub, owner, epoch) {
        Ok(evicted) => {
            if let Some(old) = evicted {
                let viewers = Arc::clone(&external);
                tokio::spawn(async move { viewers.finish_removed(old).await });
            }
            spawn_watch(
                Arc::clone(&state.hub),
                Arc::clone(&external),
                Arc::clone(&session),
                state.shutdown.clone(),
            );
            let mut fragment = format!("#ticket={}&clipboard=0&audio=off", session.key().as_str());
            if !human {
                fragment = format!(
                    "#ticket={}&view_only=1&clipboard=0&audio=off",
                    session.key().as_str()
                );
            }
            let location = format!("/x/{}/viewer/{}", session.sid().as_str(), fragment);
            redirect(&location)
        }
        Err(_) => closed_page(),
    }
}

async fn create_ticket(connection: &Connection, human: bool) -> Result<String, ()> {
    let policy = if human {
        pb::SessionPolicy::AllowActivation as i32
    } else {
        pb::SessionPolicy::ViewOnly as i32
    };
    let mut request = pb::CreateViewerTicketRequest {
        ttl: Some(Default::default()),
        policy,
        clipboard: false,
        files_root: String::new(),
        audio_uplink: false,
        principal: human.then(|| pb::Principal {
            id: PERSON_ID.to_string(),
            ..Default::default()
        }),
    };
    if let Some(ttl) = request.ttl.as_mut() {
        ttl.seconds = TICKET_SECONDS;
        ttl.nanos = 0;
    }
    let limit = connection.timeouts().request;
    let mut client = connection.client().system();
    let reply = connection
        .request(limit, || client.create_viewer_ticket(request))
        .await
        .map_err(|_| ())?
        .into_inner();
    if reply.ticket.is_empty() {
        return Err(());
    }
    Ok(reply.ticket)
}

fn redirect(location: &str) -> Response {
    let Ok(value) = HeaderValue::from_str(location) else {
        return closed_error();
    };
    let mut response = Response::new(Body::empty());
    *response.status_mut() = StatusCode::SEE_OTHER;
    response.headers_mut().insert(LOCATION, value);
    response
}
