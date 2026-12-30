# pasokon backend plan: sidecar, CLI, MCP and Orca worker

Owner: Engineering Lead. Ticket: `decisions.md`. UI: `ui-plan.md`. Contract: `protocol.draft.ts`. All beside this file.
Status, 30 Dec 2026: approach decided and slice B0 run. "Measured" means B0 ran it on a real desktop (`b0-findings.md`). "Read"
means seen in source or docs only. "Not proven" means a later slice must test it first.

## 1. Decision

One Rust binary, `pasokon`, is the daemon, the CLI and the MCP server. It uses `cua-sdk` for the life of a Space and
`cua-spacesd-client` for everything done inside one. The Orca worker is thin: it starts the daemon, passes messages and
holds secrets.

| Option | Verdict |
|---|---|
| **A. `cua-sdk` embedded, plus `cua-spacesd-client`** | Chosen. Matches Q4 and Q6. Gives Docker, Lume, create, pause, stop and delete, and MIT licence. Cost: a large dependency that releases several times a day, so it is pinned exactly and kept behind one trait |
| B. `cua-spacesd-client` and our own Docker code | Rejected. Smaller, with real Docker labels, but we would rebuild Lume, image choice and app teleport. It is the fallback if B0 shows A cannot build or behave; the trait keeps that swap small |
| C. Drive the `cua` CLI or its MCP server | Rejected. Cua's own MCP server has no takeover lease, so an agent would go around the human. It also adds a second install and offers create and delete |

## 2. Pins

| What | Pin | Evidence |
|---|---|---|
| `cua-sdk`, `cua-spacesd-client`, `cua-proto` | `=0.36.21` from crates.io, `Cargo.lock` committed | Published 30 Dec 2026; tag `cua-sdk-v0.36.21`, commit `b83e4ed479246868359a72521ba1ca9bb7475283` |
| Rust | `1.97.1`, edition 2024, with clippy and rustfmt, in `rust-toolchain.toml` | Cua's own pin; its `rust-version` is 1.97 |
| Desktop image | `ghcr.io/trycua/linux:24.04@sha256:ba25cc7555f4d8e84f4df46244ff50ed376c83de27bed8eeec04a586af7ade26` | Registry index read 30 Dec 2026; has linux/arm64 |
| MCP crate | `rmcp`, exact version fixed in the slice that adds MCP | docs.rs shows 3.12.0; not confirmed as newest |

- crates.io replaces the ticket's git tag: same release, no clone of a very large repository, and a checksum in the lockfile.
- `protoc` and `cmake` are not needed for the Cua crates we use: the published `cua-proto` compiles its protos in-process
  when `protoc` is missing. B0 confirms this with a clean build.
- `cua-media-client`, `cua-media-protocol` and `cua-spacesd-html5` are not on crates.io and are FSL. We do not use them.
- SDK features: `default-features = false`, then `local`, `spaces`, `media`. No `host`, `byoc` or `aws`.
- Upgrades are a deliberate change that reruns the live test, never automatic.

## 3. Ticket points that the facts change

1. **Cua Cloud no longer exists.** It ended on 18 October 2026 and the SDK refuses it. R3 becomes Docker, remote URL and
   Lume. `cloud` leaves the contract.
