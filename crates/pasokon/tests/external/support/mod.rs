//! Shared fake Space and harness for the external viewer tests.
#![allow(dead_code)]

pub mod grpc;
pub mod harness;
pub mod media;
pub mod pages;
pub mod space;

pub use harness::{
    Harness, Page, close_media_body, empty_request_body, open_media_body, page_from_location,
    request_keyframe_body, set_preferences_body,
};
pub use space::{FakeSpace, OpenMode};

pub fn assert_closed_page(response: &crate::http::Response, status: u16) {
    assert_eq!(response.status, status, "body: {}", response.text());
    assert!(
        response
            .text()
            .contains("This viewer is closed. Open it again from Orca."),
        "body: {}",
        response.text()
    );
    assert_eq!(
        response.header("content-security-policy"),
        Some("default-src 'none'; style-src 'unsafe-inline'")
    );
    assert_eq!(
        response.header("content-type"),
        Some("text/html; charset=utf-8")
    );
}
