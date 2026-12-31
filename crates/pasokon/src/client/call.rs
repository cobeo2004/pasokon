//! DaemonClient: the token, retry and error rules for one tool call.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use hyper::header::HeaderValue;
use serde_json::{Value, json};

use super::caller::{Agent, Space};
use super::error::{ClientError, LOST_MESSAGE, TIMED_OUT_MESSAGE};
use super::http::{self, HttpOutcome};
use super::info::{self, DaemonInfo};

type Lookup = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// One tool answer: its result and whether a person's note is waiting.
pub struct Answer {
    /// The tool's result value.
    pub result: Value,
    /// True when the daemon says a note is waiting for this agent.
    pub note_waiting: bool,
}

/// Calls the daemon's agent tool route with a stable caller identity.
pub struct DaemonClient {
    agent: Agent,
    space: Space,
    lookup: Lookup,
    data_dir: Option<PathBuf>,
}

impl DaemonClient {
    /// Builds a client that reads the process environment and default data folder.
    pub fn new(agent: Agent, space: Space) -> Self {
        Self::with_lookup(agent, space, |name| std::env::var(name).ok())
    }

    /// Builds a client with an explicit environment lookup and default data folder.
    pub fn with_lookup(
        agent: Agent,
        space: Space,
        lookup: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
    ) -> Self {
        Self {
            agent,
            space,
            lookup: Arc::new(lookup),
            data_dir: None,
        }
    }

    /// Builds a client with an explicit environment lookup and data folder.
    pub fn with_data_dir(
        agent: Agent,
        space: Space,
        lookup: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
        data_dir: PathBuf,
    ) -> Self {
        Self {
            agent,
            space,
            lookup: Arc::new(lookup),
            data_dir: Some(data_dir),
        }
    }

    /// Runs one tool and returns its `result` value or a safe error.
    pub async fn tool(
        &self,
        name: &str,
        args: Value,
        limit: Duration,
    ) -> Result<Value, ClientError> {
        Ok(self.call(name, args, limit).await?.result)
    }

    /// Runs one tool with an optional expected control number.
    pub async fn tool_at(
        &self,
        name: &str,
        args: Value,
        limit: Duration,
        epoch: Option<u64>,
    ) -> Result<Value, ClientError> {
        Ok(self.call_at(name, args, limit, epoch).await?.result)
    }

    /// Runs one tool and returns its result and waiting-note flag.
    pub async fn call(
        &self,
        name: &str,
        args: Value,
        limit: Duration,
    ) -> Result<Answer, ClientError> {
        self.call_at(name, args, limit, None).await
    }

    /// Runs one tool with an optional expected control number.
    pub async fn call_at(
        &self,
        name: &str,
        args: Value,
        limit: Duration,
        epoch: Option<u64>,
    ) -> Result<Answer, ClientError> {
        let mut payload = json!({
            "space": &self.space,
            "agent": &self.agent,
            "args": args,
        });
        if let Some(epoch) = epoch
            && let Some(object) = payload.as_object_mut()
        {
            object.insert("epoch".to_string(), json!(epoch));
        }
        let body = serde_json::to_vec(&payload).map_err(|_| bad_answer())?;
        let mut info = self.load_info()?;
        let mut token = self.choose_token(&info);
        let mut retried = false;
        loop {
            let outcome = http::send(info.port, name, &token, &body, limit).await;
            match outcome {
                HttpOutcome::Response { status: 401, .. } => {
                    if retried {
                        return Err(ClientError::new(
                            "backend_failed",
                            "The service refused this command. Try again.",
                        ));
                    }
                    info = self.load_info()?;
                    token = info.token.clone();
                    retried = true;
                }
                HttpOutcome::Response { status: 200, body } => {
                    return parse_answer(&body);
                }
                HttpOutcome::Response { body, .. } => {
                    return Err(parse_error(&body));
                }
                HttpOutcome::NotConnected => {
                    let fresh = self.load_info()?;
                    if !retried && (fresh.port != info.port || fresh.pid != info.pid) {
                        info = fresh;
                        token = info.token.clone();
                        retried = true;
                    } else {
                        return Err(daemon_not_running());
                    }
                }
                HttpOutcome::Lost => {
                    return Err(ClientError::new("backend_failed", LOST_MESSAGE));
                }
                HttpOutcome::TimedOut => {
                    return Err(ClientError::new("backend_failed", TIMED_OUT_MESSAGE));
                }
                HttpOutcome::TooLarge => return Err(bad_answer()),
            }
        }
    }

    /// The same agent, lookup and data folder, fixed to one Space id.
    pub fn for_space(&self, id: &str) -> DaemonClient {
        DaemonClient {
            agent: self.agent.clone(),
            space: Space {
                id: Some(id.to_string()),
                env: None,
                cwd: None,
            },
            lookup: Arc::clone(&self.lookup),
            data_dir: self.data_dir.clone(),
        }
    }

    /// The caller identity sent with every call.
    pub fn agent(&self) -> &Agent {
        &self.agent
    }

    /// The Space sent with every call.
    pub fn space(&self) -> &Space {
        &self.space
    }

    fn load_info(&self) -> Result<DaemonInfo, ClientError> {
        match &self.data_dir {
            Some(dir) => info::read_in(dir),
            None => info::read(),
        }
    }

    fn choose_token(&self, info: &DaemonInfo) -> String {
        match (self.lookup)("PASOKON_TOKEN") {
            Some(token) if header_usable(&token) => token,
            _ => info.token.clone(),
        }
    }
}

fn header_usable(token: &str) -> bool {
    !token.is_empty() && HeaderValue::from_str(&format!("Bearer {token}")).is_ok()
}

fn parse_answer(body: &[u8]) -> Result<Answer, ClientError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| bad_answer())?;
    let object = value.as_object().ok_or_else(bad_answer)?;
    let result = object.get("result").cloned().ok_or_else(bad_answer)?;
    let note_waiting = match object.get("noteWaiting") {
        None => false,
        Some(Value::Bool(value)) => *value,
        Some(_) => return Err(bad_answer()),
    };
    Ok(Answer {
        result,
        note_waiting,
    })
}

fn parse_error(body: &[u8]) -> ClientError {
    let parsed = serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|value| error_envelope(&value));
    parsed.unwrap_or_else(bad_answer)
}

fn error_envelope(value: &Value) -> Option<ClientError> {
    let error = value.as_object()?.get("error")?.as_object()?;
    let code = error.get("code")?.as_str()?;
    let message = error.get("message")?.as_str()?;
    Some(ClientError::new(code, message))
}

fn daemon_not_running() -> ClientError {
    ClientError::new(
        "daemon_not_running",
        "The pasokon service is not running. Open Orca with the pasokon plugin on.",
    )
}

fn bad_answer() -> ClientError {
    ClientError::new(
        "backend_failed",
        "The service gave an answer pasokon does not understand.",
    )
}
