---
summary: Core rules: takeover lease, limits and start gate, Space lookup, saved state, the idle pause and Mac port rules
paths: crates/pasokon-core/src/**, crates/pasokon-core/tests/**, crates/pasokon/src/daemon/gate/run.rs, crates/pasokon/src/daemon/hub/takeover.rs
updated: b37b216
---

# Control and limits

`pasokon-core` holds the pure rules shared by the daemon, CLI, MCP and UI: no Cua, no network and no file system (`crates/pasokon-core/src/lib.rs:1`). The daemon applies them in [daemon-hub](daemon-hub.md); the desktop side is
in [cua-gotchas](cua-gotchas.md).

## The lease

A lease starts owned by `agent` at epoch 1 (`crates/pasokon-core/src/lease/state.rs:25-36`). Every owner change goes through `set_owner`, which bumps the epoch, records `since`, and clears the writer pen and running changes
(`crates/pasokon-core/src/lease/state.rs:73-79`).

| Move | Result |
|---|---|
| `take` from `agent` or `agent_requested_human` | `human`, epoch + 1, returns true (`crates/pasokon-core/src/lease/control.rs:14-22`) |
| `take` from `human` | unchanged, returns false (`crates/pasokon-core/src/lease/control.rs:14-22`) |
| `request_human` from `agent` | `agent_requested_human`, epoch + 1, one waiting request (`crates/pasokon-core/src/lease/control.rs:26-57`) |
| `request_human` from the same agent again | unchanged, same epoch (`crates/pasokon-core/src/lease/control.rs:58-65`) |
| `request_human` from another agent or a person | `human_in_control` (`crates/pasokon-core/src/lease/control.rs:66-76`) |
| `expire` while requested | `human`, epoch + 1, request marked not waiting (`crates/pasokon-core/src/lease/control.rs:81-100`) |
| `expire` while human | stays `human`, same epoch, request marked not waiting (`crates/pasokon-core/src/lease/control.rs:81-100`) |
| `hand_back` with matching epoch | `agent`, epoch + 1; returns the taken request (`crates/pasokon-core/src/lease/control.rs:104-134`) |
| `hand_back` with wrong epoch or owner `agent` | `stale_lease` (`crates/pasokon-core/src/lease/control.rs:119-124`) |

A reason must be non-blank and at most 500 characters; a timeout must be 1,000 to 3,600,000 ms (`crates/pasokon-core/src/lease/control.rs:33-45`). A note must be at most 2,000 characters
(`crates/pasokon-core/src/lease/control.rs:110-131`); blank notes are not stored.

A hand-back note names the agent that requested a person, or any agent when the person took control unasked (`crates/pasokon-core/src/lease/control.rs:125-131`). There are at most 8 notes: a second note for one recipient
replaces the first, and the oldest is dropped (`crates/pasokon-core/src/lease/control.rs:9`,
`crates/pasokon-core/src/lease/control.rs:159-167`). `take_notes` only answers while the owner is `agent`; it returns
notes for that agent and any-agent notes oldest first, keeps notes for other agents, and delivers each note once
(`crates/pasokon-core/src/lease/control.rs:137-152`). `has_note_for` shares the same recipient check and reports whether
a note waits for that agent without taking it, only while the owner is `agent` (`control.rs:154-157`, `control.rs:170-175`).
Notes survive takeovers because `set_owner` does not clear them.

## One agent with the pen

`check_call` requires owner `agent`; otherwise `human_in_control`. A `change` call is refused with `space_busy` when
another agent holds the pen, while reads are allowed (`crates/pasokon-core/src/lease/calls.rs:8-30`). A change records
the writer and increments `running_changes`; `end_change` counts it down only if the agent, epoch and writer still match
(`crates/pasokon-core/src/lease/calls.rs:31-61`). The pen is held while changes run or for 30 seconds after the last
change (`crates/pasokon-core/src/lease/calls.rs:68-74`, `crates/pasokon-core/src/lease/types.rs:7`). Caller input
requires owner `human` and the same epoch (`crates/pasokon-core/src/lease/calls.rs:78-87`).

## A person's run in the pen

`begin_person_run(now) -> Result<u64, CoreError>` admits a person's run while the owner is `agent` and no agent change
is running: another owner is `human_in_control`, a running change is `space_busy` "An agent is working on this computer.
Try again in a moment.". The short hold after an agent's last change does not block it. It takes the writer pen under
the id `pasokon:person` and leaves `last_agent` alone, and `running_changes` counts it so the idle pause waits.
`end_person_run(epoch)` gives the pen back at once, with no hold, when epoch and writer still match. While the run goes
on, an agent change is `space_busy` "A person is setting up this computer's project. Try again in a moment."; reads
still work and the snapshot pen holder is `null`. An agent whose id is `pasokon:person` is `invalid_input` where agent
ids are read (`crates/pasokon-core/src/lease/person.rs`, `calls.rs`, tests in `tests/lease/person.rs`).

## The control number on a call

An agent tool call may carry an optional `epoch` integer in its body (`crates/pasokon/src/daemon/server/agent/request.rs:28-36`). Inside the call gate's loop, under the same hub lock that reads the owner and before waiting, starting an idle Space, or touching the lease or `last_active_at`, an expected epoch that differs from the lease epoch, or a call while the owner is not `agent`, answers `human_in_control` at once (`crates/pasokon/src/daemon/gate/run.rs:68-76`). Every turn checks again, so a call that waited for a busy Space, a start or a person is refused too; without `epoch` nothing changes. The four daemon-side tools `space_list`, `space_info`, `request_human_takeover` and `takeover_status` accept and ignore it. `space_list` and `space_info` entries include `epoch`; `hub.takeover_status` returns `TakeoverAnswer { state, epoch }` using the epoch of the same `evaluate_takeover` read, never read again after the lock, and the three successful takeover JSON answers include `"epoch"` (`crates/pasokon/src/daemon/hub/takeover.rs:66-129`, `crates/pasokon/src/daemon/hub/types.rs:92-97`). The number is not secret and gives no right: a person's input still needs the operator key. See [agent-tools](agent-tools.md) and [daemon-hub](daemon-hub.md).

## A person has control

Core defines `human_wait_s` (default 10, allowed 0 to 60) and `takeover_timeout_s` (default 900, allowed 1 to 3600)
(`crates/pasokon-core/src/limits/settings.rs:15-18`, `crates/pasokon-core/src/limits/settings.rs:29-30`,
`crates/pasokon-core/src/limits/settings.rs:47-53`). The daemon's agent gate waits from the first moment the owner is
not `agent` until `human_wait_s` runs out, then answers `human_in_control`; a value of 0 refuses at once. Time spent
waiting for a person does not use up the agent call's 30-second busy limit
(`crates/pasokon/src/daemon/gate/run.rs:85-110`). `takeover_status` waits at most 45 seconds per call
(`crates/pasokon/src/daemon/hub/takeover.rs:15`, `crates/pasokon/src/daemon/hub/takeover.rs:66-72`).

## Finding a Space

Resolution order is explicit id, then non-empty environment id, then folder
(`crates/pasokon-core/src/registry/resolve.rs:17-32`). An explicit id and a malformed environment id must name a saved
Space and never fall back (`crates/pasokon-core/src/registry/resolve.rs:23-31`,
`crates/pasokon-core/src/registry/resolve.rs:54-61`). A well-formed environment id whose Space is no longer saved is
treated as absent so resolution goes on with the folder, because an agent started before its computer was deleted and
replaced in the same workspace keeps the old `PASOKON_SPACE_ID` while its folder leads to the new Space; a saved
environment id still wins over the folder (`crates/pasokon-core/src/registry/resolve.rs:26-31`). An id is exactly 16
lowercase hex characters (`crates/pasokon-core/src/registry/space_id.rs:18-32`). A folder match needs an absolute bound
path whose path parts are a prefix of the folder's parts; the longest match wins, and `.` is ignored while `..` makes a
path unusable (`crates/pasokon-core/src/registry/resolve.rs:32-51`,
`crates/pasokon-core/src/registry/resolve.rs:75-93`). When the folder part finds nothing, the error is `space_not_found`
with `This workspace has no computer. A person can make one in the Pasokon panel in Orca.`
(`crates/pasokon-core/src/registry/resolve.rs:8-9`, `crates/pasokon-core/src/registry/resolve.rs:64-66`). The daemon
canonicalizes existing paths and rejects a relative agent `cwd` before calling core
(`crates/pasokon/src/daemon/server/paths.rs:3-10`, `crates/pasokon/src/daemon/server/agent/request.rs:61-73`).

## Limits and the start gate

Defaults are `max_running` 3, `memory_mb` 2048, `idle_suspend_minutes` 30, `max_file_bytes` 10 MiB, `sync_max_bytes`
104_857_600 (1_048_576 to 1_073_741_824) and `sync_max_files` 5_000 (1 to 50_000); each has a fixed
allowed range (`crates/pasokon-core/src/limits/settings.rs:23-56`). The daemon validates limits on open and on each
change (`crates/pasokon/src/daemon/hub/reconcile.rs:26`, `crates/pasokon/src/daemon/hub/settings.rs:22-44`).

`StartGate::reserve` refuses a second reservation for one id (`space_busy`), a Space already running (`invalid_input`),
and a start when live running Spaces plus reservations reach `max_running` (`space_limit_reached`)
(`crates/pasokon-core/src/limits/start_gate.rs:60-99`). It reserves the Space's own memory, or `limits.memory_mb` when
unknown (`crates/pasokon-core/src/limits/start_gate.rs:100-105`,
`crates/pasokon-core/src/limits/start_gate.rs:138-140`). A start needs its memory plus `RESERVE_MB` (512), but resuming
a paused Space skips the memory check and reserves 0 because its memory is already in use
(`crates/pasokon-core/src/limits/start_gate.rs:104-107`). With Docker memory known, free memory is Docker total minus
others' use minus active Space memory (counted once per id) minus reservations above what already runs
(`crates/pasokon-core/src/limits/start_gate.rs:10`, `crates/pasokon-core/src/limits/start_gate.rs:106-137`). Without a
memory total the check is skipped. `release` removes the reservation
(`crates/pasokon-core/src/limits/start_gate.rs:145-147`). `check_file_size` refuses a transfer over `max_file_bytes`
with `file_too_large` (`crates/pasokon-core/src/limits/files.rs:7-15`), and `check_project_size` refuses a project over
the sync limits with `sync_too_large` (`crates/pasokon-core/src/project/size.rs`); `parse_manifest` checks `.pasokon.json` with fixed sentences and `manifest_invalid` (`crates/pasokon-core/src/project/manifest.rs`). The hub resolves and reserves Spaces; see
[daemon-hub](daemon-hub.md).

## Activity and the idle pause

`should_pause` is true only when power is `running`, the owner is `agent`, no change is running (a person's run counts
as one), time has not gone back,
and at least `idle_suspend_minutes` have passed since `last_active_at` (`crates/pasokon-core/src/limits/idle.rs:7-23`).
The daemon's one-second timer checks Spaces and spawns a `pause` operation for each one that qualifies and has no
operation or agent call running (`crates/pasokon/src/daemon/timers/tick.rs:14-24`,
`crates/pasokon/src/daemon/timers/tick.rs:99-115`, `crates/pasokon/src/daemon/hub/power.rs:112-159`).

`last_active_at` moves on a successful start, pause, stop, restart or reset that keeps its record
(`crates/pasokon/src/daemon/hub/finish.rs:87-95`), a successful create
(`crates/pasokon/src/daemon/hub/create.rs:180-183`), the end of any admitted agent call, including a cancelled one
(`crates/pasokon/src/daemon/gate/running.rs:51-65`), taking control and handing back
(`crates/pasokon/src/daemon/hub/control.rs:53`, `crates/pasokon/src/daemon/hub/control.rs:147`), and a start of an
already running Space (`crates/pasokon/src/daemon/hub/start.rs:28-33`). A failed automatic pause keeps the last failure
and moves `last_active_at` to now so it is tried again after another idle period
(`crates/pasokon/src/daemon/hub/power.rs:178-187`, `crates/pasokon/tests/daemon/idle_failures.rs:22-72`). The daemon has
no heartbeat route; its viewer input route moves `last_active_at` through `Hub::person_input` while watching does not
([daemon-viewer-and-input](daemon-viewer-and-input.md), [viewer-and-video](viewer-and-video.md)).

## Saved Spaces and reconciliation

Saved state is version 1. `State::load` rejects bad JSON, another version, a key that differs from its record id, or two
Spaces bound to one workspace; `add` trims and checks the name (1 to 80 characters), unique id and unique workspace
binding (`crates/pasokon-core/src/registry/state.rs:8-52`, `crates/pasokon-core/src/registry/state.rs:65-97`). Removing
or syncing workspaces drops the binding and keeps the last workspace name in `removed_workspace`; an incomplete
workspace list never drops a binding (`crates/pasokon-core/src/registry/workspaces.rs:35-97`). A missing raw
`<projectId>::<absolute path>` binding rebinds to the one `identity:` entry with exactly that path when no Space holds
that id yet, even within the same pass, and never the other way round (`crates/pasokon-core/src/registry/workspaces.rs:7-33`).

`reconcile` is pure and changes nothing. It matches each saved Docker Space by exact container name `pasokon-<id>`
against the live runtimes: exactly one is attached, zero or several is missing, and every runtime not attached is an
orphan (`crates/pasokon-core/src/registry/reconcile.rs:33-67`, `crates/pasokon-core/src/registry/space_id.rs:34-43`).
Container names must arrive without Docker's leading `/` (`crates/pasokon-core/src/registry/reconcile.rs:31-33`); the
backend normalizes them (`crates/pasokon/src/backend/cua/owned.rs:46-52`). The hub opens the saved state, lists runtimes
and keeps missing Spaces as failed and extra runtimes as orphans; see [daemon-hub](daemon-hub.md).

The one Mac port rules (range, reserved ports and blocked program names) are in [port-preview](port-preview.md).
