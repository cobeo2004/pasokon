//! The pasokon hub: saved state, Space operations, control, HTTP server and process.

mod atomic_file;
mod auth;
mod clock;
mod desktop;
pub(crate) mod external;
mod gate;
mod host_ports;
mod hub;
pub mod log;
pub mod process;
mod project_watch;
pub mod server;
mod store;
mod timers;

#[cfg(feature = "testing")]
pub use self::desktop::project::{
    ProjectTiming, set_route_wait_ms as set_project_route_wait_ms,
    set_test_limits as set_project_test_limits,
};
pub use clock::{Clock, SystemClock};
pub use gate::CallContext;
#[cfg(feature = "testing")]
pub use host_ports::HostPorts;
pub use hub::{
    BindingView, Hub, HubSnapshot, LeaseView, Operation, OperationHandle, SpaceStatus, SpaceView,
    TakeOutcome, TakeoverAnswer, TakeoverState,
};
pub use server::RunningServer;
pub use store::{Loaded, Store};
pub use timers::run_timers;
