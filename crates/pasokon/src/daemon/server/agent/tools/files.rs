//! The five desktop file tools.

use crate::catalog::{Category, ToolInfo};

use super::tool::Tool;
use crate::daemon::desktop::files;

pub(super) static TOOLS: &[Tool] = &[
    Tool {
        info: ToolInfo {
            name: "fs_read",
            category: Category::Files,
            description: "Read a desktop file and return its content",
            example: "await pasokon.fsRead({ path: '/home/cua/notes.txt' })",
            result: "{ content: string; encoding: 'utf8' | 'base64'; size: number }",
            types: "",
            schema: || schemars::schema_for!(files::ReadArgs),
        },
        run: |call, space, args| Box::pin(files::fs_read(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "fs_write",
            category: Category::Files,
            description: "Write a file on the desktop, replacing it",
            example: "await pasokon.fsWrite({ path: '/home/cua/notes.txt', content: 'hello' })",
            result: "{ size: number }",
            types: "",
            schema: || schemars::schema_for!(files::WriteArgs),
        },
        run: |call, space, args| Box::pin(files::fs_write(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "fs_copy_in",
            category: Category::Files,
            description: "Copy a file from this Mac into the desktop",
            example: "await pasokon.fsCopyIn({ from: 'notes.txt', to: '/home/cua/notes.txt' })",
            result: "{ size: number }",
            types: "",
            schema: || schemars::schema_for!(files::CopyInArgs),
        },
        run: |call, space, args| Box::pin(files::fs_copy_in(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "fs_copy_out",
            category: Category::Files,
            description: "Copy a file from the desktop to this Mac",
            example: "await pasokon.fsCopyOut({ from: '/home/cua/out.txt', to: 'out.txt' })",
            result: "{ size: number }",
            types: "",
            schema: || schemars::schema_for!(files::CopyOutArgs),
        },
        run: |call, space, args| Box::pin(files::fs_copy_out(call, space, args)),
    },
    Tool {
        info: ToolInfo {
            name: "fs_list",
            category: Category::Files,
            description: "List one level of a desktop folder",
            example: "await pasokon.fsList({ path: '/home/cua' })",
            result: "{ entries: { name: string; type: 'file' | 'folder' | 'link' | 'other'; size: number; modifiedAt: number | null }[]; truncated: boolean }",
            types: "",
            schema: || schemars::schema_for!(files::ListArgs),
        },
        run: |call, space, args| Box::pin(files::fs_list(call, space, args)),
    },
];
