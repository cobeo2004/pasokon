---
summary: The .pasokon.json file, project setup and start, the dev server, ready checks, limits and errors
paths: crates/pasokon-core/src/project/manifest.rs, crates/pasokon-core/src/project/ready_url.rs, crates/pasokon-core/tests/project/manifest.rs, crates/pasokon/src/daemon/desktop/project/**, crates/pasokon/src/daemon/server/agent/tools/project.rs, crates/pasokon/src/cli/args/project.rs, crates/pasokon/src/cli/request/project.rs, crates/pasokon/src/client/limit.rs, crates/pasokon/tests/agent/project/**, crates/pasokon/tests/live_docker/project_setup.rs
updated: 04fbc60
---

# Project setup in the service

The project section in the UI is in [project-setup](project-setup.md).

On top of [project sync](project-sync.md), a workspace can carry a `.pasokon.json` that tells the daemon how to set the project up and run its server inside the computer. Four agent tools sit beside
`project_sync` in the `project` category, in table order: `project_setup` (Change),
`project_start` (Change), `project_status` (Read) and `project_stop` (Change). The CLI is
`pasokon project setup|start|status|stop`, each sending an empty object. All five take `{}` only;
unknown fields are `invalid_input`. Clients get `project_setup` 2400 s, `project_start` 300 s, `project_status` and `project_stop` 180 s and `project_sync` 720 s (`client/limit.rs`).

## The file and its parser

`crates/pasokon-core/src/project/manifest.rs` is a pure parser over `serde_json::Value` (no file
access, no new dependency): `parse_manifest(bytes) -> Result<Manifest, Vec<String>>` reports at
most five plain sentences, in field order, and never repeats a value from the file (only a cleaned
field name). A command is 1 to 4096 characters, not only white space and without NUL; a name of an
unknown field is cut to 40 characters and control or non-printable characters become `?`.

```json
{
  "$schema": "https://example.test/pasokon.json",
  "setup": ["npm install", "npm run build"],
  "start": "npm run dev",
  "readyUrl": "http://localhost:5173/app?x=1",
  "previewPort": 4173,
  "credentials": ["API_TOKEN"]
}
```

| Field | Rule |
|---|---|
| `$schema` | text; another type is `$schema must be text.`; otherwise ignored |
| `setup` | one command, or a list of 1 to 10 commands |
| `start` | one command |
| `readyUrl` | needs `start`; `http://` or `https://` in any case, then `localhost` in any case or `127.0.0.1`, optional `:port` 1 to 65535 (digits only), then nothing, `/...` or `?...`; at most 2048 printable ASCII characters without spaces, `#`, `@` or `\`; path holds path and query and begins with `/` |
| `previewPort` | whole number 1024 to 49151 |
| `credentials` | list of at most 20 different names, each 1 to 64 of `A-Z a-z 0-9 . _ -` and inner spaces |
| anything else | `<name> is not a known field.` |

Files named `.env` or `.env.*` are never copied, `.env.example` included, so a setup command can't use them.

`ReadyUrl { https, host, port, path }` has `text()` which writes the address back with the default port (80 or 443) left out. `Manifest`'s `Debug` hides commands, the start line and credentials.
`MAX_MANIFEST_BYTES` is 65,536. `ErrorCode::ManifestInvalid` is `manifest_invalid` and HTTP 400
(`daemon/log.rs::code_name`, `daemon/server/error.rs`).

## Reading the file and the synced marker

`crates/pasokon/src/daemon/desktop/project/manifest_file.rs` reads `.pasokon.json` at the top of the
workspace on this Mac inside `spawn_blocking`, through `host_dir::open_file` (never a link, never a
second way to open files). No file (`file_not_found`, `InvalidInput`) is `None`. A folder, a link
or a file over 64 KiB is `manifest_invalid` "The .pasokon.json of this project could not be read.";
invalid JSON is `manifest_invalid` "`.pasokon.json is not valid: `" followed by the sentences joined
by spaces. Nothing is copied when the manifest is missing or wrong.

Nothing our code does in the computer goes through a link: `project_start` asks the computer with
`stat_with(..., true, ...)` (no-follow) that `/workspace` and `/workspace/.pasokon` are folders and
`/workspace/.pasokon/synced.json` is a regular file. Not synced answers `sync_failed` "The project
was not copied yet. Use project_setup.".

## Steps

`busy.rs` is still the one lock per computer for sync, setup, start and stop; a second job gets
`space_busy`. A sync's commit task holds a clone of the `Arc<busy::Guard>` while the rest of the
job holds its own, and the slot is free when both are gone. `sync.rs` exposes `sync_with(SyncJob)`
so setup can run a sync with its already held guard, connection, stop handle and tokens.

`project_setup` resolves the Space, workspace folder and busy guard as `project_sync` does, reads
the manifest (no file: `manifest_invalid` "This project has no .pasokon.json, so there is nothing to
set up. project_sync copies it without one."), then syncs. Each setup command runs under `/bin/sh
-c` with cwd `/workspace`, 600 s each and 1200 s for all together, keeping 16 KiB of each end of
each stream; the first command that does not end with exit code 0 stops the setup. With `start` it
stops a running server, starts the new one and waits for ready; not ready stops the server. Without
`start` a server left from before is stopped too, because the project was set up anew.

`project_start` reads the manifest, requires a `start` (else `manifest_invalid` "`.pasokon.json` has
no start command."), checks the synced marker and runs only the start step.

Both run in `call.change_with_release_ctx(id, Turn::Skip, ...)`. A failed command or server is an
answer, not an error: `{ ok, failed: 'setup' | 'server' | null, sync, commands, server, output,
truncated, missingCredentials }`. `sync` is the `project_sync` answer, or null for `project_start`.
`commands` entries are `{ index, exitCode, signal, timedOut, seconds }`; `server` is `{ state:
'running' | 'exited', url, exitCode } | null`; `output` is the failed command's stdout then stderr or
the failed server's output (`null` when ok) and is never the command text; `truncated` says bytes
were left out; `missingCredentials` is the manifest's `credentials` names.

## The server's life

`crates/pasokon/src/daemon/desktop/project/server.rs` uses one fixed tag, `pasokon-dev-server`; Cua
lets a tag be reused after its process exited and refuses it while one runs. Start runs
`Command::shell(start)` in `/workspace`, no timeout, `kill_on_disconnect` false, scrollback 262,144
bytes, stdin closed, through `command::start::run`, so a cancel during the start kills it while the
start still holds the busy guard. Find lists processes including exited ones within the request
limit and takes the first entry with exactly this tag (newest first): `State { running, exit_code
}`. Stop, when one is running, sends `Term` to the tag group, asks find every 200 ms for up to 5 s,
then sends `Kill` and asks for up to 2 s more, else answers `desktop_failed`; Cua forgets a tag's
group once its shell has ended, so `sweep.rs` then ends the rest of the group; it answers whether
anything was running. Output attaches to the tag with `Replay::FromOffset`, 16 KiB before the end
that find gave, reads until the handle's offset reaches that end or `Exit`, at most 3 s, into one
`Captured` for both streams, then detaches; reading never kills. Everything the computer says is
untrusted: bytes and time are bounded and its text never reaches a log or an error.

## Ready

With `readyUrl`, `ready.rs` runs `python3 -I -c` with `ready.py` in the computer through
`runner::run_raw` and the job's step stop handle, with a 130 s runner timeout. The program reads one
JSON request from stdin (`https`, `host`, `port`, `path`, `seconds` = 120) and tries every 500 ms
for up to `seconds`: `http.client` with a 5 s timeout, `GET`, no redirects, no proxy, and for https
a context that does not check the computer's own loopback certificate. Any status below 500 is
ready; it prints only `{"ready":true}` or `{"ready":false}`; the page's answer is never kept.
Meanwhile the daemon asks `server::find` every second; if the server exited it stops the ready
program and the answer is not ready. Without `readyUrl` the server is ready when it still runs 3 s
after its start.

## Cancel, control and errors

Taking Control or the caller going away before the server is ready kills the running step and stops
the server this job started; an error before ready does the same. The gate's release has only
400 ms and sends `Kill` to the tags of the step and, when started and not yet ready, the server
through their stop handles. Once the server is ready, nothing of this job may stop it any more: it
goes on when the call, the client or the service ends (the start handle is detached and
`kill_on_disconnect` is false). Every end, answer or error, releases the busy slot for the next
job. Errors are `manifest_invalid` for the file, `sync_failed` for the missing copy, `space_busy`
for a second job and the usual desktop/connection errors.

`project_status` is a `call.read` with no busy guard: it answers `{ manifest: 'none' | 'ok' |
'invalid', details, previewPort, server, output, truncated }`, with the server's output end (16 KiB,
`''` without a server) and the server as above. A computer that belongs to no workspace still
answers with `manifest: 'none'`. `project_stop` is a change holding the busy guard and answers
`{ stopped }`.

## Privacy and tests

Commands, output, URLs, field names, file contents and credential names never reach a log; the privacy
test runs a setup with marked command, output, server output, URL, an invalid manifest's field name and credential and searches the log.

Core tests in `crates/pasokon-core/tests/project/manifest.rs` cover every field rule, error order, cleaning, privacy and good and bad `readyUrl`s. Service tests in `tests/agent/project/{setup,server,
status}.rs` use the fake desktop (now with list, attach, group signals and long-running processes) and
cover a whole setup with a real Python HTTP server, failed and timed-out commands, server/ready shapes,
Take Control and caller-gone cases, two jobs, manifests, status and stop, hostile list/attach answers
and bounded output; limits are patient, at most four shared tests run at once, and tests about a limit running out run alone on short limits (`set_project_test_limits`, `tests/agent/project/limits_guard.rs`). The ignored
live test `tests/live_docker/project_setup.rs` runs a Python project through setup, ready, status, a second setup and stop.

See [project-sync](project-sync.md), [agent-tools](agent-tools.md), [cli-and-client](cli-and-client.md),
[control-and-limits](control-and-limits.md) and [cua-gotchas](cua-gotchas.md).
