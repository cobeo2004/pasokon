//! Calling one cua-driver tool and returning its structured JSON.

use cua_spacesd_client::pb;
use pasokon_core::CoreError;
use serde_json::Value;

use super::connections::Connection;
use super::errors;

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
    let mut driver = connection.client().driver();
    let response = connection
        .request(connection.timeouts().request, || driver.call_tool(request))
        .await?
        .into_inner();
    if response.is_error {
        return Err(errors::desktop_failed());
    }
    serde_json::from_str(&response.structured_json).map_err(|_| errors::desktop_failed())
}
