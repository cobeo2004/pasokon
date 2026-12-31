//! The shell command tool.

use crate::catalog::{Category, ToolInfo};

use super::tool::Tool;
use crate::daemon::desktop::command;

pub(super) static TOOLS: &[Tool] = &[Tool {
    info: ToolInfo {
        name: "exec",
        category: Category::Command,
        description: "Run a shell command on the desktop and return its output",
        example: "await pasokon.exec({ command: 'ls -la' })",
        result: "{ exitCode: number | null; signal: string | null; timedOut: boolean; stdout: string; stderr: string; truncated: boolean; droppedBytes: number }",
        types: "",
        schema: || schemars::schema_for!(command::ExecArgs),
    },
    run: |call, space, args| Box::pin(command::exec(call, space, args)),
}];
