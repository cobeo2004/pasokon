//! The four look tools.

use crate::catalog::{Category, ToolInfo};

use super::tool::Tool;
use crate::daemon::desktop::look::{screen, tree};

const WINDOW_TYPE: &str = "type Window = { windowId: string; title: string; app: string; pid: number; x: number; y: number; width: number; height: number; focused: boolean; state: string }";

pub(super) static TOOLS: &[Tool] = &[
    Tool {
        info: ToolInfo {
            name: "get_screen_size",
            category: Category::Look,
            description: "Read desktop screen width and height in pixels",
            example: "await pasokon.getScreenSize()",
            result: "{ width: number; height: number }",
            types: "",
            schema: || schemars::schema_for!(screen::GetScreenSizeArgs),
        },
        run: |call, space, args| Box::pin(screen::get_screen_size(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "screenshot",
            category: Category::Look,
            description: "Take a picture of the desktop screen as a JPEG image",
            example: "await pasokon.screenshot()",
            result: "{ image: string; mimeType: 'image/jpeg'; width: number; height: number }",
            types: "",
            schema: || schemars::schema_for!(screen::ScreenshotArgs),
        },
        run: |call, space, args| Box::pin(screen::screenshot(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "get_desktop_state",
            category: Category::Look,
            description: "Read the screen size, cursor position and windows of the desktop",
            example: "await pasokon.getDesktopState()",
            result: "{ screen: { width: number; height: number }; cursor: { x: number; y: number }; windows: Window[] }",
            types: WINDOW_TYPE,
            schema: || schemars::schema_for!(screen::GetDesktopStateArgs),
        },
        run: |call, space, args| Box::pin(screen::get_desktop_state(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "get_accessibility_tree",
            category: Category::Look,
            description: "Read the accessibility tree of one desktop window",
            example: "await pasokon.getAccessibilityTree({ windowId: '1:w1' })",
            result: "{ tree: string; elementCount: number; truncated: boolean }",
            types: "",
            schema: || schemars::schema_for!(tree::GetAccessibilityTreeArgs),
        },
        run: |call, space, args| Box::pin(tree::get_accessibility_tree(call, space, args)),
    },
];
