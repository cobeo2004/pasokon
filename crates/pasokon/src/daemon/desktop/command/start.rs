//! The start task for one command.

use cua_spacesd_client::{Command, Error as ClientError, ProcessHandle};
use pasokon_core::CoreError;

use super::stop::{self, Handle};
use crate::daemon::desktop::connection::Connection;
use crate::daemon::desktop::errors;

pub(crate) enum StartOutcome {
    Started(Box<ProcessHandle>),
    Unwanted,
    Failed(CoreError),
}

pub(crate) async fn run(
    cmd: Command,
    connection: Connection,
    tag: String,
    shared: Handle,
) -> StartOutcome {
    let limit = connection.timeouts().request;
    match tokio::time::timeout(limit, connection.client().spawn(cmd)).await {
        Err(_) => {
            stop::kill_tag(connection.client(), &tag).await;
            StartOutcome::Failed(connection.timed_out())
        }
        Ok(Err(error)) => {
            if errors::drops_connection(&error) || matches!(error, ClientError::Protocol(_)) {
                stop::kill_tag(connection.client(), &tag).await;
            }
            StartOutcome::Failed(connection.fail(error))
        }
        Ok(Ok(handle)) => {
            if stop::publish(&shared, connection.client(), &tag) {
                StartOutcome::Started(Box::new(handle))
            } else {
                stop::kill_tag(connection.client(), &tag).await;
                StartOutcome::Unwanted
            }
        }
    }
}
