# pasokon

An Orca plugin that gives each workspace its own isolated desktop computer,
driven by agents through a CLI and MCP and taken over by a person at any time.

## Layout

- `Cargo.toml`, `rust-toolchain.toml` (Rust 1.97.1), `Cargo.lock`
- `crates/pasokon-core/` pure rules (no network, no Cua):
  - `src/shared/` errors and the private string wrapper
  - `src/vault/` one-time codes from authenticator secrets (`totp.rs`)
  - `src/lease/` takeover lease, requests, writer pen and notes
  - `src/limits/` settings, start gate, file size check and idle rule
  - `src/project/` project rules: left-out names (`exclude.rs`), the size check (`size.rs`), the one Mac port (`port.rs`) and the `.pasokon.json` parser (`manifest.rs`, `ready_url.rs`)
  - `src/registry/` space ids, saved state (with remote addresses), workspaces, resolution and reconciliation
  - `tests/{shared,lease,limits,project,registry,vault}/` tests grouped by the same topics
- `crates/pasokon/` the `pasokon` binary:
  - `src/main.rs` picks the command
  - `src/catalog/` the tool catalog shared by the CLI and MCP: tool metadata, schema cleaning, TypeScript signatures and search
  - `src/doctor/` `pasokon doctor`: ordered checks and result (`checks.rs`), PATH (`path.rs`), service (`service.rs`), Docker, memory and image (`docker.rs`), script engine (`scripts.rs`) and plain/JSON output (`print.rs`)
  - `src/cli/` the `pasokon` CLI: clap arguments (`args/`, including `args/run.rs`, `args/mcp.rs` and the `project` group in `args/project.rs`), command-to-tool requests (`request/`, including the five browser commands and `request/project.rs`), stdin input, output and exit codes (`output/`), and `tools list|search|describe` (`tools.rs`); `script.rs` runs `pasokon run` with signals, pictures and reports
  - `src/client/` the shared daemon client: `daemon.json` and `mcp.json`, caller identity, one-request HTTP, tool calls (`tool_at`), `for_space`, time limits (`limit.rs`), retries, errors and waiting for a person (`takeover.rs`); no printing, exit codes or clap
  - `src/codemode/` the in-process QuickJS-NG script engine shared by `pasokon run` and MCP `execute`: constants (`limits.rs`), `Report`/`ScriptError`/`Image` and error classification (`report.rs`), ending and result serialization (`ending.rs`), log and result caps (`text.rs`), pausable wall clock (`clock.rs`), the one stop and poll tracker (`stop.rs`), the caller's overdue watch (`watch.rs`), one run's Space/epoch/call count/slots/takeover lock and logging (`session.rs`), issued error table (`issued.rs`), active waits (`active.rs`), tool calls (`calls.rs`), `requestHumanTakeover` (`takeover.rs`), picture checks (`images.rs`), JSON value and half-character checks (`json.rs`), native bridge functions (`bridge.rs`), `prelude.js`, the script thread/runtime/evaluation (`thread.rs`, `engine.rs`) and the bridge-free check (`self_check.rs`)
  - `src/backend/{cua,fake}/` the Docker Space backend through Cua, including each Space's own container console logs and Mac port rules (`network.rs`), behind one trait, plus its in-memory fake for tests
  - `src/backend/lume/` the macOS backend's download: `download/` fetches Cua's pinned image manifest, layer cache files and gateway package with resumable hashed parts, honest progress, the disk check, cancel and a no-follow file layer (`pins.rs`, `manifest.rs`, `registry.rs`, `token.rs`, `blob.rs`, `attempt.rs`, `gateway.rs`, `room.rs`, `job.rs`, `watch.rs`, `files.rs`, `lock.rs`, `store.rs`, `error.rs`, `mod.rs`)
  - `src/remote/` remote computers: address parsing (`address.rs`), tokens (`token.rs`), connecting and desktop checks (`connect.rs`), fixed trouble kinds and sentences (`trouble.rs`), the in-memory remote table (`registry.rs`) and test-shortened limits (`limits.rs`)
  - `src/daemon/` the local service:
    - `hub/` saved state, Space operations, the Mac port (`port.rs`, `port_support.rs`), control, agent calls, person input admission and release, container logs, snapshots, project state (`project_types.rs`, `project.rs`, `project_live.rs`, `project_saved.rs`, `project_route.rs`, `project_view.rs`), close, and remote computer creation, tokens and checks (`remote.rs`, `remote_checks.rs`), plus `host_ports.rs` for who listens on a Mac port
    - `gate/` agent and person call admission (`run.rs`, `actor.rs`, `running.rs`) and cancellation; `store/` state file; `timers/` periodic work (expiry, idle pause, Docker refresh, remote checks, late saves)
    - `atomic_file.rs` the shared 0600 temporary-file write and rename
    - `auth/` random tokens and the 0600 `daemon.json` info file
    - `desktop/` cua-spacesd connections, driver calls, held-input hands, look, input, window management, `viewer/` (live H.264, JPEG stills, the one viewer and its agent pointer actions), `person/` (a person's mouse and keyboard), `clipboard/` (the Mac's pbpaste and pbcopy, send and fetch for a person), `command/` (runner, start, stop by tag, exit status and bounded output), `browser/` (browser tools and the embedded Python helper), `files/` (desktop file tools, transfers, guest paths and host folder walks) and `project/` (workspace project sync and dev server: `scan.rs`, `rules.rs`, `listing.rs`, `pack.rs`, `guest/` with `common.py`, `begin.py`, `unpack.py`, `commit.py`, `main.py`, `program.rs` and `answer.rs`, `guest.rs`, `workspace.rs`, `run.rs`, `entry.rs`, `outcome.rs`, `person.rs`, `sync.rs`, `manifest_file.rs`, `busy.rs`, `cleanup.rs`, `errors.rs`, `setup.rs`, `commands.rs`, `job.rs`, `launch.rs`, `server.rs`, `sweep.rs`, `sweep.sh`, `ready.rs`, `ready.py`, `status.rs`, `answer.rs`, `timing.rs`, `test_limits.rs`)
    - `external/` what an external viewer page is: one-time nonces, page sessions, the one registry, pinned page files and their hashes, OpenMedia answer reading, closing and the bar, and the session watchers
    - `project_watch/` the two watchers started and ended with the server: `file.rs` follows each computer's `.pasokon.json`, `server.rs` follows the dev server
    - `server/` loopback HTTP API: per-role guard, safe extractors, paths, operator routes (including the viewer, person input, clipboard, container logs, the external link and the project run/output routes), agent routes (info and `tools/{name}` over the eight category files including project), the `/x` external viewer surface (its guard, page files, watch route, six calls, WebSocket and upstream client), and wire JSON shapes (including the snapshot's `project`)
    - `process/` daemon startup: environment re-exec (with loopback `NO_PROXY`), private folders, lock, stdin settings line, the 0600 `mcp.json` mode file, signals and ordered shutdown
    - `log.rs` one-line stderr events with no user text
  - `src/mcp/` the `pasokon mcp` stdio server on rmcp 3.4.1: runtime, signals, stdin end and exit code (`serve.rs`, `input.rs`), the hand-written `ServerHandler` for both modes (`server.rs`), the two tool definitions and fixed texts (`tools.rs`), `search` (`search.rs`), `execute` with runs, progress and cancel (`execute.rs`), the hidden child command and its lines (`child.rs`, `spawn.rs`, `wire.rs`), the catalog as direct tools (`direct.rs`), and replies with text, image blocks and errors (`answer.rs`)
  - `tests/{client,cli}/` shared client and CLI binary tests
  - `tests/codemode/` QuickJS script tests: catalog, limits, isolation, control, pictures, errors, notes and native built-ins
  - `tests/doctor/` `pasokon doctor` tests with a fake Docker socket and service, private HOME, PATH and folders
  - `tests/mcp/` MCP binary tests over raw JSON lines: handshake, search, execute, stopping, notes, concurrency and progress, direct mode, privacy and child processes
  - `tests/catalog/` tool table, cleaned schema, signature, search and CLI case checks
  - `tests/agent/project/` project tests: core sync rules through the in-process harness, a fake desktop that runs the real `guest/` program (`common.py`, `begin.py`, `unpack.py`, `commit.py`, `main.py`, joined by `guest/program.rs`) on a temporary folder plus long-running processes (list, attach, group signals), setup, server, status, person routes (`routes.rs`, `person_run.rs`, `person_cancel.rs`), failures (`failure.rs`), replacement (`replace.rs`, `guest_replace.rs`), watchers (`watchers.rs`), lifecycle (`lifecycle.rs`), post-review fixes (`fixes.rs`, `fixes_watch.rs`, `fixes_runs.rs`), direct guest tests and privacy
  - `tests/remote/` remote computer tests: address and token rules, creating, redirects, refusals, delete, reopening and tokens, checks, agent tools, takeover, person input and viewer, privacy and TLS child processes
  - `tests/{backend,daemon,server,process,agent,viewer,external,live_docker,fixtures}/` backend, hub, in-process server, agent desktop-tool, viewer, external viewer, person input and clipboard tests, command, browser and file tests, ignored live Docker tests (including agent tools, commands, files, project sync and its 90 MB Caddy run in `tests/live_docker/project.rs`, project setup in `tests/live_docker/project_setup.rs`, the Mac port preview in `tests/live_docker/port.rs`, browser, the CLI, `pasokon run`, MCP in `tests/live_docker/mcp.rs`, the viewer, the external viewer with its headless Chrome page check and the clipboard) and fixtures
  - `tests/lume_download/` macOS image download tests over a small loopback HTTP server, and `tests/live_lume_download.rs`, its ignored live test for the real manifest, smallest layer and gateway
  - `tests/support/` shared test helpers: the in-process agent harness (`harness.rs`), HTTP, prepared and recording loopback servers, `daemon.json` writing, and checks
- `examples/remote-docker-server/` example Linux VM server for a remote computer: Compose, Caddy, routes, firewall script and README
- `plugin/` Orca plugin:
  - `orca-plugin.json` manifest
  - `src/worker/` the real worker: `main.ts`, `deps.ts`, `sidecar/` (find, one run, supervisor types, supervisor, update, doctor), `daemon/` (client, errors, watch), `state/` (map, health with update and doctor rows, publisher), `workspaces/` (list, follow, sync), `requests/` (register and each request), `remote/` (saved remote tokens and giving them to the service), `viewer/` (records, stream, slot, agent pointer, hold), `launch-hook.ts`, `attention.ts`, `settings.ts`, `recheck.ts`, and `testing/` (fake daemon, fake child script, fake spawn, rig)
  - `src/ui/` the two pages (`panel/`, `tab/`) and their parts, with the frozen `src/protocol.ts` above it
  - `test-fixture/` the stand-in worker, scenarios, pages, media and headless Chrome checks
- Wiki: `.sstack/wiki/` (start at `.sstack/wiki/architecture.md`; project sync is in `.sstack/wiki/project-sync.md`, project setup and the dev server in `.sstack/wiki/project-setup-service.md`; the generated index is `.sstack/wiki/index.md`).

## Checks (all must exit 0)

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy -p pasokon --lib --bins --locked -- -D warnings
cargo test --workspace --locked
```

Needs Docker; run when `src/backend` changes:

```sh
H=$(mktemp -d) && env CUA_HOME="$H" DO_NOT_TRACK=1 CUA_TELEMETRY=0 cargo test -p pasokon --test live_docker --locked -- --ignored --test-threads=1
```

The plugin's checks, from the repo root:

```sh
orca plugin types plugin                         # writes plugin/.orca/types, which Git ignores
(cd plugin && npx -p typescript tsc -p .)        # type check
orca plugin test plugin
orca plugin validate plugin
node plugin/test-fixture/build.mjs               # builds the fixture plugin in test-fixture/.build
orca plugin validate plugin/test-fixture/.build
orca plugin test plugin/test-fixture/.build
orca plugin check plugin/test-fixture/.build
node plugin/test-fixture/checks/run.mjs          # page checks in headless Chrome
```

## Rules

- `pasokon-core` never depends on Cua, the network or the file system.
- Group code into folders by topic, with one job per file. Aim for at most 250 lines per source file; mod.rs holds only modules and re-exports.
- Pin Cua versions with `=` and commit `Cargo.lock`.
- Never log input, clipboard, notes, reasons, screenshots, tokens, commands, output, paths or file contents.
- Tests never touch `~/.cua` or containers they did not create.
