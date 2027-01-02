---
summary: The one tool table and catalog, tool route, cached connection, input turn, time limits, commands and files
paths: crates/pasokon/src/catalog/**, crates/pasokon/src/daemon/desktop/**, crates/pasokon/src/daemon/server/agent/**, crates/pasokon/tests/agent/**, crates/pasokon/tests/catalog/**
updated: 8f2c71f
---

# Agent tools

The tool route, cached connection, input rules, commands and desktop files are here. The daemon process, two doors, request checks and errors are in [daemon-server-and-tools](daemon-server-and-tools.md); core rules are in [control-and-limits](control-and-limits.md); real desktop traps are in [cua-gotchas](cua-gotchas.md). The `pasokon` CLI calls these tools through the shared client; see [cli-and-client](cli-and-client.md).

## One tool table and catalog

Thirty-five tools sit in one table over eight category files in `crates/pasokon/src/daemon/server/agent/tools/` (`control`, `look`, `apps`, `input`, `command`, `browser`, `files`, `project`). `tools/mod.rs` gives `all()` in table order and `find(name)`, and `dispatch.rs` finds an entry and runs it, else `unknown_tool()`, so a tool cannot exist in two places (`crates/pasokon/src/daemon/server/agent/dispatch.rs:20-30`). Each entry holds name, category, description, example, result type, extra TypeScript types, a `schema` that calls `schemars::schema_for!` on the handler's argument struct, and `run`. Argument structs derive `JsonSchema` with a doc line on every field and `range`/`length` limits matching the handler's checks; fixed strings are lowercase enums; none implement `Debug`. `src/catalog/` cleans the schemas, writes the TypeScript signature line and answers `list`, `search` and `describe` for the CLI and MCP; `pasokon mcp` shows them as `search` and `execute` or directly ([mcp](mcp.md)) (`crates/pasokon/src/catalog/search.rs:64-126`).

To add a tool: write its argument struct and handler with `Deserialize, JsonSchema` and field docs, add one entry to the right category file, then add its CLI request, help test and catalog tests; its name then exists in the table, search, describe and `dispatch::run` together.

`POST /v1/agent/tools/{name}` dispatches those 35 tools, with `type_text` taking 1 to 10,000 characters and `press_key` 1 to 50 repeats (`crates/pasokon/src/daemon/desktop/input/keyboard.rs:17-20`, `keyboard.rs:51-54`, `keyboard.rs:83-87`; [agent-browser](agent-browser.md)).

A tool body is parsed by `ToolJsonBody`, capped at 6 MiB + 256 KiB because 1 MiB of content can take six bytes per byte as `\u00XX` escapes in JSON; every other route keeps the 256 KiB `JsonBody` (`crates/pasokon/src/daemon/server/body.rs:13-14`, `body.rs:19-57`). The key guard is middleware on the agent routes, so a wrong key is refused without reading the body (`crates/pasokon/src/daemon/server/router.rs:73-78`, `crates/pasokon/tests/agent/body.rs:106-127`).

Tool work runs in its own task while a drop guard cancels the caller token if the HTTP caller leaves; read and change calls check that token after acquiring a connection, `Hands` checks it every step, and a waiting takeover returns without taking notes for a departed caller (`crates/pasokon/src/daemon/server/agent/request.rs:83-132`, `crates/pasokon/src/daemon/desktop/call.rs:31-69`, `call.rs:85-119`, `crates/pasokon/src/daemon/desktop/input/hands.rs:48-79`, `crates/pasokon/src/daemon/server/agent/takeover.rs:71-78`). The four daemon-side tools skip the gate; they read a snapshot or call hub methods directly (`crates/pasokon/src/daemon/server/agent/spaces.rs:29-54`, `takeover.rs:29-69`). After a successful tool except `takeover_status`, `request_human_takeover` and `space_list`, the route resolves the Space again and adds `noteWaiting: true` when a note waits for this agent, omits it when false, treats a vanished Space as false and keeps errors as they were (`crates/pasokon/src/daemon/server/agent/request.rs:21-26`, `request.rs:103-110`, `request.rs:134-143`; `crates/pasokon/tests/agent/note_waiting.rs:20-138`). The note's text never travels there; the hub reads `Lease::has_note_for` under the lock (`crates/pasokon/src/daemon/hub/takeover.rs:23-31`, `crates/pasokon-core/src/lease/control.rs:154-157`).

## Cached connection and time limits

One `SpacesdClient` is cached per Space with the hub's power version as its key; a power change or a dropped connection makes the next call connect again, and each new connection starts with a reset mark that its calls share (`crates/pasokon/src/daemon/desktop/connections.rs:92-109`, `connections.rs:119-127`). A failure drops the cached entry only when the error means the connection is gone and it is still the cached one, so a
late failure cannot evict a newer connection (`connections.rs:129-137`, `crates/pasokon/src/daemon/desktop/connection.rs:49-62`,
`errors.rs:103-111`, `crates/pasokon/tests/agent/connections.rs:68-121`); a timeout drops it too (`connection.rs:64-67`, `connection.rs:101-117`).

Desktop tool requests have limits: 15 seconds normally, 60 for transfers of content, 20 for `launch_app`, 5 for a normal call's final release, and
10 to connect (`connections.rs:15-33`, `crates/pasokon/src/daemon/hub/power.rs:24-33`). This is needed because the daemon uses both raw Cua calls
with no client-level timeout and typed helpers with 60 seconds or ten minutes for pointer and keyboard input
(`crates/pasokon/src/daemon/desktop/input/hands.rs:147-165`, `crates/pasokon/src/daemon/desktop/look/screen.rs:64-70`, `screen.rs:107-112`); see
[cua-gotchas](cua-gotchas.md). `Connection::request` and `request_file` wrap every request on a cached connection except `exec`'s start, event stream
and kill, which have their own limits; they turn a timeout into a fixed error and drop the cached connection (`connection.rs:74-117`). No change is sent
twice: a failed or timed-out change answers an error. A download (`fs_read`, `fs_copy_out`) may be resumed inside the client, within the same 60
seconds (`crates/pasokon/tests/agent/fixes.rs:252-314`, `fixes.rs:404-452`, `input.rs:484-526`).

## Input turn, reset mark and held input

Input is serialized per Space by a turn mutex held for the whole call, so a second input waits for a drag to finish; the turn survives a connection
being replaced (`connections.rs:67-80`, `crates/pasokon/src/daemon/desktop/input/hands.rs:20-46`, `crates/pasokon/tests/agent/turn.rs:10-64`).
`focus_window`, `set_window_frame` and `launch_app` take the turn too before acquiring, so they cannot come between the parts of a long `type_text`;
waiting for the turn ends when the caller leaves (`crates/pasokon/src/daemon/desktop/call.rs:14-21`, `call.rs:85-119`,
`call.rs:180-190`, `crates/pasokon/src/daemon/desktop/manage/arrange.rs:37-50`, `arrange.rs:52-87`,
`crates/pasokon/src/daemon/desktop/manage/launch.rs:39`, `crates/pasokon/tests/agent/turn_wait.rs:11-114`, `turn_wait.rs:177-185`).
Commands and files skip the turn (`exec.rs:57-60`, `files/read.rs:38`, `files/write.rs:59`, `files/list.rs:34`,
`files/copy_in.rs:36`, `files/copy_out.rs:40`). `launch_app` lists window ids before launching, then chooses the first new non-minimized or non-hidden window in the answer; if none is new and none in the answer is `focused`, it chooses the first usable window, else nothing.
It activates an unfocused choice, replaces its entry with the activated one, clears `focused` on every other entry, keeps the answer on an activate error and still answers ok (`crates/pasokon/src/daemon/desktop/manage/launch.rs:39-103`, `crates/pasokon/src/daemon/desktop/look/windows.rs:63-79`).

Each connection carries a shared reset mark that starts true (`connections.rs:98`). Each input call sets the mark again on its first step, so a
release cut off later leaves it set for the next call (`crates/pasokon/src/daemon/desktop/input/hands.rs:87-93`). On a first step while the mark is
set, `Hands` sends Up for left, middle and right buttons and Shift, Control, Alt and Meta; these Ups go out only on that first step while the mark
is set, not before every step, so a fresh connection's first move sends those seven Ups then the move (`hands.rs:110-145`,
`crates/pasokon/tests/agent/input.rs:426-482`). Input actions track presses before sending and forget releases on success; `release` sends tracked
items in reverse order (`crates/pasokon/src/daemon/desktop/input/actions.rs:19-53`, `hands.rs:97-106`, `hands.rs:167-214`). A release after at least
one step that ends with nothing held and no failure clears the mark; a failed or cut-off release leaves it set, so the next input call sends the
clearing Ups again (`hands.rs:167-186`, `crates/pasokon/tests/agent/release.rs:10-55`, `release.rs:57-102`,
`crates/pasokon/tests/agent/fixes.rs:81-167`).

When a call is cancelled (take, a request for a person, a Space operation or daemon close), the gate gives the release future 400 ms before dropping
the call guard; take waits up to 500 ms for noted calls to leave (`crates/pasokon/src/daemon/gate/run.rs:234-238`,
`crates/pasokon/src/daemon/hub/control.rs:72-74`), but that bound is only for waiting on calls; take can wait longer for a pause or a start
(`hub/control.rs:74-120`). If release is cut off, a key or button can stay down while the person has control: clearing Ups go out only before the
next agent input and cover three buttons and four modifiers, no other keys (`hands.rs:110-145`, `hands.rs:87-93`); the reset mark stays set
(`crates/pasokon/tests/agent/input.rs:382-424`, `crates/pasokon/tests/agent/fixes.rs:81-167`).

## Commands (`exec`)

`exec` is a change without the input turn; `command` is 1 to 32,768 characters, run as `/bin/sh -c`, `cwd` is an absolute desktop path (default
`/home/cua`), and `timeoutSeconds` is 1 to 600 with default 60 (`crates/pasokon/src/daemon/server/agent/tools/command.rs:8-19`,
`crates/pasokon/src/daemon/desktop/command/exec.rs:22-27`, `exec.rs:46-58`, `crates/pasokon/src/daemon/desktop/files/guest_path.rs:7-15`). A given
`cwd` is checked with `stat` first using the request limit, and a caller who leaves during that check starts nothing: missing is "There is no such
file or folder on the desktop.", a regular file is "That is not a folder.", and any other type goes on; the default is not checked (`exec.rs:93-109`,
`exec.rs:100-108`, `crates/pasokon/src/daemon/desktop/errors.rs:34-47`, `crates/pasokon/tests/agent/commands.rs:193-230`, `commands.rs:232-273`).

A command that fails or runs out of time is a result; `exitCode` is null when a signal ended it and `signal` is its name (`exec.rs:127-135`,
`crates/pasokon/src/daemon/desktop/command/status.rs:21-41`, `crates/pasokon/tests/agent/commands.rs:135-191`). An exit carrying only `error` (no
code, signal, signal number and not timed out) is `backend_failed`, never the desktop's text; a code 127 with an error stays a result
(`status.rs:8-19`, `crates/pasokon/tests/agent/command_status.rs:140-180`). A start that times out, fails with an error that drops the connection
or answers with `Error::Protocol`, is an error and is killed by tag; any other start failure or a stream ending without an exit is also an error
(`crates/pasokon/src/daemon/desktop/command/start.rs:22-33`, `crates/pasokon/src/daemon/desktop/command/runner.rs:45-126`, `connection.rs:64-67`, `tests/agent/command_status.rs:181-200`). The
command carries `timeoutSeconds` itself, and once started the daemon waits `timeoutSeconds` plus 5 seconds before `stop` kills the process group by tag (`runner.rs:52-53`, `runner.rs:78`, `runner.rs:109-115`, `command/stop.rs:50-67`).

Output keeps the first and last 32 KiB of each stream while reading, with a line `[... N bytes left out ...]` where anything was left out; broken
UTF-8 becomes the replacement character and a character is never cut at our border (`crates/pasokon/src/daemon/desktop/command/output.rs:5-67`,
`output.rs:69-99`, `crates/pasokon/tests/agent/command_output.rs:6-96`). The result carries `droppedBytes` as `handle.output_offset()` read right
after the start plus `handle.dropped_bytes()` after the loop, including the time-out path, and `truncated` is true when bytes were left out or
dropped (`runner.rs:77`, `runner.rs:118-125`, `tests/agent/command_status.rs:201-246`). The command is killed by its tag on take, pause, close, a
whole-call time-out, start time-out, transport or protocol start failure and when the caller leaves: the kill is one try of at most 400 ms whose
failure is ignored (`command/stop.rs:9`, `stop.rs:50-67`, `exec.rs:66-83`, `runner.rs:60-66`, `runner.rs:88-115`, `runner.rs:140-170`,
`crates/pasokon/tests/agent/command_cancel.rs:11-123`, `command_start.rs:13-103`, `command_start.rs:175-240`, `command_kill.rs:13-49`,
`command_kill.rs:61-141`), and `kill_on_disconnect` is the second safeguard (`runner.rs:54`). A program that starts its own session with `setsid`
leaves the daemon's process group and outlives the call (`crates/pasokon/tests/live_docker/commands.rs:138-156`).

## Files

Five tools: `fs_read` (Read) returns `{content, encoding, size}` with `utf8` or `base64` when not valid UTF-8; `fs_write` (Change, no turn) takes
`path`, `content` and optional `encoding` (`utf8` default or `base64`), replaces the file and makes missing folders; `fs_list` (Read) returns one
level, keeps the first 1,000 entries in the desktop's order, then sorts them, and says `truncated`; it reads at most 20 pages while tokens are new, and
a token already seen in the listing is `backend_failed` unless the listing has already reached 1,000 entries; types are `file`, `folder`, `link` or `other`; `fs_copy_in` (Change, no turn) copies from this Mac to the desktop; `fs_copy_out` (Read) copies from
the desktop to this Mac and never replaces (`crates/pasokon/src/daemon/server/agent/tools/files.rs:1-69`, `files/read.rs:23-65`, `files/write.rs:36-64`,
`files/list.rs:15-17`, `list.rs:25-114`, `files/copy_in.rs:24-53`, `files/copy_out.rs:25-78`, `tests/agent/files_list.rs:73-159`). Desktop paths are
absolute, at most 4,096 bytes and without a NUL (`files/guest_path.rs:7-15`).

`fs_read` and `fs_write` take at most 1 MiB of content, or `max_file_bytes` when smaller; copies take at most `max_file_bytes`; every size goes
through `check_file_size` before content is sent and answers `file_too_large` (`files/read.rs:15`, `read.rs:30-49`, `files/write.rs:15`,
`write.rs:50-56`, `files/copy_out.rs:62-63`, `crates/pasokon-core/src/limits/files.rs:7-15`, `crates/pasokon/tests/agent/files.rs:105-243`). A
download asks for the limit plus one byte, never zero, so a file that grew within the limit arrives whole and one that grew past it is
`file_too_large` (`files/transfer.rs:8-33`, `crates/pasokon/tests/agent/copy_held.rs:75-128`, `crates/pasokon/tests/agent/copy_out.rs:31-144`).
An upload is never sent twice: on native gRPC the content is sent once because `UploadOptions.resumable` is `Some(false)`, so a lost reply is `backend_failed` and nothing is sent again; over gRPC-Web the client may ask for the commit of an upload twice after a lost reply, but it does not write the content twice (`files/transfer.rs:35-55`, `crates/pasokon/tests/agent/copy_reply.rs:24-114`, [cua-gotchas](cua-gotchas.md)).

## Project sync and setup

`project_sync` (category `project`, Change, no turn) copies the workspace folder into `/workspace` and leaves secret files
out; `project_setup`, `project_start`, `project_status` and `project_stop` add `.pasokon.json` setup, the project's server,
its status and stop. All take an empty object (unknown fields are refused). `project_status` also answers `hostPort`, the
open port of the person's Mac or null (a port the person opened for this computer; reach it at `localhost:<port>`), and
agents have no way to open one. `project_sync` answers `{ path, files, bytes, changed, removed, skippedSecrets, skippedLinks }`,
runs a Python guest program through the command runner, holds the pen, ships 8 MiB zlib parts, checks the sync limits, retries once on a change and has 720 s; `project_setup` has 2400 s and `project_start` 300 s (`client/limit.rs`). Errors are `sync_failed` or `manifest_invalid`; steps are in
[project-sync](project-sync.md) and [project-setup-service](project-setup-service.md).

## Copies and this Mac

Copy in and out only touch the folder of the workspace the Space is bound to; no workspace or a path outside answers `path_not_allowed` with the
same sentence "That path is outside the workspace." (`files/host_path.rs:11-15`, `host_path.rs:17-45`, `host_path.rs:49-90`, `crates/pasokon/src/daemon/desktop/errors.rs:72-77`). Copy out
accepts `./out.txt`, `./sub/out.txt` and an absolute path spelled through a link or another letter case because `below_root` canonicalizes ancestors until one is the root; `..`, NUL and `.git`
stay refused, with HFS+-ignored characters removed before the compare (`host_path.rs:49-111`, `tests/agent/copy_paths.rs:178-224`); paths compare whole components (`host_path.rs:54-69`, `host_path.rs:107-111`).

Going by path was not safe: a folder or file could be replaced by a link to outside after a path check and before the open, so the host side opens
the canonical workspace root with `DIRECTORY | CLOEXEC | NOFOLLOW_ANY`, walks each folder with `openat` and `DIRECTORY | NOFOLLOW | CLOEXEC`,
reads the last part with `NOFOLLOW | NONBLOCK`, checks the opened file's type and size, and creates files with a temp file, `fsync`, `linkat` and
`unlinkat` (`files/host_dir.rs:35-70`, `host_dir.rs:89-121`, `host_dir.rs:145-217`, `crates/pasokon/tests/agent/copy_seams.rs:19-105`). When `linkat`
answers `NOTSUP` or `OPNOTSUPP`, `copy_new` creates the final name with `CREATE | EXCL | NOFOLLOW`, 0600, writes and `fsync`s it, removes it on
failure, and never replaces (`host_dir.rs:208-236`, `tests/agent/copy_seams.rs:281-348`); there the final name exists before the file is whole, so a
daemon killed during the copy leaves a part of it. Copy in may follow a link that stays inside the workspace because it canonicalizes first and takes only parts inside the root; copy out follows links only to find the workspace itself in an absolute path,
and refuses every link below that folder and at the target (`host_path.rs:17-45`, `host_path.rs:49-84`, `host_dir.rs:59-70`, `host_dir.rs:123-144`,
`crates/pasokon/tests/agent/copy_seams.rs:107-126`, `copy_seams.rs:196-232`, `copy_refuse.rs:15-48`). A copy-out target with a part named `.git`
in any letter case, or spelled with characters HFS+ ignores before comparing, is refused because files there, such as hooks, can run on this Mac
(`host_path.rs:73-81`, `host_path.rs:93-105`, `copy_paths.rs:105-151`). Copy out never replaces: an existing file or folder is `invalid_input`,
`check_free` refuses before any download, and the temporary file is unlinked whenever the write ends, also after a failure; a daemon that exits
during the write, or a folder that loses its write permission, can leave a `.pasokon-<hex>.part` (`host_dir.rs:123-144`, `host_dir.rs:145-236`,
`copy_out.rs:45-52`, `crates/pasokon/tests/agent/copy_out.rs:31-144`, `copy_out.rs:216-266`, `crates/pasokon/tests/agent/copy_seams.rs:167-194`).

Both copies decide inside the admitted call: copy in reads limits, the workspace path and the file inside its change work, checks `caller_gone` between the host read and the upload, and uploads only for a present caller;
copy out reads limits and the workspace path, checks the name, stats and downloads into memory, checks the caller and reads the workspace path again (a change is `path_not_allowed`), then writes
(`files/copy_in.rs:36-50`, `files/copy_out.rs:40-77`, `crates/pasokon/tests/agent/copy_seams.rs:234-280`, `crates/pasokon/tests/agent/copy_wait.rs:51-132`). A write that has begun when a person takes control still finishes because `write_new` runs in its own blocking task (`files/copy_out.rs:71-77`, `files/host_dir.rs:157-217`).
A folder without write permission, or another failure while opening, reading or writing, answers "This Mac could not read or write that file."; a
missing file or folder answers `path_not_allowed`. Disk full answers "This Mac's disk is full.", and a new file has mode 0600 (`host_dir.rs:21-33`,
`host_dir.rs:175-177`, `crates/pasokon/src/daemon/desktop/errors.rs:61-70`, `crates/pasokon/tests/agent/copy_refuse.rs:50-85`).
