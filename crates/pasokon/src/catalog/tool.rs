//! Plain tool metadata shared by search, the CLI and later MCP.

/// The groups tools are listed under, in table order.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Category {
    /// Control and takeover tools.
    Control,
    /// Screen and accessibility look tools.
    Look,
    /// Window and application tools.
    Apps,
    /// Mouse and keyboard input tools.
    Input,
    /// Shell command tool.
    Command,
    /// Browser tools.
    Browser,
    /// Desktop file tools.
    Files,
    /// Project sync tool.
    Project,
}

impl Category {
    /// Every category in table order.
    pub const ALL: [Self; 8] = [
        Self::Control,
        Self::Look,
        Self::Apps,
        Self::Input,
        Self::Command,
        Self::Browser,
        Self::Files,
        Self::Project,
    ];

    /// The lowercase category name used in JSON and on the CLI.
    pub fn name(self) -> &'static str {
        match self {
            Self::Control => "control",
            Self::Look => "look",
            Self::Apps => "apps",
            Self::Input => "input",
            Self::Command => "command",
            Self::Browser => "browser",
            Self::Files => "files",
            Self::Project => "project",
        }
    }

    /// Finds a category by its lowercase name.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|category| category.name() == name)
    }
}

/// Everything about one tool except how to run it.
#[derive(Clone, Copy)]
pub struct ToolInfo {
    /// The daemon tool name.
    pub name: &'static str,
    /// The tool's category.
    pub category: Category,
    /// One plain sentence without a full stop.
    pub description: &'static str,
    /// One line of JavaScript showing a call.
    pub example: &'static str,
    /// The TypeScript result type.
    pub result: &'static str,
    /// Extra TypeScript types used by the result, or empty.
    pub types: &'static str,
    /// Builds the JSON schema of the tool arguments.
    pub schema: fn() -> schemars::Schema,
}
