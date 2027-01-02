---
summary: The hub: one operation per Space, the Mac port, state and reconciliation, pause ownership, call gate and close
paths: crates/pasokon/src/backend/mod.rs, crates/pasokon/src/backend/space_backend.rs, crates/pasokon/src/backend/types.rs, crates/pasokon/src/backend/fake/**, crates/pasokon/src/daemon/hub/**, crates/pasokon/src/daemon/gate/**, crates/pasokon/src/daemon/store/**, crates/pasokon/src/daemon/timers/**, crates/pasokon/src/daemon/clock.rs, crates/pasokon/tests/backend/fake*.rs, crates/pasokon/tests/support/contract/**, crates/pasokon/tests/daemon/**
updated: 9140eac
---

# Daemon hub

The hub owns saved Spaces, live backend runtimes, running operations, running agent calls, live project state and the change counter. Its mutable state sits behind one standard mutex; the start gate has its own Tokio mutex because a start holds it across backend calls (`crates/pasokon/src/daemon/hub/state.rs:45-78`). A snapshot is a read-only copy built under the lock
(`crates/pasokon/src/daemon/hub/view.rs:32-115`). Core rules are in [control-and-limits](control-and-limits.md); HTTP
in [daemon-server-and-tools](daemon-server-and-tools.md), and tools and held input in [agent-tools](agent-tools.md).

## One backend trait and a fake

`SpaceBackend` has `kind`, `list`, `memory`, `create`, `cancel_create`, `start`, `pause`, `stop`, `delete`, `connect` and `logs` (`crates/pasokon/src/backend/space_backend.rs:9-72`). The caller runs one operation at a time per Space; the backend does not lock (`crates/pasokon/src/backend/space_backend.rs:11`). `Hub::logs` checks under the lock that the
hub is open and the record exists, releases the lock before awaiting the backend, answers an empty default when a
saved Space's container is missing, and changes no hub state (`crates/pasokon/src/daemon/hub/logs.rs:10-27`). `create` leaves a running Space and refuses an
existing id as `invalid_input` without touching it; `cancel_create` is safe when idle and never deletes a finished
Space, and a cancelled create returns `backend_failed`, "The create was cancelled." (`crates/pasokon/src/backend/space_backend.rs:23-39`).
If its cleanup fails, the hub tries the delete once more; if that fails too, the Space stays as failed with its container
(`crates/pasokon/src/daemon/hub/cancel.rs:84-131`). `start` is a no-op on a running Space; `pause` refuses a stopped
one; `connect` requires a running one (`crates/pasokon/src/backend/space_backend.rs:41-66`).

`DockerBackend` implements it through embedded Cua (`crates/pasokon/src/backend/cua/docker_backend.rs:40-94`). `FakeBackend` is compiled only with the `testing` feature (`crates/pasokon/src/backend/mod.rs:4-5`) and keeps Spaces in memory, records calls, fails the next call of any operation, holds a create at `Creating`, and supplies a dummy client
(`crates/pasokon/src/backend/fake/fake_backend.rs:57-181`, `crates/pasokon/src/backend/fake/controls.rs:12-103`). Create
phases are `preparing`, `pulling`, `creating`, `booting`, `waiting_for_services`, `connecting` and `ready`; unknown
names are ignored and fractions are clamped (`crates/pasokon/src/backend/types.rs:25-84`).

The contract in `crates/pasokon/tests/support/contract/` runs unchanged against the fake (`crates/pasokon/tests/backend/fake.rs:46-50`) and the live Docker backend (`crates/pasokon/tests/live_docker/life.rs:34`). It checks create progress, a second create refused, every power
transition, stop/pause/delete rules, unknown Spaces, and cancel at start and during `Connecting`
(`crates/pasokon/tests/support/contract/rules.rs:12-115`, `crates/pasokon/tests/support/contract/cancel.rs:23-85`).

## One operation per Space

`Operation` is `create`, `start`, `pause`, `stop`, `restart`, `reset` or `delete` (`crates/pasokon/src/daemon/hub/types.rs:10-42`). The `ops` map holds at most one operation per Space; another operation arrives as `space_busy` (`crates/pasokon/src/daemon/hub/start.rs:23-25`, `crates/pasokon/src/daemon/hub/power.rs:69-71`,
`crates/pasokon/tests/daemon/matrix.rs:124-158`). Deleting while creating cancels the create
(`crates/pasokon/src/daemon/hub/delete.rs:19-35`). Restart asks the start gate before stopping, and reset asks it before
deleting, so a refused start leaves the desktop untouched (`crates/pasokon/src/daemon/hub/start.rs:116-133`,
`crates/pasokon/src/daemon/hub/delete.rs:117-136`; PR #10).

Each operation has a serial; completion or gate acceptance applies only when that serial is still current (`crates/pasokon/src/daemon/hub/finish.rs:64-119`, `crates/pasokon/src/daemon/hub/state.rs:145-160`). `op_versions` is bumped when an operation starts, ends or is refused (`crates/pasokon/src/daemon/hub/state.rs:237-240`); it stops a list
that began before an operation from overwriting newer state, and it is the version the desktop client cache watches to
reconnect after a power change (`crates/pasokon/src/daemon/hub/reconcile.rs:86-155`,
`crates/pasokon/src/daemon/desktop/connections.rs:92-109`). Snapshot status chooses `busy` while an operation runs, then
`failed` after a failed operation, then runtime power (with `by_person` on a pause); before the first list it says
Docker could not be checked yet, and after it a saved Space with no runtime says "This desktop is missing. Reset or
delete it." (`crates/pasokon/src/daemon/hub/view.rs:46-71`). `running` counts Spaces whose actual runtime runs, even
while busy or failed (`crates/pasokon/src/daemon/hub/view.rs:38-45`,
`crates/pasokon/tests/daemon/idle_failures.rs:75-110`).

## Saved state and reconciliation

`Store` reads `state.json`: a missing file is empty state; a refused file is renamed to `state.broken-<millis>.json` and the daemon starts empty with `stateSetAside` true; an unreadable file is an error (`crates/pasokon/src/daemon/store/file.rs:51-80`, `crates/pasokon/src/daemon/hub/reconcile.rs:28`,
`crates/pasokon/src/daemon/hub/reconcile.rs:51`). Saves write a synced 0600 temp file and rename it, leaving no temp
file; the previous file survives a failed rename (`crates/pasokon/src/daemon/store/file.rs:83-107`,
`crates/pasokon/tests/daemon/store.rs:39-119`). `commit` writes first and restores memory state on failure
(`crates/pasokon/src/daemon/hub/state.rs:122-129`). A dirty state is saved on the 30-second timer, the timer loop saves
once more before exit, and close saves at its end (`crates/pasokon/src/daemon/timers/tick.rs:90-95`,
`crates/pasokon/src/daemon/timers/tick.rs:99-115`, `crates/pasokon/src/daemon/hub/close.rs:61-62`). Taking control keeps
the in-memory change and reports `saved: false` when the write fails; handing back rolls back and leaves the person in
control (`crates/pasokon/src/daemon/hub/control.rs:50-69`, `crates/pasokon/src/daemon/hub/control.rs:143-152`,
`crates/pasokon/tests/daemon/control.rs:168-202`).

Saved records also carry `synced: Option<Synced>` (workspace binding, time, files, bytes, ready), refreshed by a committed copy, a setup that ran through, `sync_workspaces`, cleared by reset (after its delete worked) and delete, and kept alone when a refused `other_project` commit names another workspace; old files without it
load and the state version stays 1. `Hub::open` loads state, starts the first list in the background and waits at most 5 seconds; if Docker has still not
answered it returns with `backend_error` "Docker is not answering." while the list goes on
(`crates/pasokon/src/daemon/hub/reconcile.rs:16-17`, `crates/pasokon/src/daemon/hub/reconcile.rs:63-83`). Refresh runs
on the 15-second timer (`crates/pasokon/src/daemon/timers/tick.rs:61-88`) and after operations or orphan work
(`crates/pasokon/src/daemon/hub/finish.rs:113-119`, `crates/pasokon/src/daemon/hub/orphans.rs:93-95`). It applies core
reconciliation: one runtime for a saved Docker Space attaches, zero or several is missing, unclaimed runtimes are
orphans (`crates/pasokon/src/daemon/hub/reconcile.rs:94-155`). A runtime whose operation version changed since the list
began, or an orphan whose version changed or that has an operation now, keeps its previous entry so a stale list cannot
undo it; fresh entries take memory from the runtime by id or fall back to `limits.memory_mb`
(`crates/pasokon/src/daemon/hub/reconcile.rs:105-137`, `crates/pasokon/src/daemon/hub/reconcile.rs:158-175`). Orphans
are not deleted automatically: `attach` makes a new saved Space with the id in its name, a fresh lease and no workspace;
`stop_orphan` stops its container and keeps it; `delete_orphan` removes it, and `orphan_ops` refuses a second action on
one runtime (`crates/pasokon/src/daemon/hub/orphans.rs:13-166`, `crates/pasokon/tests/daemon/reconcile.rs:41-57`).

## Whose pause it is

`SpaceRecord.paused_by_person` separates a person's pause from an idle pause (`crates/pasokon-core/src/registry/record.rs:42-67`). `pause(id, true)` sets and saves the flag before asking the
backend; an idle pause passes false and leaves it alone (`crates/pasokon/src/daemon/hub/power.rs:58-99`,
`crates/pasokon/src/daemon/hub/power.rs:112-159`). If a person's pause errors, the hub refreshes: a failed list keeps
flag and error; a listed pause succeeds; a still-running desktop restores the earlier flag
(`crates/pasokon/src/daemon/hub/power.rs:161-207`, `crates/pasokon/src/daemon/hub/finish.rs:174-190`,
`crates/pasokon/tests/daemon/pause_outcome.rs:33-135`). Any successful operation other than `pause` clears the flag
(`crates/pasokon/src/daemon/hub/finish.rs:86-98`). A failed automatic pause records no new failure, keeps an earlier one
and moves the idle clock so it is retried later (`crates/pasokon/src/daemon/hub/power.rs:178-187`,
`crates/pasokon/tests/daemon/idle_failures.rs:22-72`). An agent call on an idle-paused Space starts it once; on a
person-paused Space it gets `space_not_running` with "A person paused this desktop."
(`crates/pasokon/src/daemon/gate/run.rs:126-139`, `crates/pasokon/tests/daemon/idle.rs:101-148`). Taking control of a
paused Space makes the person owner first, waits for calls to release and for a pause/start in progress, then starts the
Space; a refused start is reported as `startError` without hiding the lease
(`crates/pasokon/src/daemon/hub/control.rs:20-129`, `crates/pasokon/tests/server/routes_control.rs:80-109`). The
snapshot carries `by_person`; the wire shape calls it `suspended` with `why` `person` or `idle`
(`crates/pasokon/src/daemon/server/wire/snapshot.rs:121-126`).

## Long waits and the change counter

The hub's `changes` watch channel starts at 0 (`crates/pasokon/src/daemon/hub/state.rs:77`, `crates/pasokon/src/daemon/hub/reconcile.rs:30`) and `bump()` raises it
(`crates/pasokon/src/daemon/hub/state.rs:102-105`). `changed(after)` waits on the watch channel, returns at once if the
counter is already newer, and returns the current value if the sender is gone
(`crates/pasokon/src/daemon/hub/state.rs:215-226`). The operator snapshot long poll, takeover status waits and close
subscribe to it (`crates/pasokon/src/daemon/server/operator/snapshot.rs:25-39`,
`crates/pasokon/src/daemon/hub/takeover.rs:73-120`, `crates/pasokon/src/daemon/hub/close.rs:42-59`).

## Project state, jobs and watchers

`Inner.projects: BTreeMap<SpaceId, ProjectLive>` holds the live project state of each computer: manifest view, current job (step and progress), its cancel token and who cancelled, server view, last failure and output. It is not saved;
the saved `synced` lives in `SpaceRecord`. One job is registered right after the busy guard and gate admission and
removed by a guard on every end; copy progress bumps at most twice a second while a step change bumps at once. The
commit task of a sync reports its own success or failure so a Take Control during the last step still records the
copy; reset and delete clear everything of the computer and its Mac port, stop and restart clear the server view and drop the Mac port where power becomes Stopped, and the snapshot shows `server` null unless the computer is Running or Paused. Each job carries its serial; step, progress, commit and a job's server view apply only while that job serial is current, and only a new job or a clear raises the job serial. The server has its own serial: a stop or restart raises it without raising the job serial, so a late commit still records itself, the server watcher captures both serials when scheduling and drops an answer if either changed, and the person's stop and the agent stop tool also raise the server serial. The file and server watchers (`daemon/project_watch/`, started and ended with the server) update views without bumping when nothing changed, and the server watcher does not touch `last_active_at`, so it never keeps a computer from its idle pause. Details are in [project-setup-service](project-setup-service.md).

## What close waits for

`Hub::close(limit)` marks the hub closing, so new work is refused with `daemon_not_running` ("pasokon is closing."); hand back is still allowed (`crates/pasokon/src/daemon/hub/close.rs:19-35`,
`crates/pasokon/src/daemon/hub/state.rs:229-235`, `crates/pasokon/src/daemon/hub/control.rs:132-156`). It marks every
running call with that error, cancels its token, and starts `cancel_create` for every running create
(`crates/pasokon/src/daemon/hub/close.rs:20-41`). It waits until `ops`, `calls` and `orphan_ops` are empty or `limit`
passes, then saves state (`crates/pasokon/src/daemon/hub/close.rs:42-62`). It does not wait for periodic refresh;
process shutdown bounds runtime threads at 1 second (`crates/pasokon/src/daemon/process/run.rs:72-80`). Close ends calls
waiting for a person or takeover at once, and hand back during closing keeps its note
(`crates/pasokon/tests/daemon/close_waiters.rs:14-142`).

## The agent call gate

Every desktop read, change and input tool runs through `Hub::run_call` or `Hub::run_call_with_release` (`crates/pasokon/src/daemon/desktop/call.rs:30-194`), which takes an `Actor` (`Agent(AgentRef)` or `Person`). A
person's run is admitted like an agent call while the owner is `agent`, never waits for a hand back (its expected
epoch is the current one), starts an idle-paused Space like an agent and gets `space_not_running` for a person-paused
one; `begin_person_run` takes the pen under `pasokon:person` without touching `last_agent` or the hold, and
`end_person_run` gives it back at once. While it runs, an agent change is `space_busy` "A person is setting up this
computer's project. Try again in a moment." while reads work, the snapshot pen holder is `null`, and an agent id
`pasokon:person` is `invalid_input`. If the person's run came from a project route, Take Control makes the person's
job's failure `human_in_control`; an agent's job keeps no failure (`crates/pasokon/src/daemon/gate/`, [control-and-limits](control-and-limits.md)). The four daemon-side tools (`space_list`, `space_info`,
`request_human_takeover`, `takeover_status`) do not pass this gate; they accept and ignore an expected epoch, read a snapshot or call hub methods directly (`crates/pasokon/src/daemon/server/agent/spaces.rs:31-56`, `crates/pasokon/src/daemon/server/agent/takeover.rs:29-120`).
Inside the gate, closing returns `daemon_not_running`; an expected epoch that is stale or not owned by an agent returns `human_in_control` at once; a person or pending request waits up to `human_wait_s`; a delete
returns `space_not_found`; another operation waits up to 30 seconds of busy time; a stopped Space returns
`space_not_running`; a paused Space starts once when it is not a person's pause; and a running Space passes
`lease.check_call` for the read/change pen rules (`crates/pasokon/src/daemon/gate/run.rs:67-217`). Admission registers a
`RunningCall` and returns a cancellation token; work is raced against it. A drop guard always removes the call, ends a
change when it was one, updates `last_active_at` and bumps the counter (`crates/pasokon/src/daemon/gate/run.rs:207-239`,
`crates/pasokon/src/daemon/gate/running.rs:51-66`). A cancelled call's error is the stored reason, falling back to
`space_not_running` "The call was cancelled." (`crates/pasokon/src/daemon/gate/running.rs:131-154`). The idle-start wait
and busy limit share one 30-second deadline; time a person has control is added back
(`crates/pasokon/tests/daemon/busy_limit.rs:27-111`).

A Space's one Mac port rules, state and lifecycle are in [port-preview](port-preview.md). The hub reads the open entry in
`Hub::host_port(id)`, which `project_status` answers as `hostPort`; the snapshot carries it too.
