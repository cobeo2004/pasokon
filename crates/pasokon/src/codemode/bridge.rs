//! Native functions and JS exception classification at the script boundary.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context as TaskContext, Poll};

use rquickjs::{Array, Coerced, Ctx, FromJs, Function, Object, Promise, Value};

use super::calls;
use super::clock;
use super::images;
use super::issued::Issued;
use super::limits::ERROR_CHARS;
use super::report::ScriptError;
use super::session::Session;
use super::text;

const PRELUDE: &str = include_str!("prelude.js");

/// The two internal helpers the engine keeps, never globals.
pub struct Helpers<'js> {
    /// Maps an issued JS Error back to its table number.
    pub error_id: Function<'js>,
    /// Serializes the script result with the saved JSON.stringify.
    pub encode_result: Function<'js>,
}

/// Builds the frozen globals and returns the engine's private helpers.
pub fn install<'js>(
    ctx: Ctx<'js>,
    session: Arc<Session>,
    tools: Arc<Vec<(&'static str, String)>>,
) -> rquickjs::Result<Helpers<'js>> {
    let call = calls::call_function(ctx.clone(), Arc::clone(&session), tools.clone())?;
    let attach = images::attach_function(ctx.clone(), Arc::clone(&session))?;
    let log = text::log_function(ctx.clone(), Arc::clone(&session))?;
    let sleep = clock::sleep_function(ctx.clone(), Arc::clone(&session))?;
    let issue = calls::issue_function(ctx.clone(), Arc::clone(&session))?;
    let names = js_array(&ctx, &tools)?;
    let mut options = rquickjs::context::EvalOptions::default();
    options.filename = Some("prelude.js".to_string());
    let init: Function = ctx.eval_with_options(PRELUDE, options)?;
    let api: Object = init.call((call, attach, log, sleep, issue, names))?;
    let error_id: Function = api.get("errorId")?;
    let encode_result: Function = api.get("encodeResult")?;
    Ok(Helpers {
        error_id,
        encode_result,
    })
}

fn js_array<'js>(ctx: &Ctx<'js>, tools: &[(&'static str, String)]) -> rquickjs::Result<Array<'js>> {
    let array = Array::new(ctx.clone())?;
    for (index, (tool, camel)) in tools.iter().enumerate() {
        let pair = Array::new(ctx.clone())?;
        pair.set(0, *tool)?;
        pair.set(1, camel.as_str())?;
        array.set(index, pair)?;
    }
    Ok(array)
}

pub(crate) fn rejected<'js>(ctx: Ctx<'js>, issued: &Issued) -> rquickjs::Result<Value<'js>> {
    let (promise, _resolve, reject) = ctx.promise()?;
    reject_marker(&ctx, &reject, issued);
    Ok(promise.into_value())
}

pub(crate) fn reject_marker<'js>(ctx: &Ctx<'js>, reject: &Function<'js>, issued: &Issued) {
    if let Ok(text) = rquickjs::String::from_str(ctx.clone(), &issued.marker()) {
        let _ = reject.call::<_, ()>((text.into_value(),));
    }
}

pub(crate) fn throw_marker<'js>(ctx: &Ctx<'js>, issued: &Issued) -> rquickjs::Error {
    match rquickjs::String::from_str(ctx.clone(), &issued.marker()) {
        Ok(text) => ctx.throw(text.into_value()),
        Err(_) => {
            let value = Value::new_undefined(ctx.clone());
            ctx.throw(value)
        }
    }
}

/// Classifies a QuickJS evaluation error.
pub fn classify_rquick<'js>(
    ctx: &Ctx<'js>,
    session: &Session,
    helpers: &Helpers<'js>,
    error: rquickjs::Error,
    syntax: bool,
) -> ScriptError {
    if error.is_exception() {
        let thrown = ctx.catch();
        return classify(ctx, session, &helpers.error_id, thrown, syntax);
    }
    rquick_error(ctx, error)
}

/// Classifies a QuickJS error without an exception value.
pub fn rquick_error(ctx: &Ctx<'_>, error: rquickjs::Error) -> ScriptError {
    let _ = ctx;
    if matches!(error, rquickjs::Error::Allocation) {
        ScriptError::new("script_oom", "The script ran out of memory.")
    } else {
        ScriptError::new("script_error", "Error: The script could not be run.")
    }
}

