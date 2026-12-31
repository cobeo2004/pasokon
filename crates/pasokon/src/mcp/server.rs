//! The rmcp ServerHandler for both modes.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use rmcp::ServerHandler;
use rmcp::model::{
    CacheScope, CallToolRequestParams, CallToolResponse, CallToolResult, ErrorData as McpError,
    Implementation, JsonObject, ListToolsResult, PaginatedRequestParams, ServerCapabilities,
    ServerConfig, Tool,
};
use rmcp::service::{RequestContext, RoleServer};
use serde_json::Value;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use super::{direct, execute, search, tools};
use crate::client::DaemonClient;

/// How many `execute` scripts one server runs at once.
pub const MAX_RUNS: usize = 4;

/// Which tools the server shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Only `search` and `execute`.
    CodeMode,
    /// Every catalog tool by itself.
    Direct,
}

/// The state shared by every MCP request.
pub struct Server {
    pub(crate) client: DaemonClient,
    pub(crate) mode: Mode,
    pub(crate) shutdown: CancellationToken,
    pub(crate) runs: Arc<Semaphore>,
    pub(crate) progress_interval: Duration,
    pub(crate) program: PathBuf,
}

impl Server {
    /// Builds one server with its run limit, shutdown token, progress interval and child program.
    pub fn new(
        client: DaemonClient,
        mode: Mode,
        shutdown: CancellationToken,
        progress_interval: Duration,
        program: PathBuf,
    ) -> Self {
        Self {
            client,
            mode,
            shutdown,
            runs: Arc::new(Semaphore::new(MAX_RUNS)),
            progress_interval,
            program,
        }
    }
}

/// Cancels the target token when either source token is cancelled.
pub(crate) fn cancel_on(
    request: &CancellationToken,
    shutdown: &CancellationToken,
) -> (CancellationToken, tokio::task::JoinHandle<()>) {
    let target = CancellationToken::new();
    let task_target = target.clone();
    let request = request.clone();
    let shutdown = shutdown.clone();
    let handle = tokio::spawn(async move {
        tokio::select! {
            _ = request.cancelled() => {}
            _ = shutdown.cancelled() => {}
        }
        task_target.cancel();
    });
    (target, handle)
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        let capabilities = ServerCapabilities::builder().enable_tools().build();
        let info = Implementation::new("pasokon", env!("CARGO_PKG_VERSION"));
        let config = ServerConfig::new(capabilities).with_server_info(info);
        match self.mode {
            Mode::CodeMode => config.with_instructions(tools::CODE_INSTRUCTIONS),
            Mode::Direct => config.with_instructions(tools::DIRECT_INSTRUCTIONS),
        }
    }

    fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> impl std::future::Future<Output = Result<ListToolsResult, McpError>> + Send + '_ {
        let tools: Vec<Tool> = match self.mode {
            Mode::CodeMode => vec![tools::search_tool(), tools::execute_tool()],
            Mode::Direct => direct::tools(),
        };
        std::future::ready(Ok(ListToolsResult::with_all_items(tools)
            .with_ttl_ms(0)
            .with_cache_scope(CacheScope::Private)))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let name = request.name.into_owned();
        let arguments = match request.arguments {
            Some(map) => Value::Object(map),
            None => Value::Object(JsonObject::new()),
        };
        match self.mode {
            Mode::CodeMode => match name.as_str() {
                "search" => Ok(CallToolResponse::from(search::call(arguments))),
                "execute" => Ok(CallToolResponse::from(
                    execute::call(self, arguments, context).await,
                )),
                _ => Err(McpError::invalid_params("There is no such tool.", None)),
            },
            Mode::Direct => {
                let result: Result<CallToolResult, McpError> =
                    direct::call(self, &name, arguments, context).await;
                result.map(CallToolResponse::from)
            }
        }
    }
}
