//! Checking and keeping the pictures a script attaches.

use base64::Engine as _;
use std::sync::Arc;

use rquickjs::{Ctx, Function};
use serde_json::Value;

use super::bridge;
use super::issued::Issued;
use super::json;
use super::limits::MAX_IMAGE_BYTES;
use super::report::Image;
use super::session::Session;

const INVALID: &str = "The image is not valid.";
const LIMIT: &str = "A script can attach at most 4 pictures.";

struct Shot {
    width: u64,
    height: u64,
    bytes: Vec<u8>,
}

/// True when the value is exactly a screenshot answer.
pub fn is_screenshot_answer(value: &Value) -> bool {
    parse_shape(value).is_some()
}

/// Checks and keeps one screenshot answer.
pub fn attach(session: &Session, value: &Value) -> Result<u64, Issued> {
    let shot = match decode(value) {
        Ok(shot) => shot,
        Err(()) => {
            return Err(session.issue("invalid_input", INVALID, Some("attachImage")));
        }
    };
    let image = Image {
        width: shot.width,
        height: shot.height,
        mime_type: "image/jpeg".to_string(),
        bytes: shot.bytes,
    };
    match session.add_image(image) {
        Ok(number) => Ok(number),
        Err(()) => Err(session.issue("image_limit_exceeded", LIMIT, Some("attachImage"))),
    }
}

fn decode(value: &Value) -> Result<Shot, ()> {
    let (width, height, encoded) = parse_shape(value).ok_or(())?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded.as_bytes())
        .map_err(|_| ())?;
    if bytes.len() > MAX_IMAGE_BYTES || !bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Err(());
    }
    Ok(Shot {
        width,
        height,
        bytes,
    })
}

fn parse_shape(value: &Value) -> Option<(u64, u64, &str)> {
    let object = value.as_object()?;
    if object.len() != 4 {
        return None;
    }
    let encoded = object.get("image")?.as_str()?;
    let mime = object.get("mimeType")?.as_str()?;
    if mime != "image/jpeg" {
        return None;
    }
    let width = object.get("width")?.as_u64()?;
    let height = object.get("height")?.as_u64()?;
    Some((width, height, encoded))
}

/// Builds the native `attach` function that keeps one picture.
pub fn attach_function<'js>(
    ctx: Ctx<'js>,
    session: Arc<Session>,
) -> rquickjs::Result<Function<'js>> {
    Function::new(
        ctx.clone(),
        move |ctx: Ctx<'js>, shot: String| -> rquickjs::Result<u32> {
            if json::too_many_values(&shot) {
                let issued = session.issue("invalid_input", INVALID, Some("attachImage"));
                return Err(bridge::throw_marker(&ctx, &issued));
            }
            let parsed: Value = match serde_json::from_str(&shot) {
                Ok(value) => value,
                Err(_) => {
                    let issued = session.issue(
                        "invalid_input",
                        "The arguments could not be written as JSON.",
                        Some("attachImage"),
                    );
                    return Err(bridge::throw_marker(&ctx, &issued));
                }
            };
            match attach(&session, &parsed) {
                Ok(number) => Ok(number as u32),
                Err(issued) => Err(bridge::throw_marker(&ctx, &issued)),
            }
        },
    )
}
