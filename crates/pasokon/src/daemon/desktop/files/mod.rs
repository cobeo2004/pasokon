//! Desktop file tools and host paths under the workspace folder.

mod copy_in;
mod copy_out;
mod guest_path;
pub(crate) mod host_dir;
#[cfg(feature = "testing")]
mod host_hook;
pub(crate) mod host_path;
mod list;
mod read;
pub(crate) mod transfer;
mod write;

pub(crate) use copy_in::{CopyInArgs, fs_copy_in};
pub(crate) use copy_out::{CopyOutArgs, fs_copy_out};
pub(crate) use guest_path::{MAX_PATH_BYTES, validate as validate_guest_path};
pub(crate) use list::{ListArgs, fs_list};
pub(crate) use read::{ReadArgs, fs_read};
pub(crate) use write::{WriteArgs, fs_write};

#[cfg(feature = "testing")]
pub(crate) use host_hook::{
    set_link_notsup as set_host_link_notsup_hook, set_read as set_host_read_hook,
    set_write as set_host_write_hook,
};

#[cfg(feature = "testing")]
pub(crate) fn run_host_read_hook(path: &std::path::Path) {
    host_hook::on_read(path);
}
