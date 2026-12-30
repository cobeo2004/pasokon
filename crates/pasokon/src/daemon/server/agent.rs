//! Agent-facing routes, which start with only `GET info` in this slice.

use axum::Json;
use serde::Serialize;

#[derive(Serialize)]
pub(crate) struct Info {
    version: &'static str,
    protocol: u32,
}

pub(crate) async fn info() -> Json<Info> {
    Json(Info {
        version: env!("CARGO_PKG_VERSION"),
        protocol: 1,
    })
}
