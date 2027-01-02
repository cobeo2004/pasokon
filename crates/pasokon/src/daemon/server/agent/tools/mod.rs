//! The one daemon tool table, over eight category arrays.

mod apps;
mod browser;
mod command;
mod control;
mod files;
mod input;
mod look;
mod project;
mod tool;

use crate::catalog::ToolInfo;

pub(crate) use tool::Tool;

/// Iterates every tool in table order.
pub(crate) fn all() -> impl Iterator<Item = &'static Tool> {
    [
        control::TOOLS,
        look::TOOLS,
        apps::TOOLS,
        input::TOOLS,
        command::TOOLS,
        browser::TOOLS,
        files::TOOLS,
        project::TOOLS,
    ]
    .into_iter()
    .flat_map(|tools| tools.iter())
}

/// Finds one tool by its daemon name.
pub(crate) fn find(name: &str) -> Option<&'static Tool> {
    all().find(|tool| tool.info.name == name)
}

/// Copies the plain metadata of every tool, for the catalog.
pub(crate) fn infos() -> Vec<ToolInfo> {
    all().map(|tool| tool.info).collect()
}
