---
summary: The pasokon mcp stdio server: mcp.json and --mode, code and direct tools, child scripts, limits, stopping and privacy
paths: crates/pasokon/src/mcp/**, crates/pasokon/src/cli/args/mcp.rs, crates/pasokon/src/client/mcp_file.rs, crates/pasokon/src/daemon/process/mcp_file.rs, crates/pasokon/tests/mcp/**, crates/pasokon/tests/live_docker/mcp.rs
updated: fdcb8f4
---

# MCP

`pasokon mcp [--mode codemode|direct]`, with the global `--space`, is an MCP server on stdin and stdout speaking
newline-delimited JSON-RPC. It uses `rmcp 3.4.1` pinned exactly with only `server` and `transport-io`
(`crates/pasokon/Cargo.toml`), and `impl ServerHandler for Server` is written by hand in `src/mcp/server.rs` with no
macros. The files in `src/mcp/` each have one job: `serve.rs` (current-thread runtime, signals, end of input, exit
code), `input.rs` (a task copying stdin into a 64 KiB pipe that rmcp reads), `server.rs` (info, `tools/list`,
`tools/call` for both modes),
`tools.rs` (the two tool definitions and texts), `search.rs`, `execute.rs`, `direct.rs` (the catalog as tools and one
call), `answer.rs` (text, pictures, errors), and the script child pieces: `child.rs` (the hidden `pasokon
script-worker` command), `spawn.rs` (starting, reading and killing it) and `wire.rs` (the line types both use).
`mod.rs` only declares and re-exports. `cli/args/mcp.rs` defines the flags and `cli/run.rs` only picks the command.

Protocol version `2026-07-28` requires `resultType`, `ttlMs` and `cacheScope` on list results, so `tools/list` answers `ttlMs: 0` and `cacheScope: "private"`. A harness such as DeepSeek Harness may refuse to start an agent when the server fails to answer that version as required.

## Adding it to an agent

It comes by itself in Orca: the plugin manifest offers `pasokon mcp` to every agent Orca starts, and the "Tools for
agents" setting chooses between `codemode` (search and execute) and `direct` (every tool by itself) for agents started
afterwards. Whoever added it by hand should remove that entry, or the agent sees it twice. When started by hand, start
`pasokon mcp` from the workspace folder: the started folder is sent as the Space `cwd`, `PASOKON_SPACE_ID` fills
`env`, and `--space` wins, exactly as for the CLI. Without an environment name the agent id is `mcp-<process id>`, so
two servers are two agents; `PASOKON_AGENT_ID`, `ORCA_AGENT_SESSION_ID` and `PASOKON_AGENT_LABEL` work as for the CLI.

`PASOKON_SPACE_ID` wins only while it names a saved Space, a well-formed id whose computer is gone falls back to the
folder, and `--space` never falls back; with no match, `search` still works without a computer while `execute` answers
`This workspace has no computer. A person can make one in the Pasokon panel in Orca.`

`--mode codemode|direct` wins when given. Left out, the server reads `mcp.json` from the data folder
(`client/mcp_file.rs`: no link, own user, not open to others, at most 1 KiB); missing, unreadable or an unknown word is
codemode, silently. The daemon writes `{"mode":"codemode"}` or direct there at startup and after an accepted
`PUT /settings` only when the mode changed, and the file stays when it stops, so an agent that starts before the daemon
gets the right mode. Starting, `tools/list` and `search` need no daemon; a call without one answers
`daemon_not_running`. See [architecture](architecture.md) and [cli-and-client](cli-and-client.md).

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

`execute` takes `script` (required, at most 64 KiB) and `timeoutSeconds?` (1 to 300, default 60). Each run is a fresh
child process of the same binary (`pasokon script-worker`, clap `hide`d, no arguments): the server starts it with
`tokio::process::Command` (`stdin`/`stdout` piped, `stderr` null, `kill_on_drop`, same process group), sends the
agent, Space, script and timeout as one JSON line on stdin and keeps that pipe open. A process of its own is needed
because some QuickJS built-ins (`reverse`, `sort`, a long search) never ask the interrupt handler, so a stuck script
would keep a thread at 100% CPU until the server ends; killing the child always ends it. The child runs
`codemode::run_with` with its stdin end as the cancel token, writes `{"waiting":true}` when the takeover callback
fires and finally one line `{"ok","text","images"}`, then exits 0 at once with `shutdown_background` without waiting
for tokio's stdin read. It also leaves at most 2 s after its stdin ends, even when the daemon is slow, without a final
line if the script has not answered. A bad first line exits 1 with nothing on stdout.

At most four children run at once in one server; another waits for a slot and stops waiting when cancelled. The
first answer block is the report text in the same key order as `pasokon run --json`, then one `image` block per
picture in order (its standard base64 and MIME type unchanged), with `isError` true when `ok` is false. There is no
structured content and no output schema. A child that cannot start, dies or writes something else answers
`Report::fixed("backend_failed", "The script could not be run.")`. If the request has a progress token,
`notifications/progress` is sent every 10 s with `progress` as seconds since the start and message `Running.`, or
`Waiting for a person.` after the child's waiting line; it stops with the run and send errors are ignored. The
interval and child program path are `Server` constructor arguments (`current_exe()` in `serve.rs`, the test binary in
tests). The report keeps `noteWaiting`; no extra block is added in code mode.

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

One shutdown token is cancelled when stdin reaches 0 bytes or fails, or on SIGINT or SIGTERM. `input.rs` runs a task
of its own that copies stdin into a 64 KiB pipe that rmcp reads: rmcp stops reading while it answers a malformed
message, and a client that no longer reads stdout would then hide the end of its input. Every call stops on the token;
a signal also cancels the rmcp service. After the end of stdin or a signal the server waits at most 2 s for the
service, then exits (0 after the end of stdin, 130 or 143 on a signal, 1 for a failed handshake);
`runtime.shutdown_background()` lets it leave although tokio's stdin read cannot be cancelled, and a second signal
exits at once.

Known limits: a client that stops reading and has sent more than 64 KiB which the server has not read still hides the end of stdin. After one malformed message while stdout is full, a cancel waits until stdin closes, at any size.

Cancelling or shutting down an `execute` calls `start_kill` on the child at once and waits for it, so no zombie is
left; a server that dies even by SIGKILL closes the child's stdin pipe, and the child's own end-of-stdin rule stops
its script. Its connection closes, so the daemon stops the running call as for any caller that goes.

rmcp writes requests and answers to `tracing`; no subscriber is installed and nothing prints to stderr, so markers in
scripts, arguments, logs or notes never reach stderr even with `RUST_LOG=trace`, and stdout holds only JSON-RPC lines.
The script goes only over the child's stdin, never in its arguments or environment, so a marker word does not appear
in `ps` either, and child stderr is `/dev/null`. Errors never echo client input.

## Tests

`tests/mcp/` starts the real binary against the in-process harness and speaks raw JSON lines for handshake, search,
execute, stopping, notes, concurrency, direct mode and privacy; stopping covers end of stdin while the client no
longer reads stdout, with and without a malformed message. Child tests cover a stuck QuickJS built-in cancelled within
2 s, end of stdin with a stuck child, SIGKILL to the server, a child killed from outside, ten runs with no children, a
stuck script timing out with `script_timeout` within 4 s, markers absent from `ps` and stderr, and the hidden help
command. The progress test constructs `Server` with a short interval and spawns the ignored `progress_helper::serve`
test as its process. `tests/live_docker/mcp.rs` is the ignored live Docker test: search, one execute that opens a page,
reads its state and attaches a screenshot, a person taking control during a second execute and handing back with a
note, and a third execute reading the note.

See [architecture](architecture.md), [codemode](codemode.md), [cli-and-client](cli-and-client.md) and
[agent-tools](agent-tools.md).
