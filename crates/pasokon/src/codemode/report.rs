//! Report, script error, picture types and script exception classification.

use std::sync::Arc;

use rquickjs::{Ctx, Value};
use serde::Serialize;
use serde::ser::{SerializeMap, Serializer};
use serde_json::Value as JsonValue;

use super::bridge::{self, Helpers};
use super::images;
use super::json;
use super::limits::TEXT_BYTES;
use super::session::Session;
use super::stop::Reason;
use super::text::{self, Logs, ScriptValue};

#[derive(serde::Serialize)]
pub struct ScriptError {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
}

impl ScriptError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            line: None,
        }
    }
}
impl std::fmt::Debug for ScriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScriptError")
            .field("code", &self.code)
            .field("line", &self.line)
            .finish()
    }
}

#[derive(Clone)]
pub struct Image {
    pub width: u64,
    pub height: u64,
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

impl Serialize for Image {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("width", &self.width)?;
        map.serialize_entry("height", &self.height)?;
        map.serialize_entry("mimeType", &self.mime_type)?;
        map.end()
    }
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Image")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("mime_type", &self.mime_type)
            .finish()
    }
}

pub struct Report {
    pub ok: bool,
    pub result: Option<JsonValue>,
    pub error: Option<ScriptError>,
    pub logs: Vec<String>,
    pub calls_made: usize,
    pub images: Vec<Image>,
    pub truncated: bool,
    pub note_waiting: bool,
}

impl Report {
    pub fn success(
        result: ScriptValue,
        logs: &Logs,
        calls_made: usize,
        images: Vec<Image>,
    ) -> Self {
        let capped = text::cap(Some(result), logs);
        Self {
            ok: true,
            result: capped.result,
            error: None,
            logs: capped.logs,
            calls_made,
            images,
            truncated: capped.truncated,
            note_waiting: false,
        }
    }

    pub fn failure(error: ScriptError, logs: &Logs, calls_made: usize, images: Vec<Image>) -> Self {
        let capped = text::cap(None, logs);
        Self {
            ok: false,
            result: None,
            error: Some(error),
            logs: capped.logs,
            calls_made,
            images,
            truncated: capped.truncated,
            note_waiting: false,
        }
    }

    pub fn fixed(code: &str, message: &str) -> Self {
        Self {
            ok: false,
            result: None,
            error: Some(ScriptError::new(code, message)),
            logs: Vec::new(),
            calls_made: 0,
            images: Vec::new(),
            truncated: false,
            note_waiting: false,
        }
    }

    pub fn with_note_waiting(mut self, note_waiting: bool) -> Self {
        self.note_waiting = note_waiting;
        self
    }
}

impl Serialize for Report {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("ok", &self.ok)?;
        if self.ok {
            match &self.result {
                Some(value) => map.serialize_entry("result", value)?,
                None => map.serialize_entry("result", &JsonValue::Null)?,
            }
        } else if let Some(error) = &self.error {
            map.serialize_entry("error", error)?;
        }
        map.serialize_entry("logs", &self.logs)?;
        map.serialize_entry("callsMade", &self.calls_made)?;
        map.serialize_entry("images", &self.images)?;
        if self.note_waiting {
            map.serialize_entry("noteWaiting", &true)?;
        }
        if self.truncated {
            map.serialize_entry("truncated", &true)?;
        }
        map.end()
    }
}

impl std::fmt::Debug for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let code = self.error.as_ref().map(|error| error.code.as_str());
        f.debug_struct("Report")
            .field("ok", &self.ok)
            .field("code", &code)
            .field("calls_made", &self.calls_made)
            .field("image_count", &self.images.len())
            .field("truncated", &self.truncated)
            .finish()
    }
}

pub enum Ending {
    Stopped,
    Finished(Result<ScriptValue, ScriptError>),
}

pub fn finish_report(session: &Arc<Session>, ending: Ending) -> Report {
    let logs = session.logs();
    let calls = session.calls_made();
    let report = match ending {
        Ending::Stopped => {
            let reason = match session.stop().reason() {
                Some(reason) => reason,
                None => Reason::cancelled(),
            };
            Report::failure(
                ScriptError::new(reason.code, reason.message),
                &logs,
                calls,
                session.report_images(),
            )
        }
        Ending::Finished(Ok(result)) => {
            if let ScriptValue::Json(shot) = &result
                && images::is_screenshot_answer(shot)
            {
                match images::attach(session, shot) {
                    Ok(number) => Report::success(
                        ScriptValue::Json(serde_json::json!({"attachedImage": number})),
                        &logs,
                        calls,
                        session.report_images(),
                    ),
                    Err(issued) => Report::failure(
                        ScriptError::new(issued.code, issued.message),
                        &logs,
                        calls,
                        session.report_images(),
                    ),
                }
            } else {
                Report::success(result, &logs, calls, session.report_images())
            }
        }
        Ending::Finished(Err(error)) => {
            Report::failure(error, &logs, calls, session.report_images())
        }
    };
    report.with_note_waiting(session.note_waiting())
}

pub fn panic_report(session: &Session) -> Report {
    Report::failure(
        ScriptError::new("backend_failed", "The script could not be run."),
        &session.logs(),
        session.calls_made(),
        session.report_images(),
    )
    .with_note_waiting(session.note_waiting())
}

pub fn finish_value<'js>(
    ctx: &Ctx<'js>,
    session: &Session,
    helpers: &Helpers<'js>,
    value: Value<'js>,
) -> Result<ScriptValue, ScriptError> {
    let text = match helpers.encode_result.call::<_, String>((value,)) {
        Ok(text) => text,
        Err(error) => {
            if error.is_exception() {
                let thrown = ctx.catch();
                return Err(bridge::classify(
                    ctx,
                    session,
                    &helpers.error_id,
                    thrown,
                    false,
                ));
            }
            return Err(bridge::rquick_error(ctx, error));
        }
    };
    let text = json::well_formed(&text);
    if text.len() > TEXT_BYTES && json::too_many_values(&text) {
        return Ok(ScriptValue::Long(text.into_owned()));
    }
    serde_json::from_str::<JsonValue>(&text)
        .map(ScriptValue::Json)
        .map_err(|_| ScriptError::new("script_error", "The result could not be written as JSON."))
}
