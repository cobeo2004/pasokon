//! The ordered doctor checks and their result shape.

use serde::Serialize;

use super::{docker, path, scripts, service};

/// The status word of one doctor check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// The check passed.
    Ok,
    /// The check failed.
    Failed,
    /// Something optional is not installed.
    OptionalMissing,
    /// A check that waits on another one.
    Skipped,
}

/// One check in the doctor report.
#[derive(Debug, Clone, Serialize)]
pub struct Check {
    /// Stable check name.
    pub id: &'static str,
    /// Human title.
    pub title: &'static str,
    /// Result word.
    pub status: Status,
    /// One plain sentence, empty when ok.
    pub detail: String,
    /// A safe command to run, if any.
    pub command: Option<String>,
}

impl Check {
    pub(super) fn ok(id: &'static str, title: &'static str) -> Self {
        Self::new(id, title, Status::Ok, String::new(), None)
    }

    pub(super) fn new(
        id: &'static str,
        title: &'static str,
        status: Status,
        detail: impl Into<String>,
        command: Option<String>,
    ) -> Self {
        Self {
            id,
            title,
            status,
            detail: detail.into(),
            command,
        }
    }

    pub(super) fn make(
        id: &'static str,
        title: &'static str,
        status: Status,
        detail: impl Into<String>,
    ) -> Self {
        Self::new(id, title, status, detail, None)
    }

    pub(super) fn failed(id: &'static str, title: &'static str, detail: impl Into<String>) -> Self {
        Self::make(id, title, Status::Failed, detail)
    }

    pub(super) fn skipped(
        id: &'static str,
        title: &'static str,
        detail: impl Into<String>,
    ) -> Self {
        Self::make(id, title, Status::Skipped, detail)
    }

    pub(super) fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }
}

/// The whole JSON answer of `pasokon doctor`.
#[derive(Debug, Serialize)]
pub struct Report {
    /// True when nothing failed.
    pub ok: bool,
    /// The checks in order.
    pub checks: Vec<Check>,
}

impl Report {
    fn from_checks(checks: Vec<Check>) -> Self {
        let ok = !checks.iter().any(|check| check.status == Status::Failed);
        Self { ok, checks }
    }
}

pub(super) async fn check_all() -> Report {
    let (path, service, docker_checks, scripts) = tokio::join!(
        async { path::check() },
        service::check(),
        docker::checks(),
        scripts::check()
    );
    let mut checks = Vec::with_capacity(7);
    checks.push(
        Check::ok("program", "pasokon program")
            .with_detail(format!("Version {}.", env!("CARGO_PKG_VERSION"))),
    );
    checks.push(path);
    checks.push(service);
    checks.extend(docker_checks);
    checks.push(scripts);
    Report::from_checks(checks)
}
