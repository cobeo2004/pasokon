---
summary: The pasokon mcp stdio server: code mode search and execute, direct mode, limits, stopping and privacy
paths: crates/pasokon/src/mcp/**, crates/pasokon/src/cli/args/mcp.rs, crates/pasokon/tests/mcp/**, crates/pasokon/tests/live_docker/mcp.rs
updated: 1345420
---

# MCP

`pasokon mcp [--mode codemode|direct]`, with the global `--space`, is an MCP server on stdin and stdout speaking
newline-delimited JSON-RPC. It uses `rmcp 3.4.1` pinned exactly with only `server` and `transport-io`
(`crates/pasokon/Cargo.toml`), and `impl ServerHandler for Server` is written by hand in `src/mcp/server.rs` with no
macros. The files in `src/mcp/` each have one job: `serve.rs` (current-thread runtime, signals, end of input, exit
code), `input.rs` (stdin that reports its end), `server.rs` (info, `tools/list`, `tools/call` for both modes),
`tools.rs` (the two tool definitions and texts), `search.rs`, `execute.rs`, `direct.rs` (the catalog as tools and one
call), and `answer.rs` (text, pictures, errors). `mod.rs` only declares and re-exports. `cli/args/mcp.rs` defines the
flags and `cli/run.rs` only picks the command.

## Adding it to an agent

Start `pasokon mcp` as a stdio MCP server from the workspace folder. The started folder is sent as the Space `cwd`,
`PASOKON_SPACE_ID` fills `env`, and `--space` wins, exactly as for the CLI. Without an environment name the agent id
is `mcp-<process id>`, so two servers are two agents; `PASOKON_AGENT_ID`, `ORCA_AGENT_SESSION_ID` and
`PASOKON_AGENT_LABEL` work as for the CLI. Code mode is the default; use `--mode direct` when the client cannot use
it. Starting, `tools/list` and `search` need no daemon; a call without one answers `daemon_not_running`. See
[architecture](architecture.md) and [cli-and-client](cli-and-client.md).

## Code mode

`initialize` names the server `pasokon` with the crate version, advertises `tools` only, and gives the instructions
`An isolated desktop computer for this workspace. Use search to find functions, then execute to run JavaScript that calls them.`
`tools/list` returns exactly two tools, `search` and `execute`; the whole answer with the instructions is 2,671 bytes
of compact JSON (under the 4,500-byte budget). Descriptions, titles, annotations and argument descriptions are the
fixed texts in `tools.rs`; `search` is read-only and closed-world, `execute` is destructive and open-world.

`search` takes `query?`, `category?` (an enum made from `Category::ALL`) and `includeSchema?`, calls `catalog::search`,
and answers one text block, never JSON: a list of `category: camelName, ...` lines then
`Search for a name to see its arguments.`, found tools as `// description`, signature, `// Example: ...` and
optionally `// Schema: ...` with blank lines between tools, a shared `type Window = ...` line once at the top, or
`No tool matches. These exist:` and the list. Every name uses camelCase, never `browser_open`.

`execute` takes `script` (required, at most 64 KiB) and `timeoutSeconds?` (1 to 300, default 60), and runs
`codemode::run_with` with the request token `context.ct` or the server shutdown token (`execute.rs`). At most four runs
run at once in one server; another waits for a slot and stops waiting when cancelled. The first answer block is the
report as compact JSON in the same key order as `pasokon run --json`, then one `image` block per attached picture in
order (standard base64, its MIME type), with `isError` true when `ok` is false. There is no structured content and no
output schema. If the request has a progress token, `notifications/progress` is sent every 10 s with `progress` as
seconds since the start and message `Running.`, or `Waiting for a person.` after the takeover callback; it stops with
the run and send errors are ignored. The interval is a `Server` constructor argument (shorter in tests). The report
keeps `noteWaiting`; no extra block is added in code mode.

## Direct mode

`tools/list` returns every catalog tool in table order with its own snake_case name, description, the cleaned schema
with `"type": "object"` always present, and `readOnlyHint: true` for category `look` and for `space_list`, `space_info`,
`takeover_status`, `fs_read`, `fs_list`, `list_windows`, `list_apps` and `browser_state` (no annotations for the rest).
The instructions are `An isolated desktop computer for this workspace.`

A call sends its arguments unchanged to `DaemonClient::call`, or `{}` when none are given; the daemon checks them.
Limits come from `client::limit::tool_limit(name, &args)`: `exec` gets its own timeout (60 s when absent) plus 120 s
capped at 86,400 s, every other tool 180 s. `request_human_takeover` is passed on like any other call with no waiting
loop here. The result is one text block of compact JSON; `screenshot` answers a text block with `width` and `height`
and an image block, never base64 in text; a waiting note adds the last text block
`A person left you a note. Call takeover_status to read it.` Cancellation or shutdown drops the call future so the
daemon sees the caller go.

## Errors, starting and ending

An unknown tool name in either mode is the protocol error `invalid_params` `There is no such tool.`. Everything else
is a normal `isError: true` answer with one text block `{"error":{"code","message"}}`; for `execute` it is the report.
Wrong code-mode arguments are `invalid_input` with a fixed message naming the tool's arguments, never echoing what the
client sent (`search` and `execute` in `search.rs` and `execute.rs`).

One shutdown token is cancelled when stdin reaches 0 bytes or fails (`input.rs` wraps stdin as an `AsyncRead` so
rmcp's own five-second drain does not cancel running calls), or on SIGINT or SIGTERM. Every call stops on it. A signal
also cancels the rmcp service; the server waits at most 2 s for it, then `runtime.shutdown_background()` because
tokio's stdin read cannot be cancelled and would hold the process. Exit is 0 at end of input, 130 or 143 on a signal
(1 for a failed handshake); a second signal exits at once.

rmcp writes requests and answers to `tracing`; no subscriber is installed and nothing prints to stderr, so markers in
scripts, arguments, logs or notes never reach stderr even with `RUST_LOG=trace`, and stdout holds only JSON-RPC lines.
Errors never echo client input.

## Tests

`tests/mcp/` starts the real binary against the in-process harness and speaks raw JSON lines for handshake, search,
execute, stopping, notes, concurrency, direct mode and privacy; the progress test constructs `Server` with a short
interval over a duplex stream. `tests/live_docker/mcp.rs` is the ignored live Docker test: search, one execute that
opens a page, reads its state and attaches a screenshot, a person taking control during a second execute and handing
back with a note, and a third execute reading the note.

See [architecture](architecture.md), [codemode](codemode.md), [cli-and-client](cli-and-client.md) and
[agent-tools](agent-tools.md).
