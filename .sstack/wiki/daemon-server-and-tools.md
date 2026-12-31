---
summary: The daemon process, its two HTTP doors, request checks, safe errors and agent desktop tools
paths: crates/pasokon/src/daemon/auth/**, crates/pasokon/src/daemon/desktop/**, crates/pasokon/src/daemon/log.rs, crates/pasokon/src/daemon/process/**, crates/pasokon/src/daemon/server/**, crates/pasokon/tests/agent/**, crates/pasokon/tests/process/**, crates/pasokon/tests/server/**
updated: 6e8bb7c
---

# Daemon, server and agent tools

The `pasokon daemon` process starts the [hub](daemon-hub.md), serves it on loopback for two callers, and runs agent
desktop tools through a client connection cached per Space. Core rules are in
[control-and-limits](control-and-limits.md); Cua behaviour is in [cua-gotchas](cua-gotchas.md).

## Start order and why

| Step | What happens |
|---|---|
| Arguments | `daemon --stdio-parent [--data-dir <path>]`; anything else prints usage and exits 2 (`crates/pasokon/src/main.rs:20-27`, `crates/pasokon/src/daemon/process/args.rs:15-47`) |
| Data folder | Flag or the folder under the user's Application Support; absolute, no `..` (`crates/pasokon/src/daemon/process/folder.rs:8-44`) |
| Own Cua environment | Re-exec once, removing every inherited `CUA_*` and setting `CUA_HOME=<data>/cua`, `DO_NOT_TRACK=1`, `CUA_TELEMETRY=0`, `PASOKON_DAEMON_ENV=1`; a marked process refuses any other `CUA_*` (`crates/pasokon/src/daemon/process/environment.rs:9-55`) |
| Home check | `CuaHome::check` validates the path, environment and ownership tag before any Cua call (`crates/pasokon/src/backend/cua/home.rs:29-83`) |
| Private folders and lock | `start` is logged, the data folder and `cua/` become 0700, `daemon.lock` becomes 0600 and is locked exclusively; a second daemon waits up to 10 s in 200 ms steps (`crates/pasokon/src/daemon/process/run.rs:44-47`, `crates/pasokon/src/daemon/process/folder.rs:57-93`, `crates/pasokon/src/daemon/process/lock.rs:9-47`) |
| Stale info file | `daemon.json` is removed only after the lock is held (`crates/pasokon/src/daemon/process/run.rs:46-48`) |
| Settings line | Within 10 s, read the first stdin line (at most 64 KiB), require protocol 1, apply given settings over defaults and validate them (`crates/pasokon/src/daemon/process/parent.rs:12-75`) |
| Runtime and signals | Build Tokio, install SIGINT/SIGTERM handlers and the stdin-EOF watcher, then open Cua, the hub and the server (`crates/pasokon/src/daemon/process/run.rs:49-56`, `crates/pasokon/src/daemon/process/run.rs:69-124`) |

The order is the safety boundary. Cua reads its environment from the process, so the clean environment must exist before
Cua opens, and the home check runs before any Cua call; Rust's `set_var` is unsafe and forbidden
(`crates/pasokon/src/backend/cua/home.rs:24-28`). The lock is taken before the old `daemon.json` is removed
(`crates/pasokon/src/daemon/process/run.rs:46-47`) so a losing second daemon cannot delete the first one's file.
Settings are read before signal handlers are installed because until then SIGTERM keeps its default action and ends a
lock or stdin wait at once (`crates/pasokon/src/daemon/process/run.rs:53`,
`crates/pasokon/tests/process/early_signal.rs:82-111`).

Once the hub opens, the daemon starts the timer loop and the loopback server, writes `daemon.json` atomically with mode
0600 containing the port, pid, version, protocol and agent token, then prints one ready line on stdout with the port and
operator token (`crates/pasokon/src/daemon/process/run.rs:88-112`, `crates/pasokon/src/daemon/auth/info_file.rs:14-45`).
If the ready line cannot be written, it removes `daemon.json` only when its pid matches
(`crates/pasokon/src/daemon/process/run.rs:108-111`, `crates/pasokon/src/daemon/auth/info_file.rs:53-66`). Any start
error prints `{"ready":false,"error":{...}}` and exits 1 (`crates/pasokon/src/daemon/process/run.rs:28-33`).

## Stopping and a Docker that never answers

The first stdin close, SIGINT or SIGTERM starts shutdown: `daemon.json` is removed if its pid still matches, the
shutdown token cancels the timer loop and server, `hub.close(30 s)` runs, `close` is logged, and the server gets up to 2
seconds to end (`crates/pasokon/src/daemon/process/shutdown.rs:82-88`,
`crates/pasokon/src/daemon/process/run.rs:113-123`). A second SIGINT or SIGTERM during shutdown exits 1 at once
(`crates/pasokon/src/daemon/process/run.rs:119-122`, `crates/pasokon/tests/process/hung_docker.rs:127-188`). The pid
check lets a new daemon take over while the old one is still closing (`crates/pasokon/tests/process/stop.rs:72-94`).

A Docker that accepts and never answers does not hold up start or stop. The first hub list gets 5 seconds; after that
the hub returns with `backendError` "Docker is not answering." and the list continues in the background
(`crates/pasokon/src/daemon/hub/reconcile.rs:15-16`, `crates/pasokon/src/daemon/hub/reconcile.rs:71-79`). A stop before
ready returns from the opening select and exits 0 (`crates/pasokon/src/daemon/process/run.rs:84-87`,
`crates/pasokon/tests/process/hung_docker.rs:70-125`). `close` does not wait for a hung refresh, the runtime is shut
down with a 1-second budget, and a waiting snapshot answers on the shutdown token
(`crates/pasokon/src/daemon/process/run.rs:59-67`, `crates/pasokon/src/daemon/server/operator/snapshot.rs:25-34`,
`crates/pasokon/tests/process/hung_docker.rs:35-68`).

## Two doors and their keys

The server binds `127.0.0.1:0` and nests `/v1/operator` and `/v1/agent`
(`crates/pasokon/src/daemon/server/router.rs:86-95`, `crates/pasokon/src/daemon/server/router.rs:171-201`). Each start
makes two new random 32-byte tokens (64 lowercase hex): the operator token is handed out only on the stdout ready line,
and the agent token only in the 0600 `daemon.json` (`crates/pasokon/src/daemon/auth/tokens.rs:6-24`,
`crates/pasokon/src/daemon/process/run.rs:92-107`). Operator routes are the snapshot, Space create/run, take/hand back,
orphan attach/stop/delete, workspace sync/removal and settings; agent routes are `/info` and `/tools/{name}`
(`crates/pasokon/src/daemon/server/router.rs:171-189`). Tokens are compared in constant time and never logged
(`crates/pasokon/src/daemon/auth/tokens.rs:31-34`, `crates/pasokon/src/daemon/log.rs:44-63`).

Every registered route is behind its group's guard: exactly one `Host` header equal to `127.0.0.1:<port>`, no `Origin`
header, and exactly one `Authorization: Bearer <token>` matching that group's key
(`crates/pasokon/src/daemon/server/guard.rs:18-52`). A wrong Host or any Origin is 403; a missing, wrong or other
group's token is 401 (`crates/pasokon/tests/server/guard.rs:12-178`). Unknown paths and wrong methods answer 404 with
`{}` even without a key, and are logged as refused 404 (`crates/pasokon/src/daemon/server/router.rs:181-199`,
`crates/pasokon/src/daemon/server/router.rs:212-220`, `crates/pasokon/tests/server/guard.rs:223-247`).

Bodies are capped at 256 KiB (413 `file_too_large`); JSON parser failures always return 400 `invalid_input` "The request
is not valid." (`crates/pasokon/src/daemon/server/body.rs:13-37`). Path Space ids must be 16 lowercase hex, `waitMs` is
at most 30,000 and duplicate or unknown query keys are refused (`crates/pasokon/src/daemon/server/body.rs:57-72`,
`crates/pasokon/src/daemon/server/operator/snapshot.rs:41-74`). Agent ids are 1 to 128 characters of letters, digits,
`.`, `_` or `-`; labels are 1 to 80 characters with no control characters
(`crates/pasokon/src/daemon/server/agent/request.rs:112-127`). Every response carries `Cache-Control: no-store`
(`crates/pasokon/src/daemon/server/router.rs:204-209`).

## Errors without private text

Cua, Docker and desktop client errors map to fixed sentences; none of Cua's or Docker's own text reaches a client
(`crates/pasokon/src/backend/cua/errors.rs:16-86`, `crates/pasokon/src/daemon/desktop/errors.rs:6-41`). Core errors
carry fixed messages, and the HTTP error envelope falls back to a fixed sentence if serialization fails
(`crates/pasokon-core/src/shared/error.rs:40-57`, `crates/pasokon/src/daemon/server/error.rs:14-15`). Logs take only an
event name and a typed detail (error code or Space id), never a name, path, note, reason, token or typed text
(`crates/pasokon/src/daemon/log.rs:1-63`). `Private` hides its value in `Debug`
(`crates/pasokon-core/src/shared/private.rs:23-26`); workspace paths and loaded state are also hidden from debug output
(`crates/pasokon/src/daemon/hub/types.rs:137-145`, `crates/pasokon/src/daemon/store/file.rs:22-29`). Tests check that
reasons, notes and workspace paths stay out of debug output and errors, secrets stay out of error responses and stderr,
and tokens stay out of stderr (`crates/pasokon/tests/daemon/privacy.rs:8-59`,
`crates/pasokon/tests/agent/privacy.rs:12-38`, `crates/pasokon/tests/process/startup.rs:118-122`).

## Agent tools

`POST /v1/agent/tools/{name}` dispatches 19 tools: daemon-side `space_list`, `space_info`, `request_human_takeover`,
`takeover_status`; look tools `get_screen_size`, `screenshot`, `get_desktop_state`, `list_windows`, `list_apps`,
`get_accessibility_tree`; manage tools `launch_app`, `focus_window`, `set_window_frame`; input tools `click`,
`move_mouse`, `drag`, `scroll`, `type_text`, `press_key` (`crates/pasokon/src/daemon/server/agent/dispatch.rs:24-51`).
Tool work runs in its own task while a drop guard cancels the caller token if the HTTP caller leaves; changes re-check
that token, `Hands` checks it every step, and a waiting takeover returns without taking notes for a departed caller
(`crates/pasokon/src/daemon/server/agent/request.rs:71-109`, `crates/pasokon/src/daemon/desktop/call.rs:46-52`,
`crates/pasokon/src/daemon/server/agent/takeover.rs:71-78`).

One `SpacesdClient` is cached per Space with the hub's power version as its key; a power change or a dropped connection
makes the next call connect again, and each new connection starts with a reset mark that its calls share
(`crates/pasokon/src/daemon/desktop/connections.rs:90-131`). A failure drops the cached entry only when the error means
the connection is gone (transport, unavailable, unauthenticated, timeout, or RPC `UNAVAILABLE`) and only if that entry
is still the cached one, so a late failure cannot evict a newer connection
(`crates/pasokon/src/daemon/desktop/connections.rs:133-141`, `crates/pasokon/src/daemon/desktop/errors.rs:43-51`,
`crates/pasokon/tests/agent/guards.rs:430-484`).

Input is serialized per Space by a turn mutex held for the whole input call, so a second input waits for a drag to
finish; the turn survives a connection being replaced (`crates/pasokon/src/daemon/desktop/connections.rs:65-78`,
`crates/pasokon/src/daemon/desktop/input/hands.rs:20-45`, `crates/pasokon/tests/agent/guards.rs:56-110`). Each
connection carries a shared reset mark that starts true. Before its first input step, `Hands` sends Up for left, middle
and right pointer buttons and Shift, Control, Alt and Meta, then leaves the mark true while this call may hold input;
all of those Ups plus the move happen on a fresh connection (`crates/pasokon/src/daemon/desktop/connections.rs:90-107`,
`crates/pasokon/src/daemon/desktop/input/hands.rs:82-145`, `crates/pasokon/tests/agent/input.rs:426-482`). Input actions
record which buttons and keys they press and release; a press is tracked before the send and forgotten after a
successful release, and `release` sends tracked items in reverse order
(`crates/pasokon/src/daemon/desktop/input/actions.rs:19-53`, `crates/pasokon/src/daemon/desktop/input/hands.rs:97-106`,
`crates/pasokon/src/daemon/desktop/input/hands.rs:167-214`). A release after at least one step that ends with nothing
held and no failure clears the mark; a failed or cut-off release leaves it set, so the next input sends the clearing Ups
again (`crates/pasokon/src/daemon/desktop/input/hands.rs:59-65`, `crates/pasokon/tests/agent/guards.rs:486-531`).

When a call is cancelled (such as a person taking control, a request for a person, a Space operation or daemon close),
the gate gives the release future 400 ms before dropping the call guard; take itself waits up to 500 ms for noted calls
to leave (`crates/pasokon/src/daemon/gate/run.rs:242-246`, `crates/pasokon/src/daemon/hub/control.rs:71-74`). A normal
input call releases with the 5-second release limit (`crates/pasokon/src/daemon/desktop/call.rs:104-106`). If release is
cut off, take still answers within its bound and the reset mark stays on the connection
(`crates/pasokon/tests/agent/input.rs:382-424`, `crates/pasokon/tests/agent/fixes.rs:81-167`).

Every desktop tool request has a limit: 15 seconds normally, 20 seconds for `launch_app`, 5 seconds for a normal call's
final release (`crates/pasokon/src/daemon/desktop/connections.rs:15-31`,
`crates/pasokon/src/daemon/desktop/manage/launch.rs:41-45`). This is needed because the raw Cua clients the daemon calls
have no client-level timeout, while typed Cua calls use 60 seconds (ten minutes for long calls such as typing); see
[cua-gotchas](cua-gotchas.md). `Connection::request` wraps every request on a cached connection, turns a timeout into a
fixed error and drops the cached connection (`crates/pasokon/src/daemon/desktop/connections.rs:182-199`). No desktop
tool request is retried: a failed or timed-out change is sent once and the call answers an error
(`crates/pasokon/tests/agent/fixes.rs:252-314`, `crates/pasokon/tests/agent/fixes.rs:404-452`,
`crates/pasokon/tests/agent/input.rs:484-526`). `type_text` accepts 1 to 10,000 characters and sends them in chunks of
40; `press_key` repeats 1 to 50 times (`crates/pasokon/src/daemon/desktop/input/keyboard.rs:16-17`,
`crates/pasokon/src/daemon/desktop/input/keyboard.rs:41-59`,
`crates/pasokon/src/daemon/desktop/input/keyboard.rs:73-76`).
