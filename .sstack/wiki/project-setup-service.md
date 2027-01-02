---
summary: The .pasokon.json file, project setup and start, the dev server, ready checks, limits and errors
paths: crates/pasokon-core/src/project/manifest.rs, crates/pasokon-core/src/project/ready_url.rs, crates/pasokon-core/tests/project/manifest.rs, crates/pasokon/src/daemon/desktop/project/**, crates/pasokon/src/daemon/project_watch/**, crates/pasokon/src/daemon/hub/project*.rs, crates/pasokon/src/daemon/server/operator/project.rs, crates/pasokon/src/daemon/server/wire/project.rs, crates/pasokon/src/daemon/server/agent/tools/project.rs, crates/pasokon/src/cli/args/project.rs, crates/pasokon/src/cli/request/project.rs, crates/pasokon/src/client/limit.rs, crates/pasokon/tests/agent/project/**, crates/pasokon/tests/live_docker/project_setup.rs
updated: 6de810a
---

# Project setup in the service

The project section in the UI is in [project-setup](project-setup.md). On top of [project sync](project-sync.md), a `.pasokon.json` tells the daemon how to set the project up and run its server in the computer. Four agent tools sit beside `project_sync` in the `project` category, in order: `project_setup` (Change), `project_start` (Change), `project_status` (Read), `project_stop` (Change). The CLI is `pasokon project setup|start|status|stop`, each sending `{}`; all five take `{}` only, else `invalid_input`. Clients get `project_setup` 2400 s, `project_start` 300 s, `project_status`/`project_stop` 180 s and `project_sync` 720 s (`client/limit.rs`). A person uses
`POST /v1/operator/spaces/{id}/project/run` and `GET .../project/output`; every snapshot Space has a `project` object,
jobs are registered in the hub with failure and output, and two watchers keep manifest and server views fresh. Agent
results stay as they are.

## The file and its parser

`crates/pasokon-core/src/project/manifest.rs` is a pure parser over `serde_json::Value` (no file access, no new dependency): `parse_manifest(bytes) -> Result<Manifest, Vec<String>>` reports at most five plain sentences, in field order, and never repeats a value from the file (only a cleaned field name). A command is 1 to 4096 characters, not only
white space and without NUL; an unknown field name is cut to 40 characters and control or non-printable characters
become `?`.

| Field | Rule |
|---|---|
| `$schema` | text; another type is `$schema must be text.`; otherwise ignored |
| `setup` | one command, or a list of 1 to 10 commands |
| `start` | one command |
| `readyUrl` | needs `start`; `http://` or `https://` in any case, then `localhost` in any case or `127.0.0.1`, optional `:port` 1 to 65535 (digits only), then nothing, `/...` or `?...`; at most 2048 printable ASCII characters without spaces, `#`, `@` or `\`; path holds path and query and begins with `/` |
| `previewPort` | whole number 1024 to 49151 |
| `credentials` | list of at most 20 different names, each 1 to 64 of `A-Z a-z 0-9 . _ -` and inner spaces |
| anything else | `<name> is not a known field.` |

Files named `.env` or `.env.*` are never copied, `.env.example` included, so a setup command cannot use them.

`ReadyUrl { https, host, port, path }` has `text()` writing the address back with default port (80 or 443) left out. `Manifest`'s `Debug` hides commands, the start line and credentials. `MAX_MANIFEST_BYTES` is 65,536. `ErrorCode::ManifestInvalid` is `manifest_invalid` and HTTP 400 (`daemon/log.rs::code_name`, `daemon/server/error.rs`).

## Reading the file, whose workspace and `holds`

`manifest_file.rs` reads `.pasokon.json` at the workspace top in `spawn_blocking` through `host_dir::open_file` (never a link): missing is `None`; a folder, link or file over 64 KiB is `manifest_invalid` "The .pasokon.json of this project
could not be read."; bad JSON is `manifest_invalid` "`.pasokon.json is not valid: `" plus the sentences joined by
spaces. Nothing is copied when the manifest is missing or wrong.

A computer with a bound workspace uses that one for everybody. Without one (also remote) an agent may sync, set up and start only the workspace saved in `synced`, which a person put there; before that it answers `path_not_allowed` "This
computer has no workspace yet. Ask the person to press Sync in Pasokon.". Standalone person routes: `sync` takes any;
`setup` takes the saved one, or any when nothing was synced (another is refused at once with the replacement sentence);
a bound computer takes only its own workspace id, else `invalid_input` "This computer belongs to another workspace.".

**Setup never replaces another project.** `begin` and `commit` take `"replace": bool`, true for sync, false for setup (including setup's sync). With false, a marker whose `source` is neither empty nor ours ends with `other_project`
before anything is made or removed; an empty `/workspace` is fine and `commit` checks again after its lock. A refused `other_project` commit changes nothing: the saved copy of another workspace stays, while a copy naming our workspace becomes null. Code `sync_failed`: for a person "This computer holds another project. Press Sync to replace it.", for an agent "This
computer holds another project. Use project_sync to replace it.".

Start needs our project there: the guest's `holds {source}` step looks at the marker without links and answers `{"holds": "ours" | "other" | "nothing"}`; `done` with our source is `ours`, another non-empty source `other`, and a
missing/invalid/`applying`/empty marker `nothing`. `other` gives the sentence above; `nothing` gives `sync_failed`
"The project was not copied yet. Use project_setup." for an agent and "Press Sync first." for a person. It replaced
the three `stat_with` checks.

## Steps, setup, start, server and ready

`busy.rs` is the one lock per computer for sync, setup, start and stop; a second job gets `space_busy`. A sync's commit task holds a clone of the `Arc<busy::Guard>` while the rest holds its own; `sync.rs` exposes `sync_with(SyncJob)` for
setup. One job is registered in the hub right after the busy guard and gate admission, for agents and the person, and
removed by a guard on every end. `project_setup` resolves Space, workspace, root and busy guard, reads the manifest (no
file: `manifest_invalid` "This project has no .pasokon.json, so there is nothing to set up. project_sync copies it
without one."), then syncs. Each setup command runs under `/bin/sh -c` in `/workspace`, 600 s each and 1200 s total,
keeping 16 KiB of each stream; the first non-zero command stops setup. With `start` it stops the old server, starts the
new and waits for ready; not ready stops it. Without `start` an old server is stopped too. A setup that ran through
sets `ready` true. `project_start` requires a `start` (else `manifest_invalid` "`.pasokon.json` has no start
command."), checks `holds` and runs only start. Both run in `call.change_with_release_ctx(id, Turn::Skip, ...)`. A
failed command or server is an answer, not an error: `{ ok, failed: 'setup' | 'server' | null, sync, commands, server,
output, truncated, missingCredentials }`; `output` is the failed command's stdout then stderr or the failed server's
output (null when ok) and never command text; `commands` entries are `{ index, exitCode, signal, timedOut, seconds }`;
`server` is `{ state, url, exitCode } | null`; `missingCredentials` names the manifest's `credentials`.

`server.rs` uses tag `pasokon-dev-server`; Cua reuses a tag after its process exited and refuses it while one runs. Start runs `Command::shell(start)` in `/workspace`, no timeout, `kill_on_disconnect` false, scrollback 262,144 bytes,
stdin closed, through `command::start::run`. Find lists processes including exited ones and takes the first with this
tag (newest first): `State { running, exit_code }`. Stop, when running, sends `Term`, asks find every 200 ms for 5 s,
then `Kill` for 2 s more, else `desktop_failed`; it answers whether one ran. Output attaches with
`Replay::LastBytes(16_384)`, reads until `output_end_offset` or `Exit`, at most 3 s, into one `Captured`, then detaches;
reading never kills. The computer's text is untrusted, bounded and never reaches a log or error.

With `readyUrl`, `ready.rs` runs `python3 -I -c ready.py` through `runner::run_raw` with the step stop handle and a 130 s runner timeout; it reads `{https, host, port, path, seconds = 120}` and tries every 500 ms with `http.client`,
5 s timeout, `GET`, no redirects/proxy, accepting the desktop's loopback certificate for https; any status below 500
is ready, it prints only `{"ready":true}`/`{"ready":false}`, and the page is never kept. Meanwhile `server::find` runs
every second; an exited server stops the ready program, and after the wait the launch rechecks the server is running
and the caller is still there before calling it ready. Without `readyUrl` the server is ready when it still runs 3 s
after start.

## Jobs, failure, output and the saved copy

Steps are `checking` (until packing starts, and manifest reading), `copying` with `done` files of `total` files to send counted per finished part, `setup`, `starting`; no files to send skips `copying`. A new job clears failure and output.
A failure keeps: errors' code and message; `manifest_invalid` from the file's rules as "The .pasokon.json of this
project is not valid." with parser sentences in `details`, other details empty; `setup_failed` with "Setup command 2
of 3 failed with exit code 1." / "... was ended by a signal." / "... took too long and was stopped."; `server_failed`
with "The server stopped with exit code 1." / "The server stopped." / "The server did not answer at its ready address
within 2 minutes.". `output` keeps the answer's output split into lines as private data and `truncated`, only for
`setup_failed` and `server_failed`; those codes exist only as text in `failure`, not as `ErrorCode`. Cancel, a caller
that went away and Take Control of an agent's job keep no failure; an error before registration (busy, human in
control, unknown computer) is only the answer.

Each job has its own token, a child of the caller's token, used wherever the caller's token was used; a person's cancel cancels it and an agent whose job was cancelled gets `backend_failed` "A person cancelled this run.". Cancel during
the last commit step is too late: the commit task has no job token and finishes and records the copy. Take Control
cancels the gate call and stops the running step and server through their stop handles; a person's job records
`human_in_control` with its message, an agent's job none. It also carries its job serial in `JobAccess`, `Job` and `SyncJob`: step, copy progress, setup success, commit results and a job's server view apply only while that job serial is current, and only a new job or a clear raises it, so cancel or Take Control does not stop a late commit from being recorded (a new job cannot begin while the commit holds the busy place). The server has its own serial: a stop or restart raises it without raising the job serial, a job's server view applies while its job serial is current, and the watcher requires both unchanged. Once the server is ready nothing of the job stops it.

Saved in `SpaceRecord` is `synced: Option<Synced>` (workspace binding, time, files, bytes, ready); old files load, version stays 1 and old shape rules apply. The commit task reports its own success or failure, so Take Control during
step 6 still records the copy: success sets it and keeps `ready` only for the same workspace with nothing changed or
removed; a failed commit of another workspace clears `synced`, of the same only sets `ready` false. Setup success sets `ready` true; reset clears everything after its delete worked (a failed delete keeps the state) and closes the Mac port, delete removes it and closes the Mac port, stop and restart close the Mac port and clear the server view at the power change, and `sync_workspaces` refreshes the synced workspace's name and path. Every change bumps the change number, except copy progress (at most twice a
second; a step change at once).

## The hub state, snapshot, watchers and person routes

`Inner.projects: BTreeMap<SpaceId, ProjectLive>` is never saved: manifest view (`None` unknown, `Invalid(details)`, `Ok { preview_port, start }`), job view, cancel token and who cancelled, server view, failure and output. The snapshot's
`project` is always an object exactly the contract's `Project` without `port`: `synced` (workspace id and name only,
no path), `manifest`, `job` (step, by, startedAt, done, total), `ready`, `server` (state, url; null unless the computer is Running or Paused), `failure` (code,
message, details, output bool). Debug of new types holding private text prints `[private]`.

`daemon/project_watch/` starts with the server and ends with its shutdown token. Every 2 s the file watcher looks at `.pasokon.json` of each computer with a known workspace (binding else synced) through `manifest_file`, reading it again
only when size, change time or inode differ; without a known one manifest is null. Checks run in `spawn_blocking`, one
round at a time with a 5 s limit; results apply as they finish, a hanging or gone folder keeps its last view and never
holds up another, and an unchanged view never bumps. Every 5 s (remote 15 s) the server watcher checks each Running
computer with `synced`, no operation and no job using `server::find` in its own task with a 3 s limit, never two for
one computer; it remembers the job and server serials when scheduling and drops an answer if either changed, an error keeps the last state, `url` is the current file's ready address, and nothing touches `last_active_at` or stops an idle pause. The person's stop and the agent stop tool also raise the server serial. After a service start it finds a server that still runs; a server that exits
by itself becomes `exited`.

`project_status` is a read with no busy guard: `{ manifest: 'none' | 'ok' | 'invalid', details, previewPort, hostPort, server, output, truncated }`, with the server's output end (16 KiB, `''` without one), reading the bound workspace's manifest
or the saved synced one's. `hostPort` is the open port of the person's Mac or null, read from the hub's port map; the tool description says "Show the project's manifest, server, output and hostPort, a Mac port a person opened: use localhost:<port>", and agents get no way to open one. `project_stop` is a change holding the busy guard, answers `{ stopped }` and updates the
live server view. `POST /v1/operator/spaces/{id}/project/run` (operator token only) takes strict `{ op:
sync|setup|start|stop|cancel|dismiss, workspace: { id, name, path } | null }`; workspace is needed for sync/setup and
must be null for the others, else `invalid_input`, and resolves like other workspace bodies. `sync`/`setup`/`start`
run in their own task and answer `{}` once let in, the error if refused before, or `{}` after 4 s when neither is
known yet (a paused computer that starts); later state is in the snapshot. A run refused before registration after the route stopped waiting records its error as the snapshot failure for a person; a route that still listened just gets the error and no failure is set. `stop` bypasses the gate so it works while
a person has control: Running with no operation (`space_not_running`, `space_busy`), busy guard (`space_busy` during
a job), then `server::stop` within 10 s. `cancel` cancels the running job whoever started it and `dismiss` clears
failure and output; both are ok without one and work always. `GET .../project/output` answers `{ lines, truncated }`
of the last failed setup or server run, else empty.

## Privacy and tests

Commands, output, URLs, paths, workspace names, field names, file contents and credential names never reach a log; `tests/agent/project/privacy.rs` covers person runs, failure, output and watchers, and new types hide private text
behind `[private]` in `Debug`. Core manifest tests cover every field rule, order, cleaning and privacy;
`guest_replace.rs` covers `replace` and `holds` directly. Service tests use the fake desktop for setup with a real
Python server, failed/timed-out commands, ready shapes, Take Control, caller-gone, manifests, status, stop, hostile
answers and bounded output, and in `routes.rs`, `person_run.rs`, `failure.rs`, `person_cancel.rs`, `replace.rs`,
`watchers.rs`, `lifecycle.rs`, `fixes.rs`, `fixes_watch.rs` and `fixes_runs.rs` for routes, steps and progress,
failures and output, cancel and Take Control, other-project rules, watchers, ready, reset/delete/stop/close during a
job and the post-review fixes. Limits are patient, at most four shared tests run at once, and tests about a limit
running out run alone on short limits (`set_project_test_limits`, `tests/agent/project/limits_guard.rs`). The ignored
`tests/live_docker/project_setup.rs` runs setup, ready, status, a second setup
and stop, and through the person routes: sync, setup, ready, killing the server from inside, snapshot exited, start
and stop. See [project-sync](project-sync.md), [agent-tools](agent-tools.md), [cli-and-client](cli-and-client.md),
[control-and-limits](control-and-limits.md), [daemon-hub](daemon-hub.md) and [cua-gotchas](cua-gotchas.md).
