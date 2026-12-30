//! Calling one cua-driver tool and returning its structured JSON.

use std::time::Duration;

use cua_spacesd_client::{Error as ClientError, pb};
use pasokon_core::CoreError;
use serde_json::Value;

use super::connections::Connection;
use super::errors;

const DRIVER_TIMEOUT: Duration = Duration::from_secs(15);

pub(crate) async fn call(
    connection: &Connection,
    name: &str,
    arguments: Value,
) -> Result<Value, CoreError> {
    let request = pb::CallToolRequest {
        name: name.to_string(),
        arguments_json: arguments.to_string(),
        timeout: None,
    };
    let response = match tokio::time::timeout(
        DRIVER_TIMEOUT,
        connection.client().driver().call_tool(request),
    )
    .await
    {
        Ok(Ok(response)) => response.into_inner(),
        Ok(Err(status)) => return Err(connection.fail(ClientError::from(status))),
        Err(_) => return Err(errors::timeout_error()),
    };
    if response.is_error {
        return Err(errors::desktop_failed());
    }
    serde_json::from_str(&response.structured_json).map_err(|_| errors::desktop_failed())
}
