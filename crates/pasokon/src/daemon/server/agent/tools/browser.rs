//! The five browser tools.

use crate::catalog::{Category, ToolInfo};

use super::tool::Tool;
use crate::daemon::desktop::browser;

pub(super) static TOOLS: &[Tool] = &[
    Tool {
        info: ToolInfo {
            name: "browser_open",
            category: Category::Browser,
            description: "Open a page in the desktop browser",
            example: "await pasokon.browserOpen({ url: 'https://example.com' })",
            result: "{ tabId: string; url: string; title: string; loading: boolean }",
            types: "",
            schema: || schemars::schema_for!(browser::OpenArgs),
        },
        run: |call, space, args| Box::pin(browser::browser_open(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "browser_state",
            category: Category::Browser,
            description: "Read the browser tabs and the current page controls and text",
            example: "await pasokon.browserState()",
            result: "{ tabs: { tabId: string; title: string; url: string }[]; page: { tabId: string; url: string; title: string; loading: boolean; text: string; elements: { selector: string; role: string; name: string; value: string | null; x: number; y: number; width: number; height: number }[]; truncated: boolean } | null }",
            types: "",
            schema: || schemars::schema_for!(browser::StateArgs),
        },
        run: |call, space, args| Box::pin(browser::browser_state(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "browser_click",
            category: Category::Browser,
            description: "Click a page control or point: give a selector, or x and y, not both",
            example: "await pasokon.browserClick({ selector: '#go' })",
            result: "{ x: number; y: number }",
            types: "",
            schema: || schemars::schema_for!(browser::ClickArgs),
        },
        run: |call, space, args| Box::pin(browser::browser_click(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "browser_type",
            category: Category::Browser,
            description: "Type into a page field, optionally clearing or submitting it",
            example: "await pasokon.browserType({ text: 'hello' })",
            result: "{}",
            types: "",
            schema: || schemars::schema_for!(browser::TypeArgs),
        },
        run: |call, space, args| Box::pin(browser::browser_type(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "browser_eval",
            category: Category::Browser,
            description: "Run a script in the page and return its value or error",
            example: "await pasokon.browserEval({ script: 'document.title' })",
            result: "{ value: unknown } | { error: string }",
            types: "",
            schema: || schemars::schema_for!(browser::EvalArgs),
        },
        run: |call, space, args| Box::pin(browser::browser_eval(call, space, args)),
    },
];
