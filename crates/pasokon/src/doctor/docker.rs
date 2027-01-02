//! Docker, memory and image checks, all inside one 20-second budget.

use std::time::Duration;

use bollard::Docker;
use pasokon_core::{Limits, RESERVE_MB};

use super::checks::{Check, Status};
use crate::backend::cua::connect_docker;
use crate::backend::cua::create::DESKTOP_IMAGE;
use crate::backend::cua::errors::{from_docker, is_not_found};

const CONNECT_LIMIT: Duration = Duration::from_secs(9);
const REST_LIMIT: Duration = Duration::from_secs(10);
const MIB: u64 = 1024 * 1024;

pub(super) async fn checks() -> Vec<Check> {
    let connected = tokio::time::timeout(CONNECT_LIMIT, connect_docker()).await;
    let docker = match connected {
        Err(_) => return docker_failed("Docker did not answer in time."),
        Ok(Err(error)) => return docker_failed(&error.message),
        Ok(Ok(docker)) => docker,
    };
    let mut checks = vec![Check::ok("docker", "Docker")];
    let memory = memory_check(&docker);
    let image = image_check(&docker);
    match tokio::time::timeout(REST_LIMIT, async { tokio::join!(memory, image) }).await {
        Ok((memory, image)) => {
            checks.push(memory);
            checks.push(image);
        }
        Err(_) => {
            checks.push(unreadable_memory());
            checks.push(Check::failed(
                "image",
                "Desktop image",
                "Docker could not complete the operation.",
            ));
        }
    }
    checks
}

fn docker_failed(detail: &str) -> Vec<Check> {
    vec![
        Check::failed("docker", "Docker", detail),
        Check::skipped("memory", "Docker memory", "Docker has to run first."),
        Check::skipped("image", "Desktop image", "Docker has to run first."),
    ]
}

async fn memory_check(docker: &Docker) -> Check {
    let info = match docker.info().await {
        Ok(info) => info,
        Err(_) => return unreadable_memory(),
    };
    let Some(bytes) = info.mem_total.and_then(|value| u64::try_from(value).ok()) else {
        return unreadable_memory();
    };
    let total_mb = bytes / MIB;
    // The same sum the start gate asks for before it starts a computer.
    let needed = Limits::default().memory_mb.saturating_add(RESERVE_MB);
    if total_mb < needed {
        Check::failed(
            "memory",
            "Docker memory",
            format!(
                "Docker has {total_mb} MB of memory. A computer needs {needed} MB. Give Docker more memory in its settings."
            ),
        )
    } else {
        Check::ok("memory", "Docker memory")
    }
}

async fn image_check(docker: &Docker) -> Check {
    match docker.inspect_image(DESKTOP_IMAGE).await {
        Ok(_) => Check::ok("image", "Desktop image"),
        Err(error) if is_not_found(&error) => Check::new(
            "image",
            "Desktop image",
            Status::OptionalMissing,
            "Not downloaded yet. The first computer downloads it, about 5 GB.",
            Some(format!("docker pull {DESKTOP_IMAGE}")),
        ),
        Err(error) => Check::failed("image", "Desktop image", from_docker(&error).message),
    }
}

fn unreadable_memory() -> Check {
    Check::failed(
        "memory",
        "Docker memory",
        "Could not read how much memory Docker has.",
    )
}
