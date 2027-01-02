---
summary: Code Mode scripts in QuickJS: what JS sees, limits, stopping, control number, report, pasokon run and MCP
paths: crates/pasokon/src/codemode/**, crates/pasokon/src/cli/script.rs, crates/pasokon/src/cli/args/run.rs, crates/pasokon/src/mcp/execute.rs, crates/pasokon/tests/codemode/**
updated: 27dd63e
---

# Code Mode

`pasokon run` and MCP `execute` share one script engine in `crates/pasokon/src/codemode/`: `engine.rs` (entry and
evaluation), `thread.rs` (OS thread, runtime and interrupt handler), `session.rs`, `active.rs`, `issued.rs`,
`calls.rs`, `takeover.rs`, `images.rs`, `bridge.rs`, `json.rs`, `text.rs`, `report.rs`, `ending.rs`, `stop.rs`,
`watch.rs`, `clock.rs`, `limits.rs` and `prelude.js`. A script is plain async JavaScript (not TypeScript) that runs in
our own process in QuickJS-NG 0.18 through `rquickjs 0.15.0` with only `std`, `futures` and `parallel` enabled
(`crates/pasokon/Cargo.toml`). Every run has a fresh OS thread named `pasokon-script` (4 MiB stack), a current-thread
tokio runtime, one `AsyncRuntime` and one `AsyncContext::full`, all dropped at the end. The caller waits on a oneshot;
a drop guard cancels a run whose caller future is dropped, and a panic in the script thread becomes `backend_failed`
"The script could not be run." (`engine.rs:35-106`, `thread.rs:16-113`).

`self_check.rs` builds the same QuickJS runtime with the same heap and stack limits, without the bridge or any
service call, and evaluates `1 + 1` for `pasokon doctor`.

## What a script sees

`prelude.js` builds `pasokon`, `console` and `sleep` inside one closure and defines them as non-writable,
non-configurable globals. It is built from the catalog list (`catalog::script_tools`, using `catalog::camel_case`), so
`Object.keys(pasokon)` is every table tool in camelCase plus `attachImage` (`bridge.rs`, `prelude.js`).
`Error.prepareStackTrace` is made non-writable and non-configurable before anything else, so a stack hook cannot
reach prelude functions via call sites. Each tool takes one plain object or nothing; its arguments are validated and
`JSON.stringify`d by the saved original before the native call, and answers come back as JSON text parsed with the
saved original `JSON.parse` (`prelude.js`). A non-object or unserializable argument rejects with `invalid_input` and is
not counted. `console.log|info|debug|warn|error` appends one formatted line (`warn: ` and `error: ` prefixes; strings
as-is, Errors as `Name: message`, others JSON); `sleep(ms)` accepts a number from 0 to 300000. `Atomics`,
`SharedArrayBuffer` and `WebAssembly` are deleted.

The native call, log, sleep and picture functions stay in the prelude closure and are never globals. Only a frozen
`pasokon`, its frozen functions, frozen `console` and frozen `sleep` are exposed; the token, port, environment and
host paths never enter JS. A script's own prototype changes cannot reach another tool or the token; boundary
`JSON.stringify` temporarily hides inherited `toJSON` (`prelude.js`). Every run is fresh, so two runs share no state.

## Limits

The constants live in `limits.rs`: 32 MiB heap, 512 KiB JS stack, 64 KiB script source, 64 KiB result JSON and logs
together, 50 tool calls, 4 concurrent calls, 4 attached pictures (decoded JPEG, at most 10 MiB), at most 5,000 JSON
values in one argument or picture, and a 1 to 300 second wall timeout (default 60). The script source is the body of
`(async () => {` + script + `\n})()` evaluated as `script.js` in strict mode; that prefix adds no line, so a runtime
error's first `script.js:<n>` stack frame (or a syntax error's own line number) becomes `error.line`
(`engine.rs:107-155`, `bridge.rs`).

Each tool argument is capped at 6 MiB + 256 KiB of JSON text (`invalid_input` "The arguments are too large."); call
numbers are counted synchronously in `call_function` before any future is spawned, so a queued loop stops at 51.
`json.rs` scans text without building values and counts `[`, `{` and `,` outside strings; an argument or picture over
5,000 values is refused with `invalid_input` before `serde_json` parses it, and a result over 64 KiB with more than
5,000 values is kept as text instead of parsed. The reason is that parsed JSON lives in our own memory, which
QuickJS's 32 MiB heap limit does not count: one tiny object costs hundreds of bytes once parsed. `json::well_formed`
also replaces a lone surrogate escape (half an emoji from `slice`) with U+FFFD before parsing, so it ends no script
(`calls.rs:96`, `images.rs:88`, `ending.rs:89`).

Logs count each line as its JSON string plus a comma and stop growing at 64 KiB while running (`text.rs:30`). At the
end, result JSON and logs together fit 64 KiB: logs are guaranteed up to 16 KiB and the result gets the rest; a
too-long result becomes a JSON string holding the start of its JSON, then logs fill what is left from the end, always
on a character border, with `"truncated": true` (`text.rs:77`). OOM (including a caught and rethrown null) is
`script_oom`; deep recursion is a `script_error` `RangeError`. A failed answer resolution or a queued job out of memory
also stops with `script_oom` (`calls.rs:133`, `bridge.rs:112`). An un-awaited call is waited for and adds
`pasokon: N calls were not awaited.` when the script promise settles (`engine.rs:107-155`).

## Stopping and control

`Stop` holds the first reason only (later reasons never replace it), an atomic flag and a `CancellationToken`
(`stop.rs`). Hard reasons are `script_timeout`, `cancelled`, `human_in_control`, `takeover_timeout` and
`tool_call_limit_exceeded`. Always both ways:

- the QuickJS interrupt handler answers true when the flag is set, the clock is over, the caller cancelled, or the
  present poll of the script future lasted longer than the timeout. A poll wrapper records each poll's start so a
  busy loop is caught even while the clock is paused (`stop.rs`, `thread.rs:43`).
- the engine selects over the script future, the stop and the clock with the stop first (`biased`), then drops the
  script future and the runtime (`thread.rs:16-113`).

Built-ins such as `Array.prototype.reverse`, a huge `shift` or a long string search never call the interrupt handler.
The caller therefore also watches the stop and clock itself (`watch.rs:16`): when a stop is set, the stopped script
gets 1 s to end, then the caller answers without it (`limits.rs:36-38`, `engine.rs:93`). A thread still stuck in a
built-in ends only with its process, so `pasokon run` is fine (the process exits), while a long-lived server must run
scripts in a child process. Nothing the script says or attaches after the stop counts (`session.rs:172-188`).

A tool call that sets a hard reason leaves its JS promise pending forever (`std::future::pending`), so `catch` and
`finally` never run after `human_in_control` or a timeout. When the script finishes and a stop is set together, the
stop wins. `Clock` is used time plus running-since with `pause`, `resume` and `wait_until_over`; it is paused while
`requestHumanTakeover` holds the takeover write lock (`clock.rs`, `takeover.rs:19`).

Every run picks its Space once with `space_info` (30 s limit); a control other than `agent` is `human_in_control`, and
the id is fixed through `DaemonClient::for_space`. Each ordinary call takes the read side of the takeover lock, then
one of four slots, then reads the session epoch and calls `tool_at(..., 330 s, Some(epoch))`; a stale epoch makes the
daemon answer `human_in_control`, which hard-stops the script (`calls.rs:31`, `session.rs:38`, `client/call.rs:163`).
Call number 51 is refused before sending; `callsMade` counts calls sent. `requestHumanTakeover` is a call like the
others for the count: it takes the write side (waiting for running calls; later calls wait for it), pauses the clock
with a guard, calls `client::takeover::request_human(client, args, false)`, updates the session epoch on
`agent_in_control`, and resolves `{handedBack: true, humanNote}` where the notes are joined with `\n` or `humanNote` is
null without notes; `takeover_timeout` and `human_in_control` stop the script (`takeover.rs:13`).

## Report and failures

`Report` serializes as `{"ok":true,"result":…,"logs":[…],"callsMade":n,"images":[…]}` or, when failed,
`{"ok":false,"error":{"code","message","line"?},"logs","callsMade","images"}`; `"truncated":true` appears only when
true and `"noteWaiting":true` appears only while a person's note waits, cleared by a successful `takeoverStatus` or a
handed-back `requestHumanTakeover` (`report.rs`, `session.rs`, `calls.rs`). `Image` keeps its bytes outside JSON and
only `width`, `height` and `mimeType` are serialized. `undefined` and functions become null. A returned value that is
exactly a screenshot answer is attached and becomes `{"attachedImage": n}`; `attachImage` returns the 1-based number,
rejects `invalid_input` for a bad shape/base64/JPEG or size, and rejects `image_limit_exceeded` on the fifth while the
script goes on. Pictures attached before a stop are kept; a screenshot still on its way at a stop is not
(`images.rs`, `ending.rs:22`).

A daemon tool error rejects the JS promise with an `Error` whose message, `code` and `tool` come from Rust; the script
may catch it and go on. Uncaught, it keeps the daemon's code and message only if the rejected value is an error object
the Rust side issued (kept in a deduplicated numbered table in `issued.rs` and a closure `WeakMap`), so a forged
`code` becomes `script_error`. `script_error` messages are `Name: message`, at most 2000 characters. Nothing in the
engine logs; `Report`, `Image` and `ScriptError` have opaque `Debug` output.

## `pasokon run`

`pasokon run <file>`, `pasokon run -` and `pasokon run -e '<script>'` accept exactly one script source; `--timeout`
is 1 to 300 seconds and `--out-dir` must already be a folder (`cli/args/run.rs`, `cli/script.rs:27`). Help says other
programs of this user can see arguments, so put secrets in a file or stdin, and shows an example. The script is
read before anything is sent (over 64 KiB `file_too_large`, not UTF-8 `invalid_input`). stdout is only the report
(pretty, or one compact line with `--json`); exit 0 when `ok`, else 1. With `--out-dir`, pictures are written as
`pasokon-<n>.jpg` with mode 0600 through a temporary file and rename, taking the next free number and never
overwriting (`cli/output/file.rs:118`); each written picture gets `path` in the report. A picture that cannot be
written still prints the report, one stderr line and exit 1. SIGINT and SIGTERM cancel the run, print the report with
`cancelled` and exit 130 or 143; a second signal exits at once. When the script asks for a person, the CLI's callback
prints "Waiting for a person." on stderr (the engine never prints). A closed stdout exits 1 quietly.

MCP `execute` runs this engine in a child process per script with a 1 to 300 second timeout and an optional takeover
progress callback; its answers carry the report text and attached pictures (`crates/pasokon/src/mcp/execute.rs`, see
[mcp](mcp.md)).

See [architecture](architecture.md), [cli-and-client](cli-and-client.md), [agent-tools](agent-tools.md),
[control-and-limits](control-and-limits.md) and [mcp](mcp.md).
