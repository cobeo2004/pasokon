#![allow(dead_code)]
use serde_json::{Value, json};

use crate::http;

pub fn agent(id: &str, label: &str) -> Value {
    json!({"id": id, "label": label})
}

pub fn error_body(code: &str, message: &str) -> Value {
    json!({"error": {"code": code, "message": message}})
}

pub fn assert_json(response: &http::Response, status: u16, expected: &Value) {
    assert_eq!(response.status, status, "body: {}", response.text());
    assert_eq!(&response.json(), expected, "body: {}", response.text());
}
