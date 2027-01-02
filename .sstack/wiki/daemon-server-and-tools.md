---
summary: The daemon process, its two HTTP doors, the Mac port route, the /x viewer surface, request checks and safe errors
paths: crates/pasokon/src/daemon/auth/**, crates/pasokon/src/daemon/log.rs, crates/pasokon/src/daemon/process/**, crates/pasokon/src/daemon/project_watch/**, crates/pasokon/src/daemon/server/*.rs, crates/pasokon/src/daemon/server/operator/**, crates/pasokon/src/daemon/server/external/**, crates/pasokon/src/daemon/external/**, crates/pasokon/src/daemon/server/wire/**, crates/pasokon/tests/process/**, crates/pasokon/tests/server/**, crates/pasokon/tests/external/**
updated: 8f2c71f
---

# Daemon and server

The `pasokon daemon` process starts the [hub](daemon-hub.md) and serves it on loopback for two callers, plus the external viewer's own `/x` surface ([external-viewer](external-viewer.md)). Core rules are in [control-and-limits](control-and-limits.md); Cua behaviour is in [cua-gotchas](cua-gotchas.md); the agent tool route, its cached connection, input, commands and desktop files are in [agent-tools](agent-tools.md).

## Start order and why

| Step | What happens |
|---|---|
| Arguments | `daemon --stdio-parent [--data-dir <path>]`; anything else prints usage and exits 2 (`crates/pasokon/src/main.rs:17-19`, `crates/pasokon/src/daemon/process/args.rs:15-47`) |
| Data folder | Flag or default under Application Support; a relative flag joins the current folder; `..` is refused and the result is absolute (`crates/pasokon/src/daemon/process/folder.rs:8-44`) |
| Own Cua environment | Re-exec once, removing every inherited `CUA_*` and setting `CUA_HOME=<data>/cua`, `DO_NOT_TRACK=1`, `CUA_TELEMETRY=0`, `PASOKON_DAEMON_ENV=1` and `NO_PROXY` with the loopback hosts added to the existing list (or else `no_proxy`, an existing `*` unchanged); a marked process refuses any other `CUA_*` (`crates/pasokon/src/daemon/process/environment.rs`) |
| Home check | `CuaHome::check` validates the path, environment and ownership tag before any Cua call (`crates/pasokon/src/backend/cua/home.rs:29-83`) |
| Private folders and lock | `start` is logged, the data folder and `cua/` become 0700, `daemon.lock` becomes 0600 and is locked exclusively; a second daemon waits up to 10 s in 200 ms steps (`crates/pasokon/src/daemon/process/run.rs:45-47`, `crates/pasokon/src/daemon/process/folder.rs:57-93`, `crates/pasokon/src/daemon/process/lock.rs:9-47`) |
| Settings line | Within 10 s, read the first stdin line (at most 64 KiB), require protocol 1, apply given limits and `mcpMode` over defaults and validate them (`crates/pasokon/src/daemon/process/parent.rs:16-83`) |
| MCP mode file | After the settings line, write `mcp.json` = `{"mode":"codemode"}` or `{"mode":"direct"}` into the data folder, 0600 through the shared temporary file and rename (`crates/pasokon/src/daemon/process/run.rs:49-52`, `crates/pasokon/src/daemon/process/mcp_file.rs:35-39`, `crates/pasokon/src/daemon/atomic_file.rs:10-30`); a failed write logs `mcp_file_failed` and never stops the daemon. An accepted `PUT /settings` takes `mcpMode` (`codemode` or `direct`, else 400 `invalid_input` `mcp_mode must be codemode or direct.`) and writes the file only when the mode changed; a failed write does not fail the request (`crates/pasokon/src/daemon/server/operator/settings.rs:15-32`, `crates/pasokon/src/daemon/hub/settings.rs:33-44`, `crates/pasokon/src/daemon/log.rs:32-35`) |
| Runtime and signals | Build Tokio, install SIGINT/SIGTERM handlers and the stdin-EOF watcher, then open Cua, the hub and the server (`crates/pasokon/src/daemon/process/run.rs:53-60`, `crates/pasokon/src/daemon/process/run.rs:82-106`) |

The order is the safety boundary: Cua reads its environment from the process, so the clean environment must exist before Cua opens and the home check runs before any Cua call; Rust's `set_var` is unsafe and forbidden (`crates/pasokon/src/backend/cua/home.rs:24-28`). The lock is taken before the old `daemon.json` is removed
(`crates/pasokon/src/daemon/process/run.rs:46-48`), and settings are read before signal handlers so SIGTERM keeps its
default action and ends a lock or stdin wait at once (`crates/pasokon/src/daemon/process/run.rs:57`,
`crates/pasokon/tests/process/early_signal.rs:82-111`).

Once the hub opens, the daemon starts timers and the loopback server (with the two project watchers on the same shutdown token), writes `daemon.json` atomically (0600: port, pid, version, protocol and agent token), then prints one
stdout ready line with the port and operator token
(`crates/pasokon/src/daemon/process/run.rs:103-127`, `crates/pasokon/src/daemon/auth/info_file.rs:13-26`). If that line
fails, it removes `daemon.json` only when the pid matches (`crates/pasokon/src/daemon/process/run.rs:123-126`,
`crates/pasokon/src/daemon/auth/info_file.rs:33-46`); any start error prints `{"ready":false,"error":{...}}` and exits 1
(`crates/pasokon/src/daemon/process/run.rs:29-35`).

## Stopping and a Docker that never answers

The first stdin close, SIGINT or SIGTERM starts shutdown: `daemon.json` is removed if its pid still matches, the shutdown token cancels the timer loop and server, `hub.close(30 s)` runs, `close` is logged, and the server gets up to 2
seconds to end (`crates/pasokon/src/daemon/process/shutdown.rs:82-88`,
`crates/pasokon/src/daemon/process/run.rs:128-138`). A second SIGINT or SIGTERM during shutdown exits 1 at once
(`crates/pasokon/src/daemon/process/run.rs:134-137`, `crates/pasokon/tests/process/hung_docker.rs:127-188`). The pid
check only stops the closing daemon from deleting the new one's `daemon.json`; a new daemon waits up to 10 seconds for
the lock and then gives up, while close can take 30 (`crates/pasokon/src/daemon/auth/info_file.rs:33-46`,
`crates/pasokon/src/daemon/process/lock.rs:9-47`, `crates/pasokon/src/daemon/process/shutdown.rs:83-88`).
A stop leaves `mcp.json` in place so an agent that starts before the next daemon reads the last mode.

A Docker that accepts and never answers does not hold up start or stop. The first hub list gets 5 seconds; then the hub returns with `backendError` "Docker is not answering." and lists on (`crates/pasokon/src/daemon/hub/reconcile.rs:16-17`,
`crates/pasokon/src/daemon/hub/reconcile.rs:74-81`). A stop before ready returns from the opening select and exits 0
(`crates/pasokon/src/daemon/process/run.rs:98-101`, `crates/pasokon/tests/process/hung_docker.rs:70-125`). Close does not
wait for a hung refresh; runtime shutdown gets 1 second and a waiting snapshot answers on the shutdown token
(`crates/pasokon/src/daemon/process/run.rs:72-80`, `crates/pasokon/src/daemon/server/operator/snapshot.rs:25-34`,
`crates/pasokon/tests/process/hung_docker.rs:35-68`).

## Two doors and their keys

The server binds `127.0.0.1:0` and nests `/v1/operator` and `/v1/agent` (`crates/pasokon/src/daemon/server/start.rs:112-118`, `crates/pasokon/src/daemon/server/router.rs:90-96`). Each start
makes two new random 32-byte tokens (64 lowercase hex): the operator token is handed out only on the stdout ready line,
and the agent token only in the 0600 `daemon.json` (`crates/pasokon/src/daemon/auth/tokens.rs:6-24`,
`crates/pasokon/src/daemon/process/run.rs:107-115`). Tokens are compared in constant time and never logged
(`crates/pasokon/src/daemon/auth/tokens.rs:31-34`, `crates/pasokon/src/daemon/log.rs:49-68`).

Every `/v1` route is behind its group's guard: exactly one `Host` header equal to `127.0.0.1:<port>`, no `Origin` header, and exactly one `Authorization: Bearer <token>` matching that group's key
(`crates/pasokon/src/daemon/server/guard.rs:18-52`). A wrong Host or any Origin is 403; a missing, wrong or other
group's token is 401 (`crates/pasokon/tests/server/guard.rs:12-178`). An unknown path answers 404 `{}` even without a
key, and is logged as refused 404 (`crates/pasokon/src/daemon/server/router.rs:93-94`,
`crates/pasokon/src/daemon/server/error.rs:124-132`, `crates/pasokon/tests/server/guard.rs:223-247`). A wrong method on
a real route passes the guard first: 403 without the right Host or with an Origin, 401 without that group's key, and 404
`{}` only with the right key (`crates/pasokon/src/daemon/server/router.rs:72-80`).

`/x` is not a third operator or agent door: it has its own middleware (`crates/pasokon/src/daemon/server/external/guard.rs`) with the same exact Host, an allowed-or-required Origin for POST and WebSocket, `Sec-Fetch-Site` only `none` or
`same-origin`, and its own nonce, page key and media-ticket checks; an operator or agent token never opens it and the page
key never opens `/v1`. Its answers are fixed HTML or filtered headers, and it logs only the refused status; see
[external-viewer](external-viewer.md).

Bodies are capped at 256 KiB on every route except the agent tool route, which takes 6 MiB + 256 KiB, and a body over
the limit is 413 `file_too_large`; bad JSON is 400 `invalid_input` "The request is not valid." Project errors use the same envelope: 413 `sync_too_large`, 500 `sync_failed`, 400 `manifest_invalid`, and the usual 400/404/409 for input, unknown Space, gate refusal; `setup_failed` and `server_failed` are only text in the snapshot's project failure; a port rule error is 409 `port_blocked`, and an origin mismatch is 403 `origin_mismatch` (`crates/pasokon-core/src/shared/error.rs`, `crates/pasokon/src/daemon/server/error.rs`).
(`crates/pasokon/src/daemon/server/body.rs:13-14`, `body.rs:19-57`). The agent key guard runs before the tool body is
read (`crates/pasokon/src/daemon/server/router.rs:75-80`). Path Space ids must be 16 lowercase hex, `waitMs` at most
30,000, and unknown or duplicate query keys are refused (`crates/pasokon/src/daemon/server/body.rs:59-91`,
`crates/pasokon/src/daemon/server/operator/snapshot.rs:41-74`). Agent ids are 1 to 128 of letters, digits, `.`, `_`,
`-`; labels 1 to 80 with no control characters (`crates/pasokon/src/daemon/server/agent/request.rs:145-161`). Every
response carries `Cache-Control: no-store` (`crates/pasokon/src/daemon/server/router.rs:95`,
`crates/pasokon/src/daemon/server/error.rs:116-122`).

## Computer logs

`GET /v1/operator/spaces/{id}/logs` takes no body and answers `{"lines":[…],"truncated":bool}` (`crates/pasokon/src/daemon/server/operator/logs.rs:1-26`, `crates/pasokon/src/daemon/server/router.rs:60`). It is on
the operator routes only: no agent route, CLI command, MCP tool or catalog entry exists. It reads the last lines of the
Space's own container console through Docker logs with `follow=false`, stdout and stderr, `tail="201"`, after finding
the exact `pasokon-<id>` container among our home-tagged sandboxes, so only our own container is ever read
(`crates/pasokon/src/backend/cua/logs.rs:19-53`). It never reads `/var/log/supervisor/desktop.log` or
`cua-spacesd.log`, because apps write there and page text or paths could leak to the page; it runs no exec, no guest
call and no Cua call (`crates/pasokon/src/backend/cua/logs.rs:1-53`). On the real image the container console holds only
supervisord lines, so it works while the Space is running, paused or stopped.

The whole call, Docker connect included, has a 10-second timeout; a timeout is `backend_failed` "The operation timed out." It keeps the newest 256 KiB of raw bytes across chunks, drops a half first line when the front was cut, decodes
once, removes ANSI CSI sequences, control characters (keeping tab) and bidi marks, shortens a line above 2,000
characters with "…", and keeps the last 200 lines; `truncated` is true when the front was cut or there were more than
200 lines (`crates/pasokon/src/backend/cua/logs.rs:54-131`). Docker errors use the fixed sentences in `from_docker`. A
saved Space whose container is not made yet or is gone answers `SpaceLogs::default()` (empty lines, not truncated);
an unknown Space is `space_not_found` (`crates/pasokon/src/daemon/hub/logs.rs:10-27`). The hub checks the closing
state and record under its lock, releases it before awaiting the backend, and changes nothing: no `last_active_at`, no
dirty mark, no change-counter bump, no failure entry, and no refusal while a person has control or another operation
runs. The route adds no log line; a line never enters an error, a log line or a debug print.

## Project routes

Two operator-only routes read and drive a Space's project; the agent token gets 401 on both and there is no agent route or CLI for the person operations. `POST /v1/operator/spaces/{id}/project/run` takes the strict body
`{ "op": "sync" | "setup" | "start" | "stop" | "cancel" | "dismiss", "workspace": { id, name, path } | null }` with
unknown fields refused and `workspace` needed for `sync`/`setup` and null for the other operations, else 400
`invalid_input`. It resolves the workspace path as the other workspace bodies do, applies whose-workspace and
other-project rules, then runs `sync`/`setup`/`start` in their own task and answers `{}` once let in, the error if
refused beforehand, or `{}` after 4 s when neither is known yet; a person's refusal after that wait becomes the snapshot failure when the route no longer listens. `stop` works while a person has control: it checks
Running with no operation, takes the busy guard and stops the server within 10 s; `cancel` cancels the running job
whoever started it and `dismiss` clears failure and output, both ok without one and regardless of control.
`GET /v1/operator/spaces/{id}/project/output` answers `{ "lines": string[], "truncated": bool }` of the last failed
setup or server run, else empty. The snapshot always adds `"project"` to each Space: `synced` (workspace id and name
only, no path), `manifest`, `job` (step, by, startedAt, done, total), `ready`, `server` (state, url) and `failure`
(code, message, details, output bool), exactly the contract's `Project` without `port`
(`crates/pasokon/src/daemon/server/operator/project.rs`, `wire/project.rs`, [project-setup-service](project-setup-service.md)).

## Errors without private text

Cua, Docker and desktop client errors map to fixed sentences; none of Cua's or Docker's own text reaches a client (`crates/pasokon/src/backend/cua/errors.rs:16-86`, `crates/pasokon/src/daemon/desktop/errors.rs:6-111`). Core messages
are safe, though some carry limits or memory numbers (`crates/pasokon-core/src/shared/error.rs:40-57`,
`crates/pasokon-core/src/limits/start_gate.rs:97`, `crates/pasokon-core/src/limits/start_gate.rs:134`); the HTTP error
envelope falls back to a fixed sentence if serialization fails (`crates/pasokon/src/daemon/server/error.rs:14-15`). Logs
take only an event name and a typed detail: an error code, a Space id or an HTTP status
(`crates/pasokon/src/daemon/log.rs:37-42`, `crates/pasokon/src/daemon/log.rs:49-68`), never a name, path, note, reason,
token or typed text. `Private` hides its value in `Debug` (`crates/pasokon-core/src/shared/private.rs:23-26`); workspace
paths and loaded state are also hidden from debug output (`crates/pasokon/src/daemon/hub/types.rs:137-145`,
`crates/pasokon/src/daemon/store/file.rs:22-29`). Privacy tests cover leaks of reasons, notes, paths, secrets and tokens
(`crates/pasokon/tests/daemon/privacy.rs:8-59`, `crates/pasokon/tests/agent/privacy.rs:12-251`,
`crates/pasokon/tests/process/startup.rs:118-122`).

## One Mac port

The port route, snapshot field, error codes and logs are in [port-preview](port-preview.md).

## Agent tools

The tool table and catalog, cached connection, input turn, held input, time limits, commands, desktop files and the control number on calls are in [agent-tools](agent-tools.md) and [control-and-limits](control-and-limits.md); the request checks and errors above apply to it as they do to the operator route.

## Remote computers

`POST /v1/operator/spaces` takes an optional `remote: { url, token }` (unknown fields denied; left out means Docker as today). With it the route calls `Hub::create_remote` and answers the same `{ spaceId }` after the check. A new `PUT /v1/operator/spaces/{id}/token` takes `{ "token": string | null }` (the field must be there) and answers `{}`;
it is operator-only. No body holding a token derives `Debug`. `POST /spaces/{id}/external` refuses a remote record
with `invalid_input` "The browser view only works for computers on this Mac." before a nonce is made. Agent routes
never show an address or token, and agents cannot add a computer or set a token. The rules, state and checks are in
[remote-computers](remote-computers.md).
