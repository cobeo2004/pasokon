//! The agent protocol version endpoint.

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
