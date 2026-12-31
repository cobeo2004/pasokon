---
summary: The daemon process, its two HTTP doors, request checks, safe errors and agent desktop tools
paths: crates/pasokon/src/daemon/auth/**, crates/pasokon/src/daemon/desktop/**, crates/pasokon/src/daemon/log.rs, crates/pasokon/src/daemon/process/**, crates/pasokon/src/daemon/server/**, crates/pasokon/tests/agent/**, crates/pasokon/tests/process/**, crates/pasokon/tests/server/**
updated: e0ae8cb
---

# Daemon, server and agent tools

The `pasokon daemon` process starts the [hub](daemon-hub.md), serves it on loopback for two callers, and runs agent
desktop tools through a client connection cached per Space. Core rules are in
[control-and-limits](control-and-limits.md); Cua behaviour is in [cua-gotchas](cua-gotchas.md).

## Start order and why

| Step | What happens |
|---|---|
| Arguments | `daemon --stdio-parent [--data-dir <path>]`; anything else prints usage and exits 2 (`crates/pasokon/src/main.rs:20-27`, `crates/pasokon/src/daemon/process/args.rs:15-47`) |
| Data folder | Flag or default under Application Support; a relative flag joins the current folder; `..` is refused and the result is absolute (`crates/pasokon/src/daemon/process/folder.rs:8-44`) |
| Own Cua environment | Re-exec once, removing every inherited `CUA_*` and setting `CUA_HOME=<data>/cua`, `DO_NOT_TRACK=1`, `CUA_TELEMETRY=0`, `PASOKON_DAEMON_ENV=1`; a marked process refuses any other `CUA_*` (`crates/pasokon/src/daemon/process/environment.rs:9-55`) |
| Home check | `CuaHome::check` validates the path, environment and ownership tag before any Cua call (`crates/pasokon/src/backend/cua/home.rs:29-83`) |
| Private folders and lock | `start` is logged, the data folder and `cua/` become 0700, `daemon.lock` becomes 0600 and is locked exclusively; a second daemon waits up to 10 s in 200 ms steps (`crates/pasokon/src/daemon/process/run.rs:44-47`, `crates/pasokon/src/daemon/process/folder.rs:57-93`, `crates/pasokon/src/daemon/process/lock.rs:9-47`) |
| Settings line | Within 10 s, read the first stdin line (at most 64 KiB), require protocol 1, apply given settings over defaults and validate them (`crates/pasokon/src/daemon/process/parent.rs:12-75`) |
| Runtime and signals | Build Tokio, install SIGINT/SIGTERM handlers and the stdin-EOF watcher, then open Cua, the hub and the server (`crates/pasokon/src/daemon/process/run.rs:49-56`, `crates/pasokon/src/daemon/process/run.rs:69-124`) |

The order is the safety boundary: Cua reads its environment from the process, so the clean environment must exist before
Cua opens and the home check runs before any Cua call; Rust's `set_var` is unsafe and forbidden
(`crates/pasokon/src/backend/cua/home.rs:24-28`). The lock is taken before the old `daemon.json` is removed
(`crates/pasokon/src/daemon/process/run.rs:46-47`), and settings are read before signal handlers so SIGTERM keeps its
default action and ends a lock or stdin wait at once (`crates/pasokon/src/daemon/process/run.rs:53`,
`crates/pasokon/tests/process/early_signal.rs:82-111`).

Once the hub opens, the daemon starts timers and the loopback server, writes `daemon.json` atomically (0600: port, pid,
version, protocol and agent token), then prints one stdout ready line with the port and operator token
(`crates/pasokon/src/daemon/process/run.rs:88-112`, `crates/pasokon/src/daemon/auth/info_file.rs:14-45`). If that line
fails, it removes `daemon.json` only when the pid matches (`crates/pasokon/src/daemon/process/run.rs:108-111`,
`crates/pasokon/src/daemon/auth/info_file.rs:53-66`); any start error prints `{"ready":false,"error":{...}}` and exits 1
(`crates/pasokon/src/daemon/process/run.rs:28-33`).

## Stopping and a Docker that never answers

The first stdin close, SIGINT or SIGTERM starts shutdown: `daemon.json` is removed if its pid still matches, the
shutdown token cancels the timer loop and server, `hub.close(30 s)` runs, `close` is logged, and the server gets up to 2
seconds to end (`crates/pasokon/src/daemon/process/shutdown.rs:82-88`,
`crates/pasokon/src/daemon/process/run.rs:113-123`). A second SIGINT or SIGTERM during shutdown exits 1 at once
(`crates/pasokon/src/daemon/process/run.rs:119-122`, `crates/pasokon/tests/process/hung_docker.rs:127-188`). The pid
check only stops the closing daemon from deleting the new one's `daemon.json`; a new daemon waits up to 10 seconds for
the lock and then gives up, while close can take 30 (`crates/pasokon/src/daemon/auth/info_file.rs:53-66`,
`crates/pasokon/src/daemon/process/lock.rs:9-47`, `crates/pasokon/src/daemon/process/shutdown.rs:83-88`).

A Docker that accepts and never answers does not hold up start or stop. The first hub list gets 5 seconds; then the hub
returns with `backendError` "Docker is not answering." and lists on (`crates/pasokon/src/daemon/hub/reconcile.rs:15-16`,
`crates/pasokon/src/daemon/hub/reconcile.rs:71-79`). A stop before ready returns from the opening select and exits 0
(`crates/pasokon/src/daemon/process/run.rs:84-87`, `crates/pasokon/tests/process/hung_docker.rs:70-125`). Close does not
wait for a hung refresh; runtime shutdown gets 1 second and a waiting snapshot answers on the shutdown token
(`crates/pasokon/src/daemon/process/run.rs:59-67`, `crates/pasokon/src/daemon/server/operator/snapshot.rs:25-34`,
`crates/pasokon/tests/process/hung_docker.rs:35-68`).

## Two doors and their keys

The server binds `127.0.0.1:0` and nests `/v1/operator` and `/v1/agent`
(`crates/pasokon/src/daemon/server/router.rs:86-95`, `crates/pasokon/src/daemon/server/router.rs:171-201`). Each start
makes two new random 32-byte tokens (64 lowercase hex): the operator token is handed out only on the stdout ready line,
and the agent token only in the 0600 `daemon.json` (`crates/pasokon/src/daemon/auth/tokens.rs:6-24`,
`crates/pasokon/src/daemon/process/run.rs:92-107`). Tokens are compared in constant time and never logged
(`crates/pasokon/src/daemon/auth/tokens.rs:31-34`, `crates/pasokon/src/daemon/log.rs:44-63`).

Every registered route is behind its group's guard: exactly one `Host` header equal to `127.0.0.1:<port>`, no `Origin`
header, and exactly one `Authorization: Bearer <token>` matching that group's key
(`crates/pasokon/src/daemon/server/guard.rs:18-52`). A wrong Host or any Origin is 403; a missing, wrong or other
group's token is 401 (`crates/pasokon/tests/server/guard.rs:12-178`). An unknown path answers 404 `{}` even without a
key, and is logged as refused 404 (`crates/pasokon/src/daemon/server/router.rs:212-220`,
`crates/pasokon/tests/server/guard.rs:223-247`). A wrong method on a real route passes the guard first: 403 without the
right Host or with an Origin, 401 without that group's key, and 404 `{}` only with the right key
(`crates/pasokon/src/daemon/server/router.rs:171-199`).

Bodies are capped at 256 KiB (413 `file_too_large`); bad JSON is 400 `invalid_input` "The request is not valid."
(`crates/pasokon/src/daemon/server/body.rs:13-37`). Path Space ids must be 16 lowercase hex, `waitMs` at most 30,000,
and unknown or duplicate query keys are refused (`crates/pasokon/src/daemon/server/body.rs:57-72`,
`crates/pasokon/src/daemon/server/operator/snapshot.rs:41-74`). Agent ids are 1 to 128 of letters, digits, `.`, `_`,
`-`; labels 1 to 80 with no control characters (`crates/pasokon/src/daemon/server/agent/request.rs:112-127`). Every
response carries `Cache-Control: no-store` (`crates/pasokon/src/daemon/server/router.rs:204-209`).

## Errors without private text

Cua, Docker and desktop client errors map to fixed sentences; none of Cua's or Docker's own text reaches a client
(`crates/pasokon/src/backend/cua/errors.rs:16-86`, `crates/pasokon/src/daemon/desktop/errors.rs:6-41`). Core messages
are safe, though some carry limits or memory numbers (`crates/pasokon-core/src/shared/error.rs:40-57`,
`crates/pasokon-core/src/limits/start_gate.rs:97`, `crates/pasokon-core/src/limits/start_gate.rs:134`); the HTTP error
envelope falls back to a fixed sentence if serialization fails (`crates/pasokon/src/daemon/server/error.rs:14-15`). Logs
take only an event name and a typed detail: an error code, a Space id or an HTTP status
(`crates/pasokon/src/daemon/log.rs:33-37`, `crates/pasokon/src/daemon/log.rs:44-63`), never a name, path, note, reason,
token or typed text. `Private` hides its value in `Debug` (`crates/pasokon-core/src/shared/private.rs:23-26`); workspace
paths and loaded state are also hidden from debug output (`crates/pasokon/src/daemon/hub/types.rs:137-145`,
`crates/pasokon/src/daemon/store/file.rs:22-29`). Privacy tests cover leaks of reasons, notes, paths, secrets and tokens
(`crates/pasokon/tests/daemon/privacy.rs:8-59`, `crates/pasokon/tests/agent/privacy.rs:12-38`,
`crates/pasokon/tests/process/startup.rs:118-122`).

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
the connection is gone and it is still the cached one, so a late failure cannot evict a newer connection
(`crates/pasokon/src/daemon/desktop/connections.rs:133-141`, `crates/pasokon/src/daemon/desktop/errors.rs:43-51`,
`crates/pasokon/tests/agent/guards.rs:430-484`).

Input is serialized per Space by a turn mutex held for the whole call, so a second input waits for a drag to finish; the
turn survives a connection being replaced (`crates/pasokon/src/daemon/desktop/connections.rs:65-78`,
`crates/pasokon/src/daemon/desktop/input/hands.rs:20-45`, `crates/pasokon/tests/agent/guards.rs:56-110`). Each
connection carries a shared reset mark that starts true. On a first step with the mark set, `Hands` sends Up for left,
middle and right buttons and Shift, Control, Alt and Meta; these Ups go out only while the mark is set, not before every
input call, so a fresh connection's first move sends those seven Ups then the move
(`crates/pasokon/src/daemon/desktop/connections.rs:90-107`, `crates/pasokon/src/daemon/desktop/connections.rs:202-212`,
`crates/pasokon/src/daemon/desktop/input/hands.rs:82-93`, `crates/pasokon/tests/agent/input.rs:426-482`). Input actions
track presses before sending and forget releases on success; `release` sends tracked items in reverse order
(`crates/pasokon/src/daemon/desktop/input/actions.rs:19-53`, `crates/pasokon/src/daemon/desktop/input/hands.rs:97-106`,
`crates/pasokon/src/daemon/desktop/input/hands.rs:167-214`). A release after at least one step that ends with nothing
held and no failure clears the mark; a failed or cut-off release leaves it set, so the next input sends the clearing Ups
again (`crates/pasokon/src/daemon/desktop/input/hands.rs:167-186`, `crates/pasokon/tests/agent/guards.rs:486-531`).

When a call is cancelled (such as a person taking control, a request for a person, a Space operation or daemon close),
the gate gives the release future 400 ms before dropping the call guard; take waits up to 500 ms for noted calls to
leave (`crates/pasokon/src/daemon/gate/run.rs:242-246`, `crates/pasokon/src/daemon/hub/control.rs:71-74`), but that
bound is only for waiting on calls; take can wait longer for a pause or a start
(`crates/pasokon/src/daemon/hub/control.rs:74-120`). If release is cut off, a key or button can stay down while the
person has control: clearing Ups go out only before the next agent input and cover three buttons and four modifiers, no
other keys (`crates/pasokon/src/daemon/desktop/input/hands.rs:82-93`,
`crates/pasokon/src/daemon/desktop/input/hands.rs:112-143`); the reset mark stays set
(`crates/pasokon/tests/agent/input.rs:382-424`, `crates/pasokon/tests/agent/fixes.rs:81-167`).

Desktop tool requests have limits: 15 seconds normally, 20 for `launch_app`, 5 for a normal call's final release, and 10
to connect (`crates/pasokon/src/daemon/desktop/connections.rs:15-31`,
`crates/pasokon/src/daemon/desktop/manage/launch.rs:41-45`, `crates/pasokon/src/daemon/hub/power.rs:25-33`). This is
needed because the daemon uses both raw Cua calls with no client-level timeout and typed helpers with 60 seconds, or ten
minutes for pointer and keyboard input (`crates/pasokon/src/daemon/desktop/input/hands.rs:125-209`,
`crates/pasokon/src/daemon/desktop/look/screen.rs:94`, `crates/pasokon/src/daemon/desktop/look/screen.rs:110`); see
[cua-gotchas](cua-gotchas.md). `Connection::request` wraps every request on a cached connection, turns a timeout into a
fixed error and drops the cached connection (`crates/pasokon/src/daemon/desktop/connections.rs:182-199`). No desktop
tool request is retried: a failed or timed-out change is sent once and answers an error
(`crates/pasokon/tests/agent/fixes.rs:252-314`, `crates/pasokon/tests/agent/fixes.rs:404-452`,
`crates/pasokon/tests/agent/input.rs:484-526`).
