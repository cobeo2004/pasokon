//! Running the embedded Python browser helper and checking its answer envelope.

use std::sync::Arc;
use std::time::Duration;

use cua_spacesd_client::Command;
use pasokon_core::{CoreError, ErrorCode};
use serde::Deserialize;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::super::call::{Call, Turn};
use super::super::command::runner::{self, Capture, Limits, Request};
use super::super::command::{StopHandle, stop_handle, stop_process};
use super::super::connection::Connection;
use super::super::errors;
use super::super::viewer::Shown;
use crate::daemon::server::agent::{SpaceSpec, resolve_space};

const PROGRAM: &str = concat!(
    include_str!("helper/chrome.py"),
    "\n",
    include_str!("helper/cdp.py"),
    "\n",
    "STATE_JS = r\"\"\"",
    include_str!("helper/js/state.js"),
    "\"\"\"\n",
    "CLICK_JS = r\"\"\"",
    include_str!("helper/js/click.js"),
    "\"\"\"\n",
    "TYPE_JS = r\"\"\"",
    include_str!("helper/js/type.js"),
    "\"\"\"\n",
    "LOGIN_JS = r\"\"\"",
    include_str!("helper/js/login_find.js"),
    "\n",
    include_str!("helper/js/login.js"),
    "\"\"\"\n",
    include_str!("helper/open.py"),
    "\n",
    include_str!("helper/state.py"),
    "\n",
    include_str!("helper/act.py"),
    "\n",
    include_str!("helper/login.py"),
    "\n",
    include_str!("helper/main.py"),
);
const MAX_ANSWER_BYTES: usize = 8 * 1024 * 1024;
const KEEP_STDERR_BYTES: usize = 16 * 1024;
const CALL_TIMEOUT: Duration = Duration::from_secs(30);

const NO_PAGE: &str = "The page could not be opened.";
const NO_ELEMENT: &str = "There is no such element on the page.";
const TAB_GONE: &str = "That tab is not open any more.";
const COVERED: &str = "Something covers that element.";
const NO_ANSWER: &str = "The page does not answer. It may show a dialog: take a screenshot.";
const NOT_TEXT: &str = "That element does not take text.";
const NO_PAGE_OPEN: &str = "No page is open. Use browser_open first.";
const NO_LOGIN: &str = "There is no login field on this page.";
const AMBIGUOUS: &str = "There is more than one such field. Name it with a selector.";
const NOT_PASSWORD: &str = "That is not a password field.";
const PAGE_CHANGED: &str = "The page changed. Look at it again.";
const OTHER_ORIGIN: &str = "This login is not for the address that is open.";

pub(crate) fn no_page() -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, NO_PAGE)
}

pub(crate) fn no_element() -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, NO_ELEMENT)
}

pub(crate) fn tab_gone() -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, TAB_GONE)
}

pub(crate) fn covered() -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, COVERED)
}

pub(crate) fn no_answer() -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, NO_ANSWER)
}

pub(crate) fn not_text() -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, NOT_TEXT)
}

pub(crate) fn no_page_open() -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, NO_PAGE_OPEN)
}

pub(crate) fn value_too_large() -> CoreError {
    CoreError::new(ErrorCode::FileTooLarge, "The file is too large.")
}

pub(crate) async fn change(
    call: &Call,
    space: &SpaceSpec,
    request: Value,
    shown: Option<Shown>,
) -> Result<Value, CoreError> {
    let id = resolve_space(call, space).await?;
    let shared = stop_handle();
    let release_shared = Arc::clone(&shared);
    let release = async move {
        stop_process(&release_shared).await;
    };
    let caller_gone = call.caller_gone.clone();
    call.change_with_release(
        id,
        Turn::Take,
        move |connection| async move {
            if let Some(shown) = shown {
                connection.connections().viewers().show(id, shown);
            }
            invoke(connection, request, shared, caller_gone).await
        },
        release,
    )
    .await
}

