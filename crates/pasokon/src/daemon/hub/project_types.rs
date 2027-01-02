//! Project state types held by the hub and shown in the snapshot.

use std::fmt;
use std::time::Instant;

use tokio_util::sync::CancellationToken;

/// The sentence for a computer with no known workspace.
pub(crate) const NO_WORKSPACE_MESSAGE: &str =
    "This computer has no workspace yet. Ask the person to press Sync in Pasokon.";

/// What the service knows about a project's `.pasokon.json`.
#[derive(Clone, PartialEq, Eq)]
pub enum ManifestView {
    /// The workspace has no `.pasokon.json`.
    None,
    /// The file does not follow its rules; details are plain sentences.
    Invalid(Vec<String>),
    /// A valid manifest with its preview port and whether it has a start command.
    Ok {
        /// The preview port, if any.
        preview_port: Option<u32>,
        /// Whether the manifest has a start command.
        start: bool,
    },
}

impl fmt::Debug for ManifestView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => f.write_str("None"),
            Self::Invalid(_) => f.write_str("Invalid([private])"),
            Self::Ok {
                preview_port,
                start,
            } => f
                .debug_struct("Ok")
                .field("preview_port", preview_port)
                .field("start", start)
                .finish(),
        }
    }
}

/// One step of a project job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobStep {
    /// Reading the project, until packing starts.
    Checking,
    /// Sending packed parts; done and total count files.
    Copying,
    /// Running the setup commands.
    Setup,
    /// Starting the server and waiting for ready.
    Starting,
}

/// Who started or cancelled a job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobBy {
    /// A person through an operator route.
    Person,
    /// An agent through a tool.
    Agent,
}

/// The job running on one computer now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobView {
    /// Its current step.
    pub step: JobStep,
    /// Who started it.
    pub by: JobBy,
    /// When it started, in milliseconds since 1970.
    pub started_at: u64,
    /// Files done while copying.
    pub done: Option<u64>,
    /// Files to send while copying.
    pub total: Option<u64>,
}

/// The dev server as last seen.
#[derive(Clone, PartialEq, Eq)]
pub struct ServerView {
    /// Whether it is running.
    pub running: bool,
    /// Its ready address, if any.
    pub url: Option<String>,
}

impl fmt::Debug for ServerView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServerView")
            .field("running", &self.running)
            .field("url", &"[private]")
            .finish()
    }
}

/// The last failed project run.
#[derive(Clone, PartialEq, Eq)]
pub struct FailureView {
    /// The failure code text.
    pub code: &'static str,
    /// One plain sentence.
    pub message: String,
    /// Plain details such as manifest validation sentences.
    pub details: Vec<String>,
}

impl fmt::Debug for FailureView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FailureView")
            .field("code", &self.code)
            .field("message", &self.message)
            .field("details", &"[private]")
            .finish()
    }
}

/// The kept lines of the last failed setup or server run.
#[derive(Clone, PartialEq, Eq)]
pub struct OutputView {
    /// Output lines.
    pub lines: Vec<String>,
    /// Whether output was cut.
    pub truncated: bool,
}

impl fmt::Debug for OutputView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OutputView")
            .field("lines", &"[private]")
            .field("truncated", &self.truncated)
            .finish()
    }
}

/// Live project state for one computer; never saved.
#[derive(Default)]
pub(crate) struct ProjectLive {
    pub(crate) manifest: Option<ManifestView>,
    pub(crate) ready_url: Option<String>,
    pub(crate) job: Option<JobView>,
    pub(crate) cancel: Option<CancellationToken>,
    pub(crate) cancelled_by: Option<JobBy>,
    pub(crate) server: Option<ServerView>,
    pub(crate) failure: Option<FailureView>,
    pub(crate) output: Option<OutputView>,
    pub(crate) last_progress_bump: Option<Instant>,
    pub(crate) job_serial: u64,
    /// Raised by a stop or restart, so an older look at the server is dropped.
    pub(crate) server_serial: u64,
    /// A commit runs in its own task; closing waits for it.
    pub(crate) committing: bool,
}

impl fmt::Debug for ProjectLive {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProjectLive")
            .field("manifest", &self.manifest)
            .field("ready_url", &"[private]")
            .field("job", &self.job)
            .field("cancel", &self.cancel)
            .field("cancelled_by", &self.cancelled_by)
            .field("server", &self.server)
            .field("failure", &self.failure)
            .field("output", &self.output)
            .finish()
    }
}
