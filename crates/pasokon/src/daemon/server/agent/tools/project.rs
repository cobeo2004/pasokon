//! The project sync, setup, start, status and stop tools.

use crate::catalog::{Category, ToolInfo};
use crate::daemon::desktop::project;

use super::tool::Tool;

const ANSWER: &str = "{ ok: boolean; failed: 'setup' | 'server' | null; sync: { path: string; files: number; bytes: number; changed: number; removed: number; skippedSecrets: string[]; skippedLinks: number } | null; commands: { index: number; exitCode: number | null; signal: string | null; timedOut: boolean; seconds: number }[]; server: { state: 'running' | 'exited'; url: string | null; exitCode: number | null } | null; output: string | null; truncated: boolean; missingCredentials: string[] }";

pub(super) static TOOLS: &[Tool] = &[
    Tool {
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
    },
    Tool {
        info: ToolInfo {
            name: "project_setup",
            category: Category::Project,
            description: "Copy the project, run its own setup commands from .pasokon.json inside the desktop and start its server",
            example: "await pasokon.projectSetup({})",
            result: ANSWER,
            types: "",
            schema: || schemars::schema_for!(project::SyncArgs),
        },
        run: |call, space, args| Box::pin(project::project_setup(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "project_start",
            category: Category::Project,
            description: "Start the project's server in /workspace and wait until it answers",
            example: "await pasokon.projectStart({})",
            result: ANSWER,
            types: "",
            schema: || schemars::schema_for!(project::SyncArgs),
        },
        run: |call, space, args| Box::pin(project::project_start(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "project_status",
            category: Category::Project,
            description: "Show status; hostPort is a port of the person's Mac that they opened for this computer; reach it at localhost:<port>",
            example: "await pasokon.projectStatus({})",
            result: "{ manifest: 'none' | 'ok' | 'invalid'; details: string[]; previewPort: number | null; hostPort: number | null; server: { state: 'running' | 'exited'; url: string | null; exitCode: number | null } | null; output: string; truncated: boolean }",
            types: "",
            schema: || schemars::schema_for!(project::SyncArgs),
        },
        run: |call, space, args| Box::pin(project::project_status(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "project_stop",
            category: Category::Project,
            description: "Stop the project's server",
            example: "await pasokon.projectStop({})",
            result: "{ stopped: boolean }",
            types: "",
            schema: || schemars::schema_for!(project::SyncArgs),
        },
        run: |call, space, args| Box::pin(project::project_stop(call, space, args)),
    },
];