/// Classifies an error that ended a queued job, such as no memory after the first await.
pub fn job_error(ctx: &Ctx<'_>, error: rquickjs::runtime::JobError) -> ScriptError {
    let message = error
        .into_value(ctx)
        .ok()
        .and_then(|value| string_property(value.as_object()?, "message"));
    if message.as_deref().is_some_and(is_oom) {
        return rquick_error(ctx, rquickjs::Error::Allocation);
    }
    rquick_error(ctx, rquickjs::Error::Unknown)
}

/// Turns a thrown JS value into a report error.
pub fn classify<'js>(
    ctx: &Ctx<'js>,
    session: &Session,
    error_id: &Function<'js>,
    thrown: Value<'js>,
    syntax: bool,
) -> ScriptError {
    let id = match error_id.call::<_, u32>((thrown.clone(),)) {
        Ok(id) => id,
        Err(error) => {
            if error.is_exception() {
                let _ = ctx.catch();
            }
            0
        }
    };
    if id != 0
        && let Some(issued) = session.issued(u64::from(id))
    {
        return ScriptError {
            code: issued.code,
            message: text::clip_chars(&issued.message, ERROR_CHARS),
            line: value_line(&thrown, syntax),
        };
    }
    let object = thrown.as_object();
    let name = object.and_then(|object| string_property(object, "name"));
    let message = object.and_then(|object| string_property(object, "message"));
    let stack = object.and_then(|object| string_property(object, "stack"));
    let line = extract_line(syntax, stack.as_deref(), object);
    if thrown.is_null() || message.as_deref().is_some_and(is_oom) {
        return ScriptError {
            code: "script_oom".to_string(),
            message: "The script ran out of memory.".to_string(),
            line,
        };
    }
    let name = name
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Error".to_string());
    let message = message.unwrap_or_else(|| coerce_string(ctx, &thrown));
    let full = format!("{name}: {message}");
    ScriptError {
        code: "script_error".to_string(),
        message: text::clip_chars(&full, ERROR_CHARS),
        line,
    }
}

fn is_oom(message: &str) -> bool {
    message.to_lowercase().contains("out of memory")
}

fn string_property(object: &Object<'_>, key: &str) -> Option<String> {
    let value: Option<Coerced<String>> = object.get(key).ok().flatten();
    value.map(|value| value.0)
}

fn coerce_string<'js>(ctx: &Ctx<'js>, value: &Value<'js>) -> String {
    match <Coerced<String> as FromJs>::from_js(ctx, value.clone()) {
        Ok(value) => value.0,
        Err(_) => "Unknown error".to_string(),
    }
}

fn value_line(value: &Value<'_>, syntax: bool) -> Option<u32> {
    let object = value.as_object()?;
    let stack = string_property(object, "stack");
    extract_line(syntax, stack.as_deref(), Some(object))
}

fn extract_line(syntax: bool, stack: Option<&str>, object: Option<&Object<'_>>) -> Option<u32> {
    if let Some(stack) = stack
        && let Some(line) = first_script_line(stack)
    {
        return Some(line);
    }
    if syntax
        && let Some(object) = object
        && let Some(line) = string_property(object, "lineNumber")
        && let Ok(line) = line.parse::<u32>()
    {
        return Some(line);
    }
    None
}

fn first_script_line(stack: &str) -> Option<u32> {
    let mut rest = stack;
    while let Some(index) = rest.find("script.js:") {
        let after = &rest[index + "script.js:".len()..];
        let digits: String = after.chars().take_while(|ch| ch.is_ascii_digit()).collect();
        if let Ok(line) = digits.parse::<u32>() {
            return Some(line);
        }
        rest = after;
    }
    None
}

/// A future that settles when the top-level script promise settles.
pub struct ScriptPromise<'js> {
    promise: Promise<'js>,
}

impl<'js> ScriptPromise<'js> {
    pub fn new(promise: Promise<'js>) -> Self {
        Self { promise }
    }
}

impl<'js> Future for ScriptPromise<'js> {
    type Output = Result<Value<'js>, Value<'js>>;

    fn poll(self: Pin<&mut Self>, _cx: &mut TaskContext<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        match this.promise.result::<Value>() {
            Some(Ok(value)) => Poll::Ready(Ok(value)),
            Some(Err(_)) => {
                let ctx = this.promise.ctx().clone();
                Poll::Ready(Err(ctx.catch()))
            }
            None => Poll::Pending,
        }
    }
}
