//! Arguments for the browser commands.

use clap::Args;

/// Open a page in the browser.
#[derive(Args)]
pub struct BrowserOpenArgs {
    /// The page address.
    pub url: String,
    /// Open the page in a new tab.
    #[arg(long)]
    pub new_tab: bool,
}

/// Show the browser tabs and the current page.
#[derive(Args)]
pub struct BrowserStateArgs {
    /// The tab id to read instead of the first tab.
    #[arg(long, value_name = "ID")]
    pub tab: Option<String>,
}

/// Click a page control or point.
#[derive(Args)]
pub struct BrowserClickArgs {
    /// The x coordinate.
    #[arg(allow_hyphen_values = true)]
    pub x: Option<f64>,
    /// The y coordinate.
    #[arg(allow_hyphen_values = true)]
    pub y: Option<f64>,
    /// A CSS selector to click.
    #[arg(long, value_name = "CSS")]
    pub selector: Option<String>,
    /// The tab id to click in.
    #[arg(long, value_name = "ID")]
    pub tab: Option<String>,
    /// left, right or middle.
    #[arg(long, value_name = "BUTTON")]
    pub button: Option<String>,
    /// How many clicks.
    #[arg(long, value_name = "N", allow_hyphen_values = true)]
    pub count: Option<u32>,
}

/// Type into a page field.
#[derive(Args)]
pub struct BrowserTypeArgs {
    /// The text to type, or - to read it from stdin.
    #[arg(allow_hyphen_values = true)]
    pub text: String,
    /// A CSS selector for the field.
    #[arg(long, value_name = "CSS")]
    pub selector: Option<String>,
    /// The tab id to type in.
    #[arg(long, value_name = "ID")]
    pub tab: Option<String>,
    /// Clear the field first.
    #[arg(long)]
    pub clear: bool,
    /// Submit the form after typing.
    #[arg(long)]
    pub submit: bool,
}

/// Run a script in a page.
#[derive(Args)]
pub struct BrowserEvalArgs {
    /// The script to run, or - to read it from stdin.
    #[arg(allow_hyphen_values = true)]
    pub script: String,
    /// The tab id to run in.
    #[arg(long, value_name = "ID")]
    pub tab: Option<String>,
}
