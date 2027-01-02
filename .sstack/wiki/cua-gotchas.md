---
summary: What real Docker desktops taught us: stop, one Mac port, firewall, ownership, held input, screenless start, memory, pins
paths: crates/pasokon/src/backend/cua/**, crates/pasokon/src/daemon/desktop/manage/launch.rs, crates/pasokon/tests/live_docker/**, crates/pasokon/tests/backend/create.rs, crates/pasokon/tests/backend/memory.rs, crates/pasokon/tests/backend/owned.rs, crates/pasokon/tests/backend/home/**
updated: 971d4ef
---

# Cua gotchas

These are facts measured on a real Docker desktop, not guesses. The B0 spike tested macOS Apple Silicon, Docker Desktop 29.10.2 and Cua SDK 0.36.21 on 30 Dec 2026, with a private `CUA_HOME` under the temp folder and telemetry off (`.sstack/runs/cua-orca-plugin-20261230-1622/b0-findings.md:5-10`, PR #2). The backend keeps to them (PRs #7, #8, #11); see [daemon-server-and-tools](daemon-server-and-tools.md) for how the daemon bounds calls, [agent-tools](agent-tools.md) for tools and held input,
[agent-browser](agent-browser.md) for our own Chromium (Cua's browser tools die after 5 idle minutes and on pause, `probe-browser.md:7-13`, `probe-browser.md:40-84`), and [control-and-limits](control-and-limits.md) for the rules above the backend.

## The image pin

The desktop image is pinned to a digest: `ghcr.io/trycua/linux:24.04@sha256:ba25cc7555f4d8e84f4df46244ff50ed376c83de27bed8eeec04a586af7ade26` (`crates/pasokon/src/backend/cua/create.rs:16-17`). Create options ask for the local container runtime `runc`, 2 CPUs, the requested memory, a 600-second Cua timeout, `wait: true`, no reuse, and the exact container name `pasokon-<id>` (`crates/pasokon/src/backend/cua/create.rs:19-36`).
A unit test holds the exact image and the options above (`crates/pasokon/tests/backend/create.rs:13-41`). The digest was accepted on the real desktop (`.sstack/runs/cua-orca-plugin-20261230-1622/b0-findings.md:76-77`).

## Container output is supervisord only

Docker's log for a real `pasokon-<id>` container holds only supervisord lines, such as `2026-12-31 15:12:30,535 WARN exited: cua-spacesd (terminated by SIGKILL; not expected)`. The files inside the computer under `/var/log/supervisor` (`desktop.log` and `cua-spacesd.log`) may hold app output, page text and paths, so the logs feature never reads them and uses no exec, guest call or Cua call: it reads only the container's own console
through Docker logs, with the newest 256 KiB, 200 lines, 2,000 characters per line and a 10-second timeout (`crates/pasokon/src/backend/cua/logs.rs:1-131`).

## Stop only pauses

Cua's `Spaces::stop` suspended the container rather than stopping it, because a private `CUA_HOME` has no built-in Linux VM: files, window and memory stayed in use (`.sstack/runs/cua-orca-plugin-20261230-1622/b0-findings.md:137-151`). Pause uses `cua.spaces().suspend`; stop does a real Docker stop through our own client after the ownership check, unpausing first if needed, giving the container 10 seconds to stop (Docker's stop timeout), then inspecting that the state is stopped (`crates/pasokon/src/backend/cua/power.rs:19`, `crates/pasokon/src/backend/cua/power.rs:106-144`).
`docker stats` printing `0B / 0B` for a stopped container is not a memory measurement (`.sstack/runs/cua-orca-plugin-20261230-1622/b0-findings.md:141-143`). Delete asks Cua to delete, forces a Docker removal only when Cua reports `NotFound`, and then verifies no owned container with that name remains (`crates/pasokon/src/backend/cua/power.rs:146-178`; PR #7).

## Firewall helper, labels and `CUA_HOME`

The daemon runs with Cua's default firewall: `CuaHome::check` refuses the process unless `CUA_SECURE_DEFAULT` is unset, `DO_NOT_TRACK` is 1, `CUA_TELEMETRY` is 0, the runtime-container variables are unset, and `CUA_HOME` is absolute, has no `..`, equals the daemon's own `cua/` folder, and resolves outside the person's `~/.cua` and `~/.cua-local` (`crates/pasokon/src/backend/cua/home.rs:8-13`, `crates/pasokon/src/backend/cua/home.rs:29-83`).
With the default firewall Cua starts one privileged, shared helper container `cua-runsc-helper` (image `cua-vmm/helper:2`, host PID and `/:/host`, 256 MiB limit). It outlives Spaces, is shared by every Cua home on that Docker engine, and its `ai.cua.home` label only names the home that created it (`.sstack/runs/cua-orca-plugin-20261230-1622/b0-findings.md:447-463`, `.sstack/runs/cua-orca-plugin-20261230-1622/b0-findings.md:570-575`).

The daemon never stops or removes that helper: it is not ours, and removing it could interrupt another Cua desktop that
is starting (`.sstack/runs/cua-orca-plugin-20261230-1622/backend-plan.md:211-213`). The live-test cleanup skips it too
(`crates/pasokon/tests/live_docker/setup/cleanup.rs:64-68`, `crates/pasokon/tests/live_docker/setup/cleanup.rs:96-100`).
Memory accounting counts the helper as memory used by others (`crates/pasokon/src/backend/cua/memory.rs:62-76`).
Ownership therefore requires both `ai.cua.home` equal to this home's tag and `ai.cua.kind` equal to `sandbox`
(`crates/pasokon/src/backend/cua/owned.rs:25-34`). Labels passed in Cua's create options never reach the container, so
they are not used for ownership (`.sstack/runs/cua-orca-plugin-20261230-1622/b0-findings.md:96-116`). Listing filters on
both labels and checks them again in code (`crates/pasokon/src/backend/cua/list.rs:36-65`); finding one container needs
the exact normalized name `pasokon-<id>` plus ownership, and none, several or an unknown state is an error
(`crates/pasokon/src/backend/cua/owned.rs:46-90`).

Creation also checks that Cua reported no network warning and that every published port is bound to `127.0.0.1`; otherwise create fails and removes
the container (`crates/pasokon/src/backend/cua/create.rs:38-57`, `crates/pasokon/src/backend/cua/create.rs:155-165`). If that removal fails, the
container stays and its Space shows as failed; deleting or resetting the Space tries again (`crates/pasokon/src/daemon/hub/create.rs:186-189`).

## Keys and buttons stay down

Dropping a `ComputerService` client connection left Shift and the left button down after 1 s and 10 s; a new connection
had to send the Ups, while closing the media socket released them by itself
(`.sstack/runs/cua-orca-plugin-20261230-1622/b0-findings.md:315-359`). The daemon therefore tracks the keys and buttons
each input call leaves down and sends releases when an input call ends, fails or is cut off; it also marks a connection
for a clearing reset when a release is cut off (`crates/pasokon/src/daemon/desktop/input/actions.rs:19-53`,
`crates/pasokon/src/daemon/desktop/input/hands.rs:147-199`; PR #17). Details are in
[agent-tools](agent-tools.md). On a live desktop a held key autorepeats by itself (1.5 s on `a` typed 21 `a`s), so person repeat events send nothing; Cua's character input did not lift the person's Shift (`AB` with `B` selected after ArrowLeft). See [daemon-viewer-and-input](daemon-viewer-and-input.md).

## A desktop that starts without a screen

On a busy host the X server can be late, so `cua-spacesd` starts without a desktop provider and returns
`FeatureUnsupported` until the container is started again (PR #11,
`crates/pasokon/tests/live_docker/screenless.rs:29-39`). Desktop waits keep three results apart: ready, no desktop
provider, or anything else. A pure decision repairs once, and only when time is left; a zero deadline still makes one
last check of at most a second (`crates/pasokon/src/backend/cua/ready.rs:9-61`). Repair stops the same checked container
with Docker and loops: Cua's `start` boots it again and learns the new port, within the one 120-second deadline for the
desktop wait (`crates/pasokon/src/backend/cua/power.rs:18`, `crates/pasokon/src/backend/cua/power.rs:26-57`,
`crates/pasokon/src/backend/cua/power.rs:59-83`). For a create, the 120 seconds cover only the wait after Cua's own
create, which has a 600-second timeout (`crates/pasokon/src/backend/cua/create.rs:30`,
`crates/pasokon/src/backend/cua/create.rs:166-170`). A live test moves the X11 socket away, starts only `cua-spacesd`,
and proves `start` repairs it while a file survives (`crates/pasokon/tests/live_docker/screenless.rs:60-118`).

## Memory limits and sampling

Create assigns the requested memory limit (`crates/pasokon/src/backend/cua/create.rs:29`); a listed Space's memory is
the container's Docker memory limit rounded up to MiB, or Docker's total when unlimited, failing if Docker does not
report a total (`crates/pasokon/src/backend/cua/memory.rs:26-47`, `crates/pasokon/src/backend/cua/list.rs:128-132`).
`memory()` reads Docker's total, rounded down, and sums containers that count as used by others: `created`, `exited` and
`dead` are skipped, and so are our own listed `pasokon-<id>` sandboxes; helpers, sidecars, other homes and our own Space
in an unknown state such as `removing` count (`crates/pasokon/src/backend/cua/memory.rs:62-76`,
`crates/pasokon/tests/backend/memory.rs:51-165`). Sampling reads one-shot container stats, subtracts inactive file cache
with a floor at zero, samples up to 8 containers at once, and makes three tries in all inside one 5-second limit
(`crates/pasokon/src/backend/cua/memory.rs:18-19`, `crates/pasokon/src/backend/cua/memory.rs:116-129`; PR #8, PR #11).
If Docker sends no usage, an inspect decides whether the container still holds memory; running, paused or no state at
all does, and a missing container or any other state does not (`crates/pasokon/src/backend/cua/memory.rs:16-19`,
`crates/pasokon/src/backend/cua/memory.rs:49-81`, `crates/pasokon/src/backend/cua/memory.rs:83-175`). The byte total is
rounded up to MiB (`crates/pasokon/src/backend/cua/memory.rs:54-60`). The start gate reserves memory against these
totals; see [control-and-limits](control-and-limits.md).

## The driver tool that does nothing

The driver's `set_window_frame` tool returned `suspected_noop` and left the bounds unchanged, while
`WindowsService.SetWindowBounds` with the same target worked
(`.sstack/runs/cua-orca-plugin-20261230-1622/b0-findings.md:164`,
`.sstack/runs/cua-orca-plugin-20261230-1622/b0-findings.md:200-202`). The daemon's `set_window_frame` calls
`set_window_bounds`, not the driver tool (`crates/pasokon/src/daemon/desktop/manage/arrange.rs:76-84`).
`get_accessibility_tree` also has no driver tool of its own: it uses `get_window_state` with the tree on and screenshot
off (`.sstack/runs/cua-orca-plugin-20261230-1622/b0-findings.md:192-193`,
`crates/pasokon/src/daemon/desktop/look/tree.rs:55-66`). A launched terminal (`Terminal Emulator`) starts its `bash` shells in `/` and shows `: /` in the title even with
`"cwd": "/home/cua"` in the request; use full paths (`crates/pasokon/src/daemon/desktop/manage/launch.rs:39-50`, `crates/pasokon/tests/live_docker/launch.rs:101-150`).

## Cua client time limits

The daemon uses both kinds of call from the `cua-spacesd-client` 0.36.21 crate. Raw clients (`driver()`, `computer()`,
`windows()`) have no time limit; typed helpers have 60 seconds, or ten minutes for long calls, as the crate's
`client.rs` says in `ConnectOptions` (lines 139-142) and `long_call_timeout` (lines 485-490)
(`crates/pasokon/Cargo.toml:21-23` pins only the version). All pointer and keyboard input uses the typed
`client().pointer()` and `client().keyboard()`, with the ten-minute long limit
(`crates/pasokon/src/daemon/desktop/input/hands.rs:127-144`); `displays()` and `cursor_position()` have 60 seconds
(`crates/pasokon/src/daemon/desktop/look/screen.rs:94`, `crates/pasokon/src/daemon/desktop/look/screen.rs:110`). That is
why the daemon puts its own limit on both kinds: 15 seconds normally (60 for transfers, 20 for `launch_app`), inside
`Connection::request` and `request_file`, with no retry of its own (`crates/pasokon/src/daemon/desktop/connections.rs:24-33`,
`crates/pasokon/src/daemon/desktop/connection.rs:74-117`; PR #17).

## Files and uploads

- `download_under` removes its temp `.cua-dl-<hex>.part` file only after its download future returns, so cutting that
  future off leaves the part file next to the target; the daemon downloads into memory and only then writes
  (`crates/pasokon/src/daemon/desktop/files/transfer.rs:9-33`,
  `crates/pasokon/src/daemon/desktop/files/host_dir.rs:157-217`,
  `crates/pasokon/tests/agent/copy_held.rs:130-183`).
- A `ReadFile` length of 0 means to the end of the file, so asking with the size read earlier would copy a file that was empty
  and then grew without any limit, and cut any other file that grew at its old size; the daemon asks for the limit plus one byte and checks what arrived
  (`transfer.rs:8-31`, `host_dir.rs:111-119`, `crates/pasokon/tests/agent/copy_held.rs:75-128`, `crates/pasokon/tests/agent/copy_out.rs:31-144`).
- An upload is never sent twice: on native gRPC `resumable: Some(false)` sends the content once, so a lost reply gets `backend_failed` after one
  write and nothing is sent again; over gRPC-Web the client may ask for the commit twice after a lost reply, but it does not write the content twice
  (`transfer.rs:35-55`, `crates/pasokon/tests/agent/copy_reply.rs:24-114`; client crate `fs.rs` lines 304-310 and 540-550).

## The 120-second deadline

The 120-second desktop wait (`crates/pasokon/src/backend/cua/power.rs:18-24`) passes the time left to the readiness
wait (`crates/pasokon/src/backend/cua/ready.rs:33-37`) and is checked between calls, but Cua's `spaces().start` and
Docker's unpause, stop and inspect are awaited directly
(`crates/pasokon/src/backend/cua/power.rs:26-82`, `power.rs:106-143`); the deadline does not cut off a Cua or Docker
call that is already waiting.

## Remote computers, proxies and WebSockets

Cua's client sends even loopback calls through `HTTP_PROXY`, so a remote token would reach a proxy in plain text
unless loopback is excluded. When the daemon re-executes itself it adds `127.0.0.1,localhost,::1` to the existing
`NO_PROXY` (or else `no_proxy`), without repeats and leaving an existing `*` alone
(`crates/pasokon/src/daemon/process/environment.rs`). A remote computer is reached with `ConnectOptions` timeouts of
5 s for connecting and 8 s for the capabilities probe; its failures become fixed trouble sentences and never carry
Cua's error text, the address or the token (`crates/pasokon/src/remote/`). The viewer media socket is opened with
`cua_spacesd_client::connect_websocket`, so `wss` and proxies follow Cua's policy; WebSockets trust only the bundled
certificate roots, so a private certificate makes the viewer fall back to still pictures. See
[remote-computers](remote-computers.md).

## One Mac port

Cua's `set_network` opens and closes one Mac port outside the container; the backend checks, the stopped-start guard and the caveats are in [port-preview](port-preview.md).
