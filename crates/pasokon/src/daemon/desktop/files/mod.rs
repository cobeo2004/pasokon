//! Desktop file tools and host paths under the workspace folder.

mod copy_in;
mod copy_out;
mod guest_path;
mod host_dir;
#[cfg(feature = "testing")]
mod host_hook;
mod host_path;
mod list;
mod read;
mod transfer;
mod write;

pub(crate) use copy_in::fs_copy_in;
pub(crate) use copy_out::fs_copy_out;
pub(crate) use guest_path::validate as validate_guest_path;
pub(crate) use list::fs_list;
pub(crate) use read::fs_read;
pub(crate) use write::fs_write;

#[cfg(feature = "testing")]
pub(crate) use host_hook::{
    set_link_notsup as set_host_link_notsup_hook, set_read as set_host_read_hook,
    set_write as set_host_write_hook,
};
