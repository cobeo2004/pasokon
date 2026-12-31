use std::collections::HashMap;
use std::net::TcpListener;

use pasokon::client::{Agent, ClientError, DaemonClient, Space};

pub(super) const LOST: &str =
    "The service stopped before it answered. The action may have happened.";
pub(super) const TIMED_OUT: &str =
    "The service did not answer in time. The action may have happened.";
pub(super) const REFUSED: &str = "The service refused this command. Try again.";
pub(super) const BAD_ANSWER: &str = "The service gave an answer pasokon does not understand.";
pub(super) const NOT_RUNNING: &str =
    "The pasokon service is not running. Open Orca with the pasokon plugin on.";

pub(super) fn env(
    pairs: &[(&str, &str)],
) -> impl Fn(&str) -> Option<String> + Send + Sync + 'static {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect();
    move |name: &str| map.get(name).cloned()
}

pub(super) fn none() -> impl Fn(&str) -> Option<String> + Send + Sync + 'static {
    |_| None
}

pub(super) fn client(
    dir: &std::path::Path,
    id: &str,
    space_id: Option<&str>,
    lookup: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
) -> DaemonClient {
    DaemonClient::with_data_dir(
        Agent {
            id: id.to_string(),
            label: "Agent".to_string(),
        },
        Space {
            id: space_id.map(str::to_string),
            env: None,
            cwd: None,
        },
        lookup,
        dir.to_path_buf(),
    )
}

pub(super) fn closed_port() -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind");
    let port = listener.local_addr().expect("addr").port();
    drop(listener);
    port
}

pub(super) fn check(error: &ClientError, code: &str, message: &str) {
    assert_eq!(error.code, code);
    assert_eq!(error.message, message);
}

pub(super) fn count_header(request: &[u8], name: &str) -> usize {
    let end = crate::support::find(request, b"\r\n\r\n").expect("head end");
    let head = String::from_utf8_lossy(&request[..end]);
    head.lines()
        .skip(1)
        .filter(|line| {
            line.split_once(':')
                .is_some_and(|(key, _)| key.eq_ignore_ascii_case(name))
        })
        .count()
}
