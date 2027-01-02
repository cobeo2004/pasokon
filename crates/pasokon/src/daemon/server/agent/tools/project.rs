//! The project sync tool.

use crate::catalog::{Category, ToolInfo};

use super::tool::Tool;
use crate::daemon::desktop::project;

pub(super) static TOOLS: &[Tool] = &[Tool {
    info: ToolInfo {
        name: "project_sync",
        category: Category::Project,
        description: "Copy the workspace's project into /workspace on the desktop; secret files are left out",
        example: "await pasokon.projectSync({})",
        result: "{ path: string; files: number; bytes: number; changed: number; removed: number; skippedSecrets: string[]; skippedLinks: number }",
        types: "",
        schema: || schemars::schema_for!(project::SyncArgs),
    },
    run: |call, space, args| Box::pin(project::project_sync(call, space, args)),
}];
