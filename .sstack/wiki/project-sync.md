---
summary: Copying the workspace project into /workspace: what is left out, steps, limits, errors and tests
paths: crates/pasokon-core/src/project/**, crates/pasokon-core/tests/project/**, crates/pasokon-core/src/limits/settings.rs, crates/pasokon-core/src/shared/error.rs, crates/pasokon/src/daemon/desktop/project/**, crates/pasokon/src/daemon/desktop/files/host_dir.rs, crates/pasokon/src/daemon/server/agent/tools/project.rs, crates/pasokon/src/catalog/tool.rs, crates/pasokon/src/cli/args/project.rs, crates/pasokon/src/cli/request/project.rs, crates/pasokon/src/client/limit.rs, crates/pasokon/tests/agent/project/**, crates/pasokon/tests/live_docker/project.rs
updated: 5418964
---

# Project sync

`project_sync` copies the workspace folder of a Mac one way into `/workspace` on its computer. Agents call the catalog tool
`pasokon.projectSync({})`, the CLI `pasokon project sync` (new `project` group), or the agent route with `{}`; unknown fields
are refused (`invalid_input`). It answers `{ path, files, bytes, changed, removed, skippedSecrets, skippedLinks }`:
`path` is `/workspace`, `files` and `bytes` are the regular files and their bytes, `changed` files were written now,
`removed` old paths were taken away, `skippedSecrets` is sorted (at most 50), and `skippedLinks` counts links left out.
The tool is in `crates/pasokon/src/daemon/server/agent/tools/project.rs` in the new `Project` category; its description is
`Copy the workspace's project into /workspace on the desktop; secret files are left out`.

## What is copied

Whose workspace a job uses is described in [project-setup-service](project-setup-service.md): a computer with a bound
workspace uses that one for everybody; without one (also remote) an agent may sync, set up and start only the workspace
saved in `synced`, which a person put there, and before that answers `path_not_allowed` "This computer has no workspace
yet. Ask the person to press Sync in Pasokon." A person's sync on a standalone computer takes any workspace. The root is
the canonical workspace path from `host_path::workspace_root`; `source` is the hex SHA-256 of the workspace id, never a
path.

`crates/pasokon-core/src/project/exclude.rs` compares names in lower case, as files or folders: hidden are `.git` and
`.pasokon` (either), `node_modules` and `target` (folders only); secret are `.env`, `.env.*`, `*.pem`, `*.key`, `*.p12`,
`*.pfx`, names starting `id_rsa`, `id_dsa`, `id_ecdsa`, `id_ed25519`, `.netrc`, `.envrc`, and folders `.ssh`, `.gnupg`, `.aws`.
A name that is not UTF-8 is left out as hidden.

`scan.rs` walks with `ignore` 0.4.35's `WalkBuilder`, all its own filters off, links not followed, one thread, and asks
`rules.rs` and then `left_out` in `filter_entry`. `rules.rs` reads the rules itself, because Git on a Mac matches names in
any letter case and a decomposed name (e + accent) as its composed form, and the crate's walker does neither: for each
entry the `.gitignore` and `info/exclude` of its folder and of each folder above it up to the repository's own folder
(the first with a `.git`, a file or a folder; without one, the workspace), then the global exclude file. Rules above the
repository do not count, as in Git. A `.gitignore` that is a link or another type has no rules; one that cannot be read
or is over 1 MiB stops the sync with `sync_failed`. An exclude file named in the repository's own `.git/config`, or
through `include.path` in `~/.gitconfig`, is not read. The scan keeps only regular files and links, sorted by relative
path; a name on the fixed secret list is named in `skippedSecrets` before ignore rules are asked, so even an ignored
`.env` is named and not copied, an ignored folder is not entered so nothing inside it is named, a secret folder such as
`.ssh` is named once and not entered, and other types are left out. It stops at 200,000 entries with `more` true; a name
that vanished during the walk is a change (see Retry), another error below the root is `local_io`, never a half list,
and a workspace path that is not a folder is `path_not_allowed`.
Link targets are read through `host_dir::read_link`, which follows no other link. Links are kept only when their target
is relative and resolves inside the project by parts; others count in `skippedLinks`.

`listing.rs` hashes each file as `{path,size,sha256,exec}` (`exec` is the owner's x bit) and lists links as
`{path,target}`, reading 64 KiB at a time through `host_dir::open_file` (split from `read_file`; it follows no link).
A vanished file is a change (see Retry), and the running byte total is checked against the limit again while reading.
`pack.rs` compresses needed files in list order with `flate2` 1.2.0 at zlib level 1, cuts 8 MiB parts and yields one part
at a time to upload; it hashes every file again and treats another size, hash or x bit as a change. The whole project is never
held in memory.

## Limits

`Limits` adds `sync_max_bytes` (default 104_857_600, allowed 1_048_576 to 1_073_741_824) and `sync_max_files` (default
5_000, allowed 1 to 50_000); operator settings take `syncMaxBytes` and `syncMaxFiles` like the others. `check_project_size`
refuses over either with `sync_too_large`: `This project has 12345 files and 210 MB. The limit is 5000 files and 100 MB.`
(`more` puts "more than" before the numbers; MB rounds up, 1 MB = 1,048,576 bytes). The check runs after the walk and
again while reading, before anything is sent to the desktop. `ErrorCode` adds `SyncTooLarge` (`sync_too_large`) and
`SyncFailed` (`sync_failed`), mapped in the daemon log and HTTP statuses (`sync_too_large` is 413, `sync_failed` 500); the Mac port error is separate (see [port-preview](port-preview.md)).
The Orca plugin's two settings, "Largest project to copy (MB)" (`syncMaxMegabytes`, default 100) and "Most files to copy"
(`syncMaxFiles`, default 5000), set these limits through its worker (see [orca-worker](orca-worker.md)).

## Folders in the computer and steps

Everything of ours is in `/workspace/.pasokon/`: `lock`, `synced.json` (`{version:1, source, state:"done"|"applying",
files:[paths]}` with file and link paths), and `stage-<16 hex>/`. `begin` makes `/workspace` if missing (`os.mkdir`, on a
permission error `sudo -n mkdir` and `sudo -n chown uid:gid`); a link or file there is `no_folder`; a non-empty folder
apart from `.pasokon` with no readable `synced.json` is `not_ours`; stage folders over an hour old are removed; the stage
is made 0700 with an empty `parts` folder.

1. `begin {source, stage, replace}`. `replace` is true for a sync and false for a setup; with false, a readable
   `synced.json` whose `source` is neither empty nor ours ends with `other_project` before anything is made or removed,
   while an empty `/workspace` is fine (`holds` for start is in [project-setup-service](project-setup-service.md)).
2. Upload `list.json` (`{source, files, links}`) into the stage.
3. `compare {stage}`: for every file, `lstat` and hash the real file; need when missing, not regular, another size, hash
   or x bit, or anything on its path is a link; everything when `source` differs from `synced.json`. Answers `{need}`.
4. Pack and upload `parts/0000`, `parts/0001`, ... each with `transfer::upload` (one try, 60 s); none when nothing is needed.
5. `unpack {stage, need}`: read the parts in order as one zlib stream, write `files/<index>`, check each size and SHA-256
   and that the stream ends there; limited to the list's total size; wrong is `damaged`.
6. `commit {stage, source, need, replace}`: take `lock` (`fcntl.flock`, no wait, else `busy`). With false, another
   non-empty marker source is `other_project` again after the lock, before anything else. Files in `/workspace` without a
   readable `synced.json` are `not_ours` here too, and a `need` that is not every file while `source` differs is `busy`:
   another sync took the folder after the comparison. When `source` differs from
   `synced.json`, write applying with the old source (an empty string when there is no old record) and the joined old
   and new paths, wipe everything in `/workspace` except `.pasokon`, then write applying with the new source and the new
   paths; otherwise write applying with the source and the joined paths. For each needed file make its parent folders
   (a file or link in the way is removed), chmod 0644 or 0755, `os.replace` into place (a folder in the way is removed
   first); set links the same way through a temporary name; when the source is the same remove old paths not in the new
   list and their empty parent folders; write `synced.json` done; remove the stage; answer `{changed, removed}`.
   Modification times are the time of the sync. Never follow a link when removing or making folders:
   an old path with a link among its parents is left alone. An error removes the stage as well. Every
   `synced.json` write is inside the error handling, so a full disk answers `disk_full` and the lock is closed.

`crates/pasokon/src/daemon/desktop/project/guest/` holds the guest Python in topic files: `common.py` (imports,
constants, errors and shared helpers), `begin.py`, `unpack.py`, `commit.py` and `main.py`. `guest/program.rs` joins them
with newlines into `PROGRAM`, which `guest.rs` and the tests use, as one program run as `python3 -I -c PROGRAM` through
`command::runner::run`: one small JSON request on stdin and one JSON answer on stdout, `{ok:true,result}` or
`{ok:false,error:"<code>"}`. Answers are untrusted: strict types, indexes inside the list, rising, no doubles. Guest
errors map `no_folder`, `not_ours`, `damaged`, `disk_full` and `no_python3` to fixed `sync_failed` sentences, `busy` to
`space_busy`, and anything else to `desktop_failed`; the computer's own text never reaches a client or the log. Each
guest step has 120 s.

## Cancel, control, retry and errors

The whole work runs in the gate, holding the pen; Take Control cancels it with `human_in_control` and the running guest
step is killed through the stop handle; an upload is dropped. `busy.rs` allows one project job (sync, setup, start or
stop) per computer and a second (or another agent) gets `space_busy` at once. The hub registers the job with its step and
progress ([project-setup-service](project-setup-service.md)); each job has its own token, a child of the caller's token,
and a person's cancel cancels it. Step 6 runs in its own task, started after a last check that the call is not cancelled
and the caller is there, with no stop handle, `kill_on_disconnect` off and 60 s; the call waits for it and its share of
the busy guard moves into it, so a cancel during 6 lets commit finish. The commit task reports its own success or failure
to the hub, so a Take Control during step 6 still records the copy. After a cancel or error before step 6 the stage is
removed in a background task (one try, 5 s, without the pen); a later `begin` removes one over an hour old. A change on
the Mac during the sync restarts from the scan once; a second change is `sync_failed` "The project kept changing while it
was copied. Try again." Only the single steps have time limits, not the whole call; the client gives `project_sync` 720 s
in `client/limit.rs`.

Errors are all `sync_failed` unless named: `other_project` (setup only) is "This computer holds another project. Press
Sync to replace it." for a person and "This computer holds another project. Use project_sync to replace it." for an agent, and as a refused commit it changes nothing (another workspace's saved copy stays, ours becomes null); `no_folder` "/workspace could not be made on this computer."; `not_ours`
"/workspace on this computer holds files that did not come from a sync. Move them away first."; `damaged` "The copy
arrived damaged. Try again."; disk full "The computer's disk is full."; no python3 "This computer has no python3, which
a sync needs."; other trouble uses the existing desktop and connection errors. `busy` is `space_busy`; too large is
`sync_too_large`; no workspace is `path_not_allowed` with the sentence above.

## Tests

Core tests in `crates/pasokon-core/tests/project/` cover every left-out name in other letter cases, files against
folders, limits, messages and bounds. Service tests in `crates/pasokon/tests/agent/project/` use the in-process harness
and a fake desktop that runs the real guest program from `guest/` (through `guest/program.rs`) on a temporary folder
given by a test-only argument, so this Mac's `/workspace` is never touched; direct guest tests also run it on a
temporary folder. They cover `.gitignore` with and
without `.git`, nested and negated rules, `.env`, `.env.local`, keys, `.git` as file and folder, links inside, outside,
absolute and in place of a folder, limits and a growing file, first sync/no change/one changed/one removed/file becomes
folder and back/x bit, `node_modules` and new computer files staying, another source emptying, an interrupted switch
keeping the old source until a retry wipes, foreign content refused and untouched, cancels in steps 1 to 5 byte for
byte, cancel during 6 finishing, Take Control, space busy and another
agent, caller gone, damaged and cut parts, wrong answers, killed commit repair, changed packing retried once then failed,
and no path, name or content in the service log. Ignored live Docker tests in `crates/pasokon/tests/live_docker/project.rs`
check a sample project with `.env`, `.git` and `node_modules`, hashes inside, `.env` nowhere in the computer, second sync
sending no parts, one edited file, Take Control during a 60 MB sync, and a 90 MB random project through the example
server's Caddy (20.66 s measured). The person routes, jobs, failures, watchers, replacement rules and saved project state
are covered in the files beside them, as [project-setup-service](project-setup-service.md) lists.

See [agent-tools](agent-tools.md) for the tool table, [control-and-limits](control-and-limits.md) for limits,
[cli-and-client](cli-and-client.md) for the CLI and client limit, [project-setup-service](project-setup-service.md) for setup and the
dev server, and [cua-gotchas](cua-gotchas.md) for real desktops.
