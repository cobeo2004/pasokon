---
summary: What pasokon needs on this Mac, the doctor command, and the panel's update, restart and doctor rows
paths: crates/pasokon/src/doctor/**, crates/pasokon/src/codemode/self_check.rs, plugin/src/worker/sidecar/{supervisor-types,supervisor,update,doctor}.ts, plugin/src/worker/state/health.ts, plugin/src/worker/requests/setup.ts
updated: 5bb8fb9
---

# Setup and doctor

`pasokon doctor [--json]` checks what a computer needs without a running service, a Cua object,
writing a file or starting anything. It ignores `--space`. Its checks are always in this order:
`program` ("pasokon program", always ok with `Version 0.1.0.`), `path` ("pasokon on PATH", the first
regular executable `pasokon` on the absolute PATH folders must have the same device and inode as
`current_exe`, links followed), `service` ("pasokon service", `client::read_info`, its version must
match ours, then one `space_list` call through `DaemonClient` with a 5-second limit), `docker`
("Docker", `connect_docker()` within 9 seconds), `memory` ("Docker memory", only when Docker is ok,
comparing Docker's total against `Limits::default().memory_mb + RESERVE_MB`, as the start gate does), `image` ("Desktop image", only when
Docker is ok; 404 is `optional_missing` with `docker pull <DESKTOP_IMAGE>`), and `scripts` ("Script
engine", `codemode::self_check()` building QuickJS with the script heap and stack limits, without
the bridge or a service call, and evaluating `1 + 1`). Service and Docker checks run together; all
Docker work together stays inside 20 seconds (`crates/pasokon/src/doctor/`, `codemode/self_check.rs`).

Each check has `{id, title, status, detail, command}` with status `ok`, `failed`, `optional_missing`
or `skipped`; details are fixed one-sentence texts and never contain a path, token, port or Docker's
own error text. Plain output labels failed checks `fix`, optional ones `optional`, waits `skipped`
and ok checks `ok`, with each command on an indented `Run: …` line below. `--json` is one line
`{"ok":bool,"checks":[…]}` where `ok` is true when nothing failed; exit is 0 when ok, else 1
(`crates/pasokon/src/doctor/print.rs`).

The worker's setup list reads both Docker rows from `pasokon doctor --json`; the daemon has no new
route. `supervisor.ts` notes the path and `Files.identity` (`dev:ino:size:mtimeMs`) right before each
spawn. `updated()` is true only when the service is ready and `findSidecar` now gives another path or
the same path with another non-null identity; no program or a null identity is false. `update.ts`
asks every 30 s through the injected clock and on ready and `setup.recheck`, telling `main.ts` only
when the answer changes. With sidecar ok and `updateReady`, health's `sidecar` row is failed with
"A new pasokon program is installed. Restart the service to use it. Agents and people working now
are interrupted for a moment." and fix `{kind:'action', label:'Restart service'}`; `health.state`
stays ok. The old wrong-version row carries `MISSING_FIX` and the fixed sentence
(`plugin/src/worker/state/health.ts`).

`setup.run` with `check: 'sidecar'` is accepted only while that action is on the row. `restart()`
works only when ready and returns the same promise to a second caller. In order it marks restarting,
drops the connection, calls `onLost()`, sets sidecar `checking`, then calls `proc.stop()` and waits
for the old child before a new attempt (unless stopped meanwhile). While restarting, no timer,
`recheck()` or `start()` may begin an attempt; a waiting `recheck()` resolves with the new attempt's
outcome. The old run's exit is not a failure, and `stop()` during a restart waits for the old child
and starts nothing afterwards. `sidecar/update.ts` and `sidecar/doctor.ts` expose no file reading
beyond `identity`; `deactivate` stops the update timer and kills a running doctor.

`sidecar/doctor.ts` runs `<the program the supervisor uses> doctor --json` through the injected
spawn with a 25-second limit then SIGTERM, at most 64 KiB of stdout, stderr read and dropped, and
stdin ended. It keeps the `memory` and `image` checks only when the line parses and each has a known
status, a string detail of at most 300 characters without control characters, and a command that is
null or, for `image`, matches `/^docker pull [a-z0-9./:@_-]{1,200}$/`; anything else, including an
old program exiting 2, gives null. It runs on daemon ready, on `setup.recheck` and when a snapshot's
Docker error goes away, one run at a time with one more run for a wish during a run, dropping results
from an earlier service run and never holding up the recheck. Health shows `memory` then `image`
after `docker` only when known and not skipped; null or a Docker error removes them, memory has no
fix and image has the command as `{kind:'command'}`. They never change `health.state`.