pub(crate) async fn read(
    call: &Call,
    space: &SpaceSpec,
    request: Value,
) -> Result<Value, CoreError> {
    let id = resolve_space(call, space).await?;
    let shared = stop_handle();
    let release_shared = Arc::clone(&shared);
    let release = async move {
        stop_process(&release_shared).await;
    };
    let caller_gone = call.caller_gone.clone();
    call.read_with_release(
        id,
        move |connection| async move { invoke(connection, request, shared, caller_gone).await },
        release,
    )
    .await
}

async fn invoke(
    connection: Connection,
    request: Value,
    shared: StopHandle,
    caller_gone: CancellationToken,
) -> Result<Value, CoreError> {
    let stdin = serde_json::to_vec(&request).map_err(|_| errors::desktop_failed())?;
    let command = Command::new("python3").arg("-I").arg("-c").arg(PROGRAM);
    let request = Request {
        command,
        limits: Limits {
            timeout: CALL_TIMEOUT,
            grace: Duration::ZERO,
        },
        capture: Capture {
            stdout: MAX_ANSWER_BYTES,
            stderr: KEEP_STDERR_BYTES,
        },
        stdin: Some(stdin),
        kill_on_disconnect: true,
    };
    let output = runner::run(request, connection, shared, caller_gone).await?;
    if output.status.timed_out {
        return Err(no_answer());
    }
    if output.dropped > 0
        || output.status.code != Some(0)
        || output.status.signal.is_some()
        || output.status.signal_number.is_some()
        || output.stdout.total() > MAX_ANSWER_BYTES as u64
    {
        return Err(errors::desktop_failed());
    }
    let (text, cut) = output.stdout.finish();
    if cut {
        return Err(errors::desktop_failed());
    }
    let answer: Value = serde_json::from_str(&text).map_err(|_| errors::desktop_failed())?;
    parse_envelope(answer)
}

fn parse_envelope(answer: Value) -> Result<Value, CoreError> {
    if let Ok(ok) = serde_json::from_value::<OkAnswer>(answer.clone())
        && ok.ok
    {
        return Ok(ok.result);
    }
    if let Ok(err) = serde_json::from_value::<ErrAnswer>(answer)
        && !err.ok
    {
        return match err.error.as_str() {
            "no_page" => Err(no_page()),
            "no_element" => Err(no_element()),
            "bad_selector" => Err(errors::invalid_input()),
            "tab_gone" => Err(tab_gone()),
            "covered" => Err(covered()),
            "no_answer" => Err(no_answer()),
            "not_text" => Err(not_text()),
            "no_page_open" => Err(no_page_open()),
            "value_too_large" => Err(value_too_large()),
            "no_login" => Err(CoreError::new(ErrorCode::InvalidInput, NO_LOGIN)),
            "ambiguous" => Err(CoreError::new(ErrorCode::InvalidInput, AMBIGUOUS)),
            "not_password" => Err(CoreError::new(ErrorCode::InvalidInput, NOT_PASSWORD)),
            "page_changed" => Err(CoreError::new(ErrorCode::BackendFailed, PAGE_CHANGED)),
            "other_origin" => Err(CoreError::new(ErrorCode::OriginMismatch, OTHER_ORIGIN)),
            "backend" => Err(errors::desktop_failed()),
            _ => Err(errors::desktop_failed()),
        };
    }
    Err(errors::desktop_failed())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OkAnswer {
    ok: bool,
    result: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ErrAnswer {
    ok: bool,
    error: String,
}

pub(crate) const TAB_ID_LEN: usize = 32;

pub(crate) fn valid_tab_id(text: &str) -> bool {
    text.len() == TAB_ID_LEN
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'A'..=b'F'))
}

pub(crate) fn check_tab_arg(tab_id: &Option<String>) -> Result<(), CoreError> {
    match tab_id {
        Some(id) if !valid_tab_id(id) => Err(errors::invalid_input()),
        _ => Ok(()),
    }
}
