//! The script thread, QuickJS runtime and interrupt handler.

use std::sync::Arc;
use std::time::Duration;

use rquickjs::{AsyncContext, AsyncRuntime};
use tokio_util::sync::CancellationToken;

use super::bridge;
use super::engine::run_script;
use super::limits::{HEAP_BYTES, STACK_BYTES};
use super::report::{self, Ending, Report};
use super::session::Session;
use super::stop::{PollStart, Stop, Tracked};

pub(super) fn run_thread(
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