2. **Pausing a desktop does not free its memory.** Cua's `suspend` on a container is a Docker pause. Docker on this Mac has
   7.7 GiB, already shared with six other containers, and Cua gives each desktop 4 GiB by default. So: 2 GiB per desktop by
   default (the image's stated minimum is 1 GiB), and a start is refused with `not_enough_memory` when Docker lacks room.
   Paused desktops count in that sum. The limit of 3 stays as the ceiling.
3. **Ownership does not use a Docker label of ours.** Labels given to the SDK are kept in Cua's registry; I found nothing that
   puts them on the container. We run Cua with its own home folder, and Cua stamps `ai.cua.home=<hash of that folder>` on each
   container. That stamp, plus our own state file, replaces `pasokon.managed=true`, and keeps us off any Spaces the person
   makes with Cua itself.
4. **No QUIC to local Docker.** Cua publishes only TCP ports for containers. Video uses Cua's `/media` WebSocket, which
   carries the same H.264.
5. **The launch hook does not see every agent.** It covers agents started in a terminal, and restored sessions are skipped.
   So the CLI and MCP server also find the Space from the current folder (section 5).
6. **A 15-minute MCP call is not safe.** Clients differ on tool timeouts, and Claude Code moves long calls to the background.
   `request_human_takeover` waits up to 45 s, then answers `waiting` with a request id; `takeover_status` waits again. The
   CLI can block for the full time.
7. **The takeover lock guards our door, not the machine.** An agent with a normal shell on this Mac could still reach the
   container through Docker. Commands an agent already started inside the desktop also keep running while the person has control.
   This stops collisions and accidents, not a hostile agent. The README says so.
8. **Cua's usage telemetry is on by default.** The daemon sets `DO_NOT_TRACK=1` and `CUA_TELEMETRY=0` before any Cua call.

## 4. Layout

    Cargo.toml  rust-toolchain.toml  Cargo.lock
    crates/pasokon-core/     no network, no Cua: types, lease, limits, idle, registry, errors
    crates/pasokon/          the binary
      src/backend/           trait SpaceBackend; cua.rs (Docker, Lume); remote.rs; fake.rs (tests)
      src/daemon/            HTTP server, auth, gate, reconcile, idle loop, viewer, external proxy
      src/cli/  src/mcp/     both are clients of the daemon
      tests/                 mock cua-spacesd; live_docker.rs is #[ignore]
    plugin/                  orca-plugin.json, src/worker (mine), src/ui and test-fixture (UI), src/protocol.ts (both)

`pasokon-core` has every rule that can be wrong without a computer attached, so it is tested without one.

## 5. Daemon

**Start and stop.** The worker runs `pasokon daemon --stdio-parent`, passes secrets on stdin, and reads one ready line with the
port and operator token. The daemon exits when stdin closes, so disabling the plugin stops it. It never deletes or stops a
Space on exit. A lock file allows one daemon per user.

**Files**, in `~/Library/Application Support/pasokon/`, folder 0700 and files 0600: `daemon.json` (port, pid, version,
agent token), `state.json` (Spaces, bindings, leases; written to a temp file, then renamed), `cua/` (private `CUA_HOME`).

**Two tokens**, both new on each start, on `127.0.0.1` and a random port. Requests with a foreign `Host` or any `Origin` are
refused, except on the external viewer routes.

| Token | Held by | Can do |
|---|---|---|
| agent | `daemon.json`, `PASOKON_TOKEN` | section 7's tools |
| operator | the worker's memory only | take and hand back, create, delete, reset, viewer, clipboard, orphans |

After a restart `PASOKON_TOKEN` is stale. On 401 a client rereads `daemon.json` once and retries.

**Which Space**, first match wins: `--space` or `space_id`; `PASOKON_SPACE_ID`; the Space bound to the workspace whose path
contains the current folder (longest path wins). Otherwise `space_not_found`.

**Reconcile on start.** Containers with our home stamp are matched to `state.json` by name (`pasokon-<space-id>`). Known ones
re-attach. Unknown ones are orphans, with Re-attach, Stop and Delete. Known Spaces with no container show as `failed`.
Nothing is deleted.

**Idle.** After 30 minutes without an agent call, human input or lease change, pause. Watching does not count. Never while the
owner is `human` or `agent_requested_human`. The next agent call or a click resumes it.

## 6. Lease

State: `{ owner, epoch, request?, writer? }`, saved on every change. A restart keeps `human`; it never hands control to an agent.

| From | Event | To |
|---|---|---|
| agent | take | human, epoch+1 |
| agent | agent asks | agent_requested_human, epoch+1 |
| agent_requested_human | take | human, epoch+1, request kept |
| agent_requested_human | time runs out | human, epoch+1, request marked not waiting; the agent gets `takeover_timeout` |
| human, request still waiting | time runs out | human, same epoch, request marked not waiting; the agent gets `takeover_timeout` |
| agent_requested_human, human | hand back | agent, epoch+1, note delivered once |

- **Taking control:** change the owner first, so no new agent call passes. Then cancel the running one, wait at most 500 ms,
  release every held key and button, and answer.
- **While the owner is not `agent`:** every agent call that touches the Space, screenshots and file reads included, waits up
  to 10 s (a setting), then returns `human_in_control`. Only `takeover_status`, `space_info` and `space_list` still answer.
- **One writer.** The first agent to change something holds the pen until 30 s after its last change. Others get `space_busy`.
  Reading is open to all. The writer is the MCP process, or `PASOKON_AGENT_ID` for the CLI.
- **Held input.** The daemon tracks what is down and sends the releases itself when the lease moves, a viewer closes, or a
  viewer is silent for 7 s.
- **Privacy.** Input events, clipboard text, notes, reasons, screenshots and tokens use a type whose `Debug` prints `[private]` and that has no `Display`, so
  they cannot be logged by mistake. A test captures all logs through a takeover and searches for typed text.

## 7. Agent tools

The same operations back the CLI and MCP. CLI: `pasokon <command> [--space id] [--json]`. Errors are
`{ "error": { "code", "message" } }`, exit code 1; bad usage is 2.

| Tool | Goes to |
|---|---|
| `get_desktop_state`, `get_accessibility_tree`, `list_apps` | cua-driver tools through `DriverService.CallTool` |
| `screenshot`, `click`, `move_mouse`, `drag`, `scroll`, `type_text`, `press_key`, `get_screen_size` | `ComputerService` |
| `list_windows`, `launch_app`, `focus_window`, `set_window_frame` | `WindowsService` |
| `browser_open`, `browser_state`, `browser_click`, `browser_type`, `browser_eval` | cua-driver's `browser_prepare`, `get_browser_state`, `browser_cdp` and page tools; exact mapping fixed in B0 |
| `exec`, `fs_read`, `fs_write`, `fs_list`, `fs_copy_in`, `fs_copy_out` | `ProcessService`, `FilesystemService`; 10 MiB checked before sending |
| `request_human_takeover`, `takeover_status`, `space_info`, `space_list` | the daemon |

`create`, `delete`, `reset` and teleport are absent from MCP unless the setting is on. `fs_copy_in` and `fs_copy_out` accept host
paths only inside the calling workspace, after resolving symlinks.

Error codes: `human_in_control`, `takeover_timeout`, `space_busy`, `space_not_found`, `space_not_running`, `space_limit_reached`,
`not_enough_memory`, `invalid_input`, `stale_lease`, `file_too_large`, `path_not_allowed`, `daemon_not_running`, `version_mismatch`, `backend_failed`.

## 8. Viewer, clipboard, worker

- **Video.** `OpenMedia` on the primary display: H.264, the profile's `max_fps` and `max_dimension`, a bitrate, view-only
  policy. Frames come from `/media` as length-prefixed packets with a JSON header and an Annex B payload. A frame over
  184,320 bytes is dropped, then everything up to the next key frame, with one `RequestKeyframe`. Two in a row lower the bitrate.
- **JPEG fallback and idle picture.** `ComputerService.Screenshot` returns JPEG with a quality and a maximum size, so we need no
  encoder. Quality 70, then 50, then 35 if too large.
- **Human input.** `ComputerService.Pointer` and `Keyboard` have separate down and up actions. The epoch is checked in the
  daemon under the same lock as the lease.
- **External viewer.** The Space already serves Cua's viewer page, so no extra server. The daemon proxies it at
  `/x/<nonce>/`; the nonce works once and expires in 60 s, then sets a cookie. The ticket comes from `CreateViewerTicket`: view
  only by default, input allowed only while the person has control. On hand back the
  daemon cuts that viewer's connections and refuses its nonce and cookie. The page must be opened again to watch.
- **Clipboard.** Text only, at most 1 MiB, only while the person has control. The daemon uses `pbcopy` and `pbpaste`.
- **Worker.** Capabilities: `workspace:read`, `workspace:write` (for `editor.open`), `agent:read`, `notifications:show`,
  `storage:own`, `secrets:own`, `settings:own`. The manifest's MCP entry is `pasokon mcp`, so the binary must be on the agents'
  `PATH`; doctor checks that. `agent.launch.before` adds env only for a local, non-WSL workspace with a Space, decides from a
  cached list well inside Orca's 2 s limit, and otherwise changes nothing.
- **Orca limits, measured 30 Dec (`ui-probe-report.md`).** `tab.open` calls `workspace.open`, then `editor.open`: the second alone
  answers ok but loads nothing while another workspace is showing. The worker counts its own posts, because `post()` does not
  say when one is dropped: 200 per 10 s for the whole plugin, of which video may use 150. If video would pass its share, the
  worker stops at that frame, asks for a key frame and resumes from it. No handler needs polling: `plugin.request` is refused
  after about 120 calls in 10 s. A hidden panel still receives every post, so the UI's profile choice sets the rate.
- **`rev`** starts from `Date.now()` when the worker starts and rises by one per change, so it keeps rising across restarts.
- **One viewer slot.** `viewer.open` checks and claims the slot in one step, before any await. `takeOver: true` displaces the live
  viewer; `false` is refused with `viewer_elsewhere` if another is live or opening. A failed open, or `viewerSilenceMs` without a
  heartbeat, frees the slot. `viewer.close` frees it at once, before the sidecar answers, and is ok for a viewer already gone.
  The slot is keyed on `context.panel.id`. An open always replaces a viewer from its own surface, whatever `takeOver` says, with no
  `viewer.ended`; `viewer_elsewhere` and `displaced` are only between different surfaces. A replaced open that was still waiting
  answers `viewer_gone`, and its late stream is closed and never takes the slot. `viewer.open` gives up after 8 s with
  `backend_failed` and frees the slot. It never starts or resumes a Space: `space_not_running` comes back at once.
  Tests: the UI builder reports that Orca's test kit gives every caller the panel id `test-panel` and that `{ panel }` sets only
  `contributionId`. Check this first; if so, set distinct ids in the test context, as `plugin/test-fixture/worker.test.ts` does.
- **When `rev` rises.** Only with a posted Snapshot: at most 2 a second, plus lease changes at once. Input and frames never raise it.
  `lastActiveAt` and `lastActionAt` alone raise it at most once every 30 s.
- **`viewer.ended` is never dropped.** The worker always keeps room for it in the post budget: snapshots and video wait first. If
  `displaced` were lost, the sidebar would take the picture back from the full tab. Test it with the budget used up.
- **Recovery posts a Snapshot.** When the sidecar recovers or a stopped Space runs again, the worker posts a new Snapshot with a
  higher `rev`. The viewer waits for it before reopening.
- **Scroll.** The UI sends CSS pixels, positive `dy` down, the same direction as Cua. The daemon converts to Cua's unit and carries
  the remainder over, so slow trackpad scrolling is not lost.
- **Setting name.** `idleSuspendMinutes` in the manifest: whole number, default 30, minimum 1. The UI reads it for its text.
- **Full motion (measured, B0 fact 6c).** With the whole screen changing on every redraw: 11.7 fps of 12 at 960 wide, 14.5 of 15 in the
  full tab. No frame was over 184,320 bytes, but the largest was 178,087, so the oversized-frame path stays and needs a test. Every
  frame was a key frame, and Cua went far over the asked bitrate (about 12 Mbps), so lowering the bitrate may not shrink frames.
  If a second frame in a row is too large, lower `max_dimension` as well.
- **Still screen (measured).** Cua sends a key frame about every 3 s when nothing changes, and a key frame request answers in about
  12 to 14 ms. If a request brings none within 2 s, the daemon reopens the stream (new epoch, about 40 ms). These refresh frames never
  count as activity for the idle pause.
- **Stop (measured, B0 fact 4).** Cua's `Spaces::stop` only pauses a container and frees no memory. Our `stop` must do a real Docker
  stop of the container, after checking `ai.cua.home` is ours and `ai.cua.kind` is `sandbox`. Files stay, apps close, start takes about 1 s.
- **Tools (measured, B0 fact 5).** `set_window_frame` uses `WindowsService.SetWindowBounds`, because the driver tool does nothing here.
  `get_accessibility_tree` is the driver's `get_window_state`. Browser input needs `delivery_mode: "foreground"`.
- **Held input (measured, B0 fact 7).** A key or button pressed through `ComputerService` stays down after the connection drops, for
  at least 10 s, and an Up from a new connection releases it. So the daemon tracks its own presses and releases them, on restart too.
  Input sent through a media socket, as the external viewer does, was released by Cua when that socket closed. The daemon still
  sends its own Ups after it cuts the viewer. B4 tests this through our proxy.
- **Viewer ticket.** Measured (B0 fact 8): view-only input is refused, cutting our proxy stops input on the open socket, and the ticket
  still works directly on the Space's own port. So the daemon keeps the viewer ticket, gives it a short life, and adds it to
  proxied requests as `x-cua-env-authorization`; the page is opened without one. The page does receive a media ticket from
  `OpenMedia`, so on hand back the daemon also calls `CloseMedia` for every session opened through the proxy. It does not rotate the
  Space's root token, which would cut the daemon's own access. **Not proven, and B4's first checks:** the page runs in a real browser
  under the prefix without a ticket of its own, and `CloseMedia` makes the media ticket useless on the Space's own port. In the proxy,
  subscribe to the cut signal before connecting upstream, then check it again.
- **Ownership.** Match `ai.cua.home`, `ai.cua.kind=sandbox` and the exact name. The helper and sidecar containers can carry our home label.
- **Creating a Space contacts `ghcr.io`** even when the image is already here. No telemetry address was seen.
- **Network protection (Simon, 30 Dec: firewall on).** Use Cua's default firewall and its `cua-runsc-helper`. Docker has one
  helper, shared by every Cua home. The daemon never stops or removes it (Simon, 30 Dec, replacing his earlier choice): removing it could
  interrupt another Cua desktop that is starting, and it used under 3 MiB.
  Agents reach a site on this Mac only through a port the person opens. Measured (B0 fact 10b): TCP to `host.docker.internal` and to
  one Space on another Docker network was blocked, also after a stop and start; the internet works; the helper used under 3 MiB. One port
  opens without a new Space through `Spaces::set_network` with preset `localhost` and `localhost_ports`. Not tested: the Mac's own
  network address, and whether Docker or Cua blocked the other Space.
- **Workspace removed:** the Space is kept and becomes standalone (`workspace: null`), and `removedWorkspace` holds the last known
  name until the person picks Keep (`space.run` op `keep`, safe to repeat) or Delete. Never deleted automatically. The removal
  event has no name, so the daemon saves it while the workspace exists. On start, a missing workspace counts as removed only
  when `workspace.list` answers `truncated: false`. Until answered, idle pause and the limits apply as usual.
- **Doctor:** Orca, sidecar version, `PATH`, Docker running, Docker memory, image present, Lume (optional), secrets.

## 9. What B0 must prove first

A throwaway spike plus the repo skeleton. Each item ends in a yes or no with output:

1. `cua-sdk` at the pin builds on this Mac without `protoc`; build time and binary size.
2. The pinned image starts with `kind=container`, `runtime=runc`, 2 GiB, in a private `CUA_HOME`, with ports on 127.0.0.1 only.
3. The `ai.cua.home` stamp is on the container, and nothing is written to the person's `~/.cua`.
4. Pause, resume, stop and start keep files; the memory each frees.
5. Every tool name in section 7 against a saved `ListTools` result from the live image.
6. H.264 frame sizes at both profiles, and how many JPEGs per second `Screenshot` gives.
7. Key down, then a cut connection: is the key released, and does our own release work.
8. The viewer page works through a path prefix, and loses input when the proxy cuts it.
9. No telemetry request leaves the daemon.

If 1, 2 or 3 fails, move to option B behind the same trait and tell Captain.

## 10. Slices

DeepSeek Harness builders, two of mine at most, four across all projects. Each goes to the Reviewer. No push before Simon's yes.

| # | Slice | After | Beside |
|---|---|---|---|
| B0 | Skeleton and proofs | Git, Rust | UI probe |
| B1 | `pasokon-core`: lease, limits, idle, registry, errors | B0 | B2 |
| B2 | Backend trait, Docker backend, fake, reconcile | B0 | B1 |
| B3 | Daemon, tokens, gate, CLI and MCP | B1, B2 | B5 |
| B4 | Viewer, input, clipboard, external proxy | B3 | B5 |
| B5 | Orca worker and manifest | B1, contract | B3, B4 |
| B6 | Remote URL and Lume backends, doctor, install | B3 | |
| B7 | Live Docker test of the whole ticket, with UI | B4, B5, UI slices | |

Tests that must exist: every row of the lease table; take during a running drag; two agents at once; a crash between a state
write and a container start; restart while `human`; timeout; a limit reached by two starts at once; oversized frame and file;
a symlink out of the workspace; a stale token; log search after a takeover; hook leaves SSH, WSL and `runtime:` alone.
`cua-spacesd-client`'s `testing` feature gives an in-process mock for exec, files, input and screenshots. It lists no driver
tools and opens media with a canned ticket, so B3 and B4 add small fakes for those two.

## 11. Approved by Simon, 30 Dec 2026

Rust 1.97.1 through rustup; Git with the first `main` commit pushed to private `cobeo2004/pasokon`; the pinned image and throwaway
test desktops; every change in section 3. Later pushes, PRs and merges still need his yes.

## 12. Sources

- Cua at `cua-sdk-v0.36.21`: `libs/cua/README.md`, `libs/cua/proto/MEDIA.md`, `proto/cua/env/v1/{computer,driver,stream,system}.proto`,
  `crates/cua-vmm/src/container/mod.rs`, `crates/cua-sdk/src/native/spaces.rs`, `crates/cua-spacesd-html5/src/standalone.rs`
- Cua Cloud ended: https://cua.ai/docs/cua-sdk/guides/cua-cloud-ended
- Published crate contents: https://crates.io/crates/cua-proto/0.36.21
- Orca 1.4.327: `orca skills get orca-plugin-authoring`, references manifest, host-api, events, recipes
- Long MCP calls: https://startdebugging.net/2026/07/fix-long-mcp-tool-call-auto-backgrounded-after-two-minutes/ (third party)
- rmcp: https://docs.rs/crate/rmcp/3.12.0
