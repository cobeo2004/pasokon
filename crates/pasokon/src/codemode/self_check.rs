//! A small check that the QuickJS runtime builds with the script limits.

use rquickjs::{AsyncContext, AsyncRuntime, Value};

use super::limits::{HEAP_BYTES, STACK_BYTES};

/// Builds a QuickJS runtime with the script limits and evaluates `1 + 1`.
pub async fn self_check() -> bool {
    let quick = match AsyncRuntime::new() {
        Ok(quick) => quick,
        Err(_) => return false,
    };
    quick.set_memory_limit(HEAP_BYTES).await;
    quick.set_max_stack_size(STACK_BYTES).await;
    let ctx = match AsyncContext::full(&quick).await {
        Ok(ctx) => ctx,
        Err(_) => return false,
    };
    let ok = ctx
        .async_with(async move |ctx| {
            let value = ctx.eval::<Value<'_>, _>("1 + 1");
            value.ok().and_then(|value| value.as_int()) == Some(2)
        })
        .await;
    let ok = matches!(ok, Ok(true));
    drop(ctx);
    drop(quick);
    ok
}
