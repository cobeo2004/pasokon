//! The script thread, QuickJS runtime, evaluation and ending.

use std::sync::Arc;
use std::time::Duration;

use rquickjs::context::EvalOptions;
use rquickjs::{AsyncContext, AsyncRuntime, Ctx, Value};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use super::active::WaitActive;
use super::bridge::{self, ScriptPromise};
use super::limits::{
    HEAP_BYTES, MAX_TIMEOUT_SECONDS, MIN_TIMEOUT_SECONDS, SCRIPT_BYTES, STACK_BYTES,
    THREAD_STACK_BYTES,
};
use super::report::{self, Ending, Report, ScriptError};
use super::session::Session;
use super::stop::{CancelGuard, PollStart, Stop, Tracked};
use super::text::ScriptValue;
use super::watch;
use crate::client::DaemonClient;

type ScriptEnd = Result<ScriptValue, ScriptError>;

/// Runs one script in a fresh thread and QuickJS runtime.
pub async fn run(
    client: &DaemonClient,
    script: String,
    timeout: Duration,
    cancel: CancellationToken,
) -> Report {
    run_with(client, script, timeout, cancel, None).await
}

/// Runs one script with an optional callback when it asks for a person.
pub async fn run_with(
    client: &DaemonClient,
    script: String,
    timeout: Duration,
    cancel: CancellationToken,
    on_takeover: Option<Arc<dyn Fn() + Send + Sync>>,
) -> Report {
    if script.is_empty() {
        return Report::fixed("invalid_input", "The script is empty.");
    }
    if script.len() > SCRIPT_BYTES {
        return Report::fixed("invalid_input", "The script is too large.");
    }
    let minimum = Duration::from_secs(MIN_TIMEOUT_SECONDS);
    let maximum = Duration::from_secs(MAX_TIMEOUT_SECONDS);
    if timeout < minimum || timeout > maximum {
        return Report::fixed(
            "invalid_input",
            "The timeout must be from 1 to 300 seconds.",
        );
    }
    let session = match Session::open(client, timeout, on_takeover).await {
        Ok(session) => session,
        Err(report) => return report,
    };
    let stop = session.stop();
    let (sender, receiver) = oneshot::channel();
    let thread_session = Arc::clone(&session);
    let panic_session = Arc::clone(&session);
    let thread_stop = Arc::clone(&stop);
    let thread_cancel = cancel.clone();
    let poll = Arc::new(PollStart::new());
    let thread_poll = Arc::clone(&poll);
    let spawn = std::thread::Builder::new()
        .name("pasokon-script".to_string())
        .stack_size(THREAD_STACK_BYTES)
        .spawn(move || {
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run_thread(
                    thread_session,
                    script,
                    timeout,
                    thread_stop,
                    thread_cancel,
                    thread_poll,
                )
            }));
            let report = match outcome {
                Ok(report) => report,
                Err(_) => report::panic_report(&panic_session),
            };
            let _ = sender.send(report);
        });
    let _handle = match spawn {
        Ok(handle) => handle,
        Err(_) => return Report::fixed("backend_failed", "The script could not be run."),
    };
    let mut guard = CancelGuard::new(Arc::clone(&stop));
    let report = tokio::select! {
        biased;
        received = receiver => match received {
            Ok(report) => report,
            Err(_) => report::panic_report(&session),
        },
        () = watch::overdue(&session, &poll, timeout, &cancel) => {
            report::finish_report(&session, Ending::Stopped)
        }
    };
    guard.armed = false;
    report
}

