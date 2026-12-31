//! The four control tools.

use crate::catalog::{Category, ToolInfo};

use super::super::{spaces, takeover};
use super::tool::Tool;

pub(super) static TOOLS: &[Tool] = &[
    Tool {
        info: ToolInfo {
            name: "space_list",
            category: Category::Control,
            description: "List every Space with its workspace, status and control",
            example: "await pasokon.spaceList()",
            result: "{ spaces: { id: string; name: string; workspace: string | null; status: { kind: string }; control: string; epoch: number }[] }",
            types: "",
            schema: || schemars::schema_for!(spaces::SpaceListArgs),
        },
        run: |call, space, args| Box::pin(spaces::space_list(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "space_info",
            category: Category::Control,
            description: "Show one Space's name, workspace, status and control",
            example: "await pasokon.spaceInfo()",
            result: "{ id: string; name: string; workspace: string | null; status: { kind: string }; control: string; epoch: number }",
            types: "",
            schema: || schemars::schema_for!(spaces::SpaceInfoArgs),
        },
        run: |call, space, args| Box::pin(spaces::space_info(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "request_human_takeover",
            category: Category::Control,
            description: "Ask a person to take control and wait for them to hand back",
            example: "await pasokon.requestHumanTakeover({ reason: 'Sign in to the site' })",
            result: "{ handedBack: true; humanNote: string | null }",
            types: "",
            schema: || schemars::schema_for!(takeover::RequestHumanArgs),
        },
        run: |call, space, args| Box::pin(takeover::request_human_takeover(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "takeover_status",
            category: Category::Control,
            description: "Check whether a person has control or has handed it back",
            example: "await pasokon.takeoverStatus({ waitSeconds: 45 })",
            result: "{ state: 'waiting' | 'human_in_control' | 'agent_in_control'; next: string; epoch: number; expiresAt?: number; notes?: string[] }",
            types: "",
            schema: || schemars::schema_for!(takeover::TakeoverStatusArgs),
        },
        run: |call, space, args| Box::pin(takeover::takeover_status(call, space, args)),
    },
];
