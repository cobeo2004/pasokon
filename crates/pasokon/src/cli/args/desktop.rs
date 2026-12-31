//! Arguments for the look, manage and input commands.

use clap::Args;

/// A window id.
#[derive(Debug, Args)]
pub struct WindowIdArgs {
    /// The window id from list-windows.
    pub window_id: String,
}

/// Focus a window.
pub type FocusWindowArgs = WindowIdArgs;

/// Move and resize a window.
#[derive(Debug, Args)]
pub struct SetWindowFrameArgs {
    /// The window id from list-windows.
    pub window_id: String,
    /// The new left edge.
    #[arg(allow_hyphen_values = true)]
    pub x: f64,
    /// The new top edge.
    #[arg(allow_hyphen_values = true)]
    pub y: f64,
    /// The new width.
    #[arg(allow_hyphen_values = true)]
    pub width: f64,
    /// The new height.
    #[arg(allow_hyphen_values = true)]
    pub height: f64,
}

/// Launch an application.
#[derive(Debug, Args)]
pub struct LaunchAppArgs {
    /// The application name.
    #[arg(allow_hyphen_values = true)]
    pub name: String,
    /// Arguments passed to the application after --.
    #[arg(last = true)]
    pub args: Vec<String>,
}

/// Take a screenshot.
#[derive(Debug, Args)]
pub struct ScreenshotArgs {
    /// Where to write the image.
    #[arg(long, value_name = "FILE")]
    pub output: Option<String>,
}

/// Click at a point.
#[derive(Debug, Args)]
pub struct ClickArgs {
    /// The x coordinate.
    #[arg(allow_hyphen_values = true)]
    pub x: f64,
    /// The y coordinate.
    #[arg(allow_hyphen_values = true)]
    pub y: f64,
    /// left, right or middle.
    #[arg(long, value_name = "BUTTON")]
    pub button: Option<String>,
    /// How many clicks.
    #[arg(long, value_name = "N", allow_hyphen_values = true)]
    pub count: Option<u32>,
    /// A modifier: ctrl, alt, shift or meta.
    #[arg(long = "modifier", value_name = "MODIFIER")]
    pub modifiers: Vec<String>,
}

/// Move the pointer.
#[derive(Debug, Args)]
pub struct MoveMouseArgs {
    /// The x coordinate.
    #[arg(allow_hyphen_values = true)]
    pub x: f64,
    /// The y coordinate.
    #[arg(allow_hyphen_values = true)]
    pub y: f64,
}

/// Drag between two points.
#[derive(Debug, Args)]
pub struct DragArgs {
    /// The start x coordinate.
    #[arg(allow_hyphen_values = true)]
    pub from_x: f64,
    /// The start y coordinate.
    #[arg(allow_hyphen_values = true)]
    pub from_y: f64,
    /// The end x coordinate.
    #[arg(allow_hyphen_values = true)]
    pub to_x: f64,
    /// The end y coordinate.
    #[arg(allow_hyphen_values = true)]
    pub to_y: f64,
    /// left, right or middle.
    #[arg(long, value_name = "BUTTON")]
    pub button: Option<String>,
}

/// Scroll at a point.
#[derive(Debug, Args)]
pub struct ScrollArgs {
    /// The x coordinate.
    #[arg(allow_hyphen_values = true)]
    pub x: f64,
    /// The y coordinate.
    #[arg(allow_hyphen_values = true)]
    pub y: f64,
    /// Horizontal lines; zero when omitted.
    #[arg(long, value_name = "N", allow_hyphen_values = true)]
    pub dx: Option<f64>,
    /// Vertical lines; zero when omitted.
    #[arg(long, value_name = "N", allow_hyphen_values = true)]
    pub dy: Option<f64>,
}

/// Type text.
#[derive(Debug, Args)]
pub struct TypeTextArgs {
    /// The text to type, or - to read it from stdin.
    #[arg(allow_hyphen_values = true)]
    pub text: String,
}

/// Press a key.
#[derive(Debug, Args)]
pub struct PressKeyArgs {
    /// The key name.
    #[arg(allow_hyphen_values = true)]
    pub key: String,
    /// A modifier: ctrl, alt, shift or meta.
    #[arg(long = "modifier", value_name = "MODIFIER")]
    pub modifiers: Vec<String>,
    /// How many times to press it.
    #[arg(long, value_name = "N", allow_hyphen_values = true)]
    pub repeat: Option<u32>,
}
