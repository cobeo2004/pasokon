pub mod fact10;
pub mod fact10b;
pub mod fact2;
pub mod fact3;
pub mod fact4;
pub mod fact5;
pub mod fact6;
pub mod fact6b;
pub mod fact6c;
pub mod fact7;
pub mod fact8;
pub mod fact9;

use futures_util::future::BoxFuture;

pub(crate) fn maybe_delete<'a>(
    spaces: &'a cua_sdk::Spaces,
    id: Option<&'a str>,
) -> BoxFuture<'a, ()> {
    Box::pin(async move {
        if let Some(id) = id {
            crate::common::delete_space(spaces, id).await;
        }
        if let Err(error) = crate::common::remove_helper_if_unused() {
            eprintln!("cleanup: remove_helper_if_unused failed: {error}");
        }
    })
}