fn run_thread(
    session: Arc<Session>,
    script: String,
    timeout: Duration,
    stop: Arc<Stop>,
    cancel: CancellationToken,
    poll: Arc<PollStart>,
) -> Report {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(_) => return Report::fixed("backend_failed", "The script could not be run."),
    };
    runtime.block_on(async move {
        let quick = match AsyncRuntime::new() {
            Ok(quick) => quick,
            Err(_) => return report::panic_report(&session),
        };
        quick.set_memory_limit(HEAP_BYTES).await;
        quick.set_max_stack_size(STACK_BYTES).await;
        let stop_handler = Arc::clone(&stop);
        let clock_handler = session.clock();
        let poll_handler = Arc::clone(&poll);
        let cancel_handler = cancel.clone();
        quick
            .set_interrupt_handler(Some(Box::new(move || {
                if stop_handler.is_set() {
                    return true;
                }
                if cancel_handler.is_cancelled() {
                    stop_handler.cancel();
                    return true;
                }
                if clock_handler.over() || poll_handler.too_long(timeout) {
                    stop_handler.timeout();
                    return true;
                }
                false
            })))
            .await;
        let ctx = match AsyncContext::full(&quick).await {
            Ok(ctx) => ctx,
            Err(_) => return report::panic_report(&session),
        };
        let ending = {
            let tools = Arc::new(crate::catalog::script_tools());
            let future_session = Arc::clone(&session);
            let future = async {
                match ctx
                    .async_with(async move |ctx| {
                        run_script(ctx, future_session, script, tools).await
                    })
                    .await
                {
                    Ok(end) => end,
                    Err(error) => Err(ctx.with(|ctx| bridge::job_error(&ctx, error)).await),
                }
            };
            let mut tracked = Tracked::new(future, Arc::clone(&poll));
            let clock = session.clock();
            if stop.is_set() {
                Ending::Stopped
            } else if cancel.is_cancelled() {
                stop.cancel();
                Ending::Stopped
            } else {
                tokio::select! {
                    biased;
                    _ = stop.wait() => Ending::Stopped,
                    _ = cancel.cancelled() => {
                        stop.cancel();
                        Ending::Stopped
                    }
                    _ = clock.wait_until_over() => {
                        stop.timeout();
                        Ending::Stopped
                    }
                    result = &mut tracked => {
                        if stop.is_set() {
                            Ending::Stopped
                        } else if clock.over() {
                            stop.timeout();
                            Ending::Stopped
                        } else {
                            Ending::Finished(result)
                        }
                    }
                }
            }
        };
        let report = report::finish_report(&session, ending);
        drop(ctx);
        drop(quick);
        report
    })
}

async fn run_script<'js>(
    ctx: Ctx<'js>,
    session: Arc<Session>,
    script: String,
    tools: Arc<Vec<(&'static str, String)>>,
) -> ScriptEnd {
    let helpers = match bridge::install(ctx.clone(), Arc::clone(&session), tools) {
        Ok(helpers) => helpers,
        Err(error) => return Err(bridge::rquick_error(&ctx, error)),
    };
    let mut source = String::with_capacity(script.len() + 24);
    source.push_str("(async () => {");
    source.push_str(&script);
    source.push_str("\n})()");
    let mut options = EvalOptions::default();
    options.filename = Some("script.js".to_string());
    options.strict = true;
    let value = match ctx.eval_with_options::<Value, _>(source, options) {
        Ok(value) => value,
        Err(error) => {
            return Err(bridge::classify_rquick(
                &ctx, &session, &helpers, error, true,
            ));
        }
    };
    let promise = match value.try_into_promise() {
        Ok(promise) => promise,
        Err(value) => return report::finish_value(&ctx, &session, &helpers, value),
    };
    let settled = ScriptPromise::new(promise).await;
    let waiting = session.active();
    if waiting > 0 {
        WaitActive {
            session: Arc::clone(&session),
        }
        .await;
        session.push_log(format!("pasokon: {waiting} calls were not awaited."));
    }
    match settled {
        Ok(value) => report::finish_value(&ctx, &session, &helpers, value),
        Err(thrown) => Err(bridge::classify(
            &ctx,
            &session,
            &helpers.error_id,
            thrown,
            false,
        )),
    }
}
