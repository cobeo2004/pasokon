//! Building the final report and serializing the script result.

use std::sync::Arc;

use rquickjs::{Ctx, Value};
use serde_json::Value as JsonValue;

use super::bridge::{self, Helpers};
use super::images;
use super::json;
use super::limits::TEXT_BYTES;
use super::report::{Report, ScriptError};
use super::session::Session;
use super::stop::Reason;
use super::text::ScriptValue;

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
