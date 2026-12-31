//! Every fixed limit of one script run.

/// QuickJS heap limit in bytes.
pub const HEAP_BYTES: usize = 32 * 1024 * 1024;
/// QuickJS stack limit in bytes.
pub const STACK_BYTES: usize = 512 * 1024;
/// Largest script source in bytes.
pub const SCRIPT_BYTES: usize = 64 * 1024;
/// Largest tool argument JSON text in bytes.
pub const ARGUMENT_BYTES: usize = 6 * 1024 * 1024 + 256 * 1024;
/// Most JSON values in one argument, or in a result or picture we parse.
pub const MAX_JSON_VALUES: usize = 5_000;
/// Largest result JSON and log text together in bytes.
pub const TEXT_BYTES: usize = 64 * 1024;
/// Log text guaranteed its own room out of [`TEXT_BYTES`].
pub const LOGS_GUARANTEE: usize = 16 * 1024;
/// Most tool calls one script may make.
pub const MAX_CALLS: usize = 50;
/// Most tool calls running at once.
pub const MAX_CONCURRENT: usize = 4;
/// Most attached pictures one script may keep.
pub const MAX_IMAGES: usize = 4;
/// Largest decoded picture in bytes.
pub const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
/// Default script wall time in seconds.
pub const DEFAULT_TIMEOUT_SECONDS: u64 = 60;
/// Shortest allowed script wall time in seconds.
pub const MIN_TIMEOUT_SECONDS: u64 = 1;
/// Longest allowed script wall time in seconds.
pub const MAX_TIMEOUT_SECONDS: u64 = 300;
/// Client time limit for one tool call from a script.
pub const TOOL_LIMIT_SECONDS: u64 = 330;
/// Client time limit for the first `space_info` call.
pub const SPACE_INFO_LIMIT_SECONDS: u64 = 30;
/// How often the caller looks whether the script should have ended, in milliseconds.
pub const WATCH_MS: u64 = 100;
/// How long a stopped script thread gets to end before the caller stops waiting, in milliseconds.
pub const GRACE_MS: u64 = 1000;
/// Stack size of the script thread.
pub const THREAD_STACK_BYTES: usize = 4 * 1024 * 1024;
/// Longest `script_error` message in characters.
pub const ERROR_CHARS: usize = 2000;
/// Longest `sleep` argument in milliseconds.
pub const MAX_SLEEP_MS: f64 = 300_000.0;
