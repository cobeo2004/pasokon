//! The six mouse and keyboard input tools.

use crate::catalog::{Category, ToolInfo};

use super::tool::Tool;
use crate::daemon::desktop::input::{keyboard, pointer};

pub(super) static TOOLS: &[Tool] = &[
    Tool {
        info: ToolInfo {
            name: "click",
            category: Category::Input,
            description: "Click at a point on the desktop",
            example: "await pasokon.click({ x: 400, y: 300 })",
            result: "{}",
            types: "",
            schema: || schemars::schema_for!(pointer::ClickArgs),
        },
        run: |call, space, args| Box::pin(pointer::click(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "move_mouse",
            category: Category::Input,
            description: "Move the pointer to a point on the desktop",
            example: "await pasokon.moveMouse({ x: 400, y: 300 })",
            result: "{}",
            types: "",
            schema: || schemars::schema_for!(pointer::MoveMouseArgs),
        },
        run: |call, space, args| Box::pin(pointer::move_mouse(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "drag",
            category: Category::Input,
            description: "Drag from one point to another on the desktop",
            example: "await pasokon.drag({ fromX: 100, fromY: 100, toX: 400, toY: 300 })",
            result: "{}",
            types: "",
            schema: || schemars::schema_for!(pointer::DragArgs),
        },
        run: |call, space, args| Box::pin(pointer::drag(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "scroll",
            category: Category::Input,
            description: "Scroll at a point on the desktop",
            example: "await pasokon.scroll({ x: 400, y: 300, dx: 0, dy: -3 })",
            result: "{}",
            types: "",
            schema: || schemars::schema_for!(pointer::ScrollArgs),
        },
        run: |call, space, args| Box::pin(pointer::scroll(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "type_text",
            category: Category::Input,
            description: "Type text on the desktop",
            example: "await pasokon.typeText({ text: 'hello' })",
            result: "{}",
            types: "",
            schema: || schemars::schema_for!(keyboard::TypeTextArgs),
        },
        run: |call, space, args| Box::pin(keyboard::type_text(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "press_key",
            category: Category::Input,
            description: "Press a key on the desktop",
            example: "await pasokon.pressKey({ key: 'Enter' })",
            result: "{}",
            types: "",
            schema: || schemars::schema_for!(keyboard::PressKeyArgs),
        },
        run: |call, space, args| Box::pin(keyboard::press_key(call, space, args)),
    },
];
