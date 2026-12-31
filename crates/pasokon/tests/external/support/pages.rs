//! Five tiny test-owned page files for the fake Space (not Cua's assets).

use sha2::{Digest, Sha256};

pub const NAMES: [&str; 5] = [
    "index.html",
    "index.css",
    "viewer.js",
    "audioWorklet.js",
    "captureWorklet.js",
];

const INDEX_HTML: &str = "<!doctype html><title>pasokon test viewer</title><p>ours</p>\n";
const INDEX_CSS: &str = "/* pasokon test viewer styles */\n";
const VIEWER_JS: &str = "// pasokon test viewer script\n";
const AUDIO_WORKLET_JS: &str = "// pasokon test audio worklet\n";
const CAPTURE_WORKLET_JS: &str = "// pasokon test capture worklet\n";

pub fn file(name: &str) -> Option<Vec<u8>> {
    let text = match name {
        "index.html" => INDEX_HTML,
        "index.css" => INDEX_CSS,
        "viewer.js" => VIEWER_JS,
        "audioWorklet.js" => AUDIO_WORKLET_JS,
        "captureWorklet.js" => CAPTURE_WORKLET_JS,
        _ => return None,
    };
    Some(text.as_bytes().to_vec())
}

pub fn hashes() -> [String; 5] {
    NAMES.map(|name| {
        let bytes = file(name).expect("test page file");
        hex(&Sha256::digest(&bytes))
    })
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push(HEX[(byte >> 4) as usize] as char);
        text.push(HEX[(byte & 0x0f) as usize] as char);
    }
    text
}

pub fn content_type(name: &str) -> Option<&'static str> {
    match name {
        "index.html" => Some("text/html; charset=utf-8"),
        "index.css" => Some("text/css; charset=utf-8"),
        "viewer.js" | "audioWorklet.js" | "captureWorklet.js" => {
            Some("text/javascript; charset=utf-8")
        }
        _ => None,
    }
}
