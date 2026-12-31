---
summary: The daemon process, its two HTTP doors, request checks and safe errors
paths: crates/pasokon/src/daemon/auth/**, crates/pasokon/src/daemon/log.rs, crates/pasokon/src/daemon/process/**, crates/pasokon/src/daemon/server/body.rs, crates/pasokon/src/daemon/server/error.rs, crates/pasokon/src/daemon/server/guard.rs, crates/pasokon/src/daemon/server/operator/**, crates/pasokon/src/daemon/server/paths.rs, crates/pasokon/src/daemon/server/router.rs, crates/pasokon/src/daemon/server/wire/**, crates/pasokon/tests/process/**, crates/pasokon/tests/server/**
updated: 470b623
---

# Daemon, server and agent tools

The `pasokon daemon` process starts the [hub](daemon-hub.md) and serves it on loopback for two callers. Core rules are
in [control-and-limits](control-and-limits.md); Cua behaviour is in [cua-gotchas](cua-gotchas.md); the agent tool route,
its cached connection, input, commands and desktop files are in [agent-tools](agent-tools.md).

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
(`crates/pasokon/src/daemon/server/router.rs:106-112`, `crates/pasokon/src/daemon/server/router.rs:203-234`). Each start
makes two new random 32-byte tokens (64 lowercase hex): the operator token is handed out only on the stdout ready line,
and the agent token only in the 0600 `daemon.json` (`crates/pasokon/src/daemon/auth/tokens.rs:6-24`,
`crates/pasokon/src/daemon/process/run.rs:92-107`). Tokens are compared in constant time and never logged
(`crates/pasokon/src/daemon/auth/tokens.rs:31-34`, `crates/pasokon/src/daemon/log.rs:44-63`).

Every registered route is behind its group's guard: exactly one `Host` header equal to `127.0.0.1:<port>`, no `Origin`
header, and exactly one `Authorization: Bearer <token>` matching that group's key
(`crates/pasokon/src/daemon/server/guard.rs:18-52`). A wrong Host or any Origin is 403; a missing, wrong or other
group's token is 401 (`crates/pasokon/tests/server/guard.rs:12-178`). An unknown path answers 404 `{}` even without a
key, and is logged as refused 404 (`crates/pasokon/src/daemon/server/router.rs:219-231`,
`crates/pasokon/src/daemon/server/router.rs:244-252`, `crates/pasokon/tests/server/guard.rs:223-247`). A wrong method on
a real route passes the guard first: 403 without the right Host or with an Origin, 401 without that group's key, and 404
`{}` only with the right key (`crates/pasokon/src/daemon/server/router.rs:203-234`).

Bodies are capped at 256 KiB on every route except the agent tool route, which takes 6 MiB + 256 KiB, and a body over
the limit is 413 `file_too_large`; bad JSON is 400 `invalid_input` "The request is not valid."
(`crates/pasokon/src/daemon/server/body.rs:13-14`, `body.rs:19-57`). The agent key guard runs before the tool body is
read (`crates/pasokon/src/daemon/server/router.rs:216-221`). Path Space ids must be 16 lowercase hex, `waitMs` at most
30,000, and unknown or duplicate query keys are refused (`crates/pasokon/src/daemon/server/body.rs:59-91`,
`crates/pasokon/src/daemon/server/operator/snapshot.rs:41-74`). Agent ids are 1 to 128 of letters, digits, `.`, `_`,
`-`; labels 1 to 80 with no control characters (`crates/pasokon/src/daemon/server/agent/request.rs:112-127`). Every
response carries `Cache-Control: no-store` (`crates/pasokon/src/daemon/server/router.rs:232`,
`router.rs:236-242`).

## Errors without private text

Cua, Docker and desktop client errors map to fixed sentences; none of Cua's or Docker's own text reaches a client
(`crates/pasokon/src/backend/cua/errors.rs:16-86`, `crates/pasokon/src/daemon/desktop/errors.rs:6-111`). Core messages
are safe, though some carry limits or memory numbers (`crates/pasokon-core/src/shared/error.rs:40-57`,
`crates/pasokon-core/src/limits/start_gate.rs:97`, `crates/pasokon-core/src/limits/start_gate.rs:134`); the HTTP error
envelope falls back to a fixed sentence if serialization fails (`crates/pasokon/src/daemon/server/error.rs:14-15`). Logs
take only an event name and a typed detail: an error code, a Space id or an HTTP status
(`crates/pasokon/src/daemon/log.rs:33-37`, `crates/pasokon/src/daemon/log.rs:44-63`), never a name, path, note, reason,
token or typed text. `Private` hides its value in `Debug` (`crates/pasokon-core/src/shared/private.rs:23-26`); workspace
paths and loaded state are also hidden from debug output (`crates/pasokon/src/daemon/hub/types.rs:137-145`,
`crates/pasokon/src/daemon/store/file.rs:22-29`). Privacy tests cover leaks of reasons, notes, paths, secrets and tokens
(`crates/pasokon/tests/daemon/privacy.rs:8-59`, `crates/pasokon/tests/agent/privacy.rs:12-251`,
`crates/pasokon/tests/process/startup.rs:118-122`).

## Agent tools

The tool route, cached connection, input turn, held input, time limits, commands and desktop files are in
[agent-tools](agent-tools.md); the request checks and errors above apply to it as they do to the operator route.
