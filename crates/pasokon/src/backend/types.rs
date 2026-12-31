//! Types shared by every Space backend.

use std::sync::Arc;

use pasokon_core::{LiveSpace, Runtime, SpaceId};

/// A Space as a backend found it, with the memory Docker assigned to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpaceRuntime {
    /// The live runtime details.
    pub runtime: Runtime,
    /// Memory assigned to the Space, in MB.
    pub memory_mb: u64,
}

/// The last lines of a Space's own console.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpaceLogs {
    /// The lines, oldest first.
    pub lines: Vec<String>,
    /// Whether earlier lines or the start of a line were left out.
    pub truncated: bool,
}

/// A request to create a new Space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CreateRequest {
    /// The id of the Space to create.
    pub id: SpaceId,
    /// Memory to assign, in MB.
    pub memory_mb: u64,
}

/// The stages of creating a Space, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreatePhase {
    /// Preparing the image and runtime.
    Preparing,
    /// Pulling the desktop image.
    Pulling,
    /// Creating the container.
    Creating,
    /// Booting the desktop.
    Booting,
    /// Waiting for desktop services.
    WaitingForServices,
    /// Connecting to the desktop service.
    Connecting,
    /// The desktop is ready.
    Ready,
}

impl CreatePhase {
    /// Maps a Cua phase name to a create phase, ignoring unknown names.
    pub fn from_cua(phase: &str) -> Option<Self> {
        match phase {
            "preparing" => Some(Self::Preparing),
            "pulling" => Some(Self::Pulling),
            "creating" => Some(Self::Creating),
            "booting" => Some(Self::Booting),
            "waiting_for_services" => Some(Self::WaitingForServices),
            "connecting" => Some(Self::Connecting),
            "ready" => Some(Self::Ready),
            _ => None,
        }
    }
}

/// How far a create has got, with an optional fraction clamped to 0.0..=1.0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CreateProgress {
    /// The current create phase.
    pub phase: CreatePhase,
    /// Progress within the phase, clamped to 0.0..=1.0; NaN becomes `None`.
    pub fraction: Option<f64>,
}

impl CreateProgress {
    /// Builds progress, clamping the fraction and turning NaN into `None`.
    pub fn new(phase: CreatePhase, fraction: Option<f64>) -> Self {
        let fraction = match fraction {
            Some(value) if value.is_nan() => None,
            Some(value) => Some(value.clamp(0.0, 1.0)),
            None => None,
        };
        Self { phase, fraction }
    }

    /// Maps a Cua progress report, ignoring unknown phase names.
    pub fn from_cua(phase: &str, fraction: Option<f64>) -> Option<Self> {
        CreatePhase::from_cua(phase).map(|mapped| Self::new(mapped, fraction))
    }
}

/// A sink that receives create progress on the thread Cua reports it.
pub type ProgressSink = Arc<dyn Fn(CreateProgress) + Send + Sync>;

/// Returns the live Spaces from found runtimes, skipping names that are not pasokon Spaces.
pub fn live_spaces(found: &[SpaceRuntime]) -> Vec<LiveSpace> {
    found
        .iter()
        .filter_map(|space| {
            let id = SpaceId::from_container_name(&space.runtime.name)?;
            Some(LiveSpace {
                id,
                power: space.runtime.power,
                memory_mb: space.memory_mb,
            })
        })
        .collect()
}
