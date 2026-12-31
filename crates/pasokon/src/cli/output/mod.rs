//! What the CLI prints and which exit codes it uses.

mod exec;
mod file;
mod print;

pub use exec::{exec_exit_code, exec_notices, exec_streams};
pub use file::{
    check_out_dir, fs_read_bytes, save_picture, screenshot_json, screenshot_line, screenshot_save,
};
pub use print::{
    error_json, error_text, human_json, json_line, stderr_bytes, stderr_line, stdout_bytes,
    usage_error,
};
