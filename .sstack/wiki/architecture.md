---
summary: Parts of pasokon, who talks to whom, the two keys, the Mac port preview, what is in main and where to start a change
paths: crates/pasokon/src/main.rs, crates/pasokon/src/lib.rs, crates/pasokon/src/daemon/mod.rs, crates/pasokon/src/cli/**, crates/pasokon/src/client/**, crates/pasokon/src/codemode/**, crates/pasokon/src/mcp/**, crates/pasokon/src/daemon/external/**, crates/pasokon/src/daemon/server/external/**, crates/pasokon/tests/cli/**, crates/pasokon/tests/client/**, crates/pasokon/tests/codemode/**, crates/pasokon/tests/mcp/**, plugin/orca-plugin.json, plugin/src/worker/main.ts
updated: 9140eac
---

# Architecture

pasokon gives an Orca workspace its own Docker desktop, driven by agents through tools and taken over by a person. In
`main` the Rust side is a pure rules crate, a Docker/Cua backend, one `pasokon daemon` service with a loopback HTTP
API and agent desktop tools, the `pasokon` CLI with its shared daemon client, and the `pasokon mcp` stdio server. The
Orca worker and plugin manifest are in `plugin/`.

```mermaid
flowchart LR
  UI["Orca UI: sidebar and tab"] <-->|"protocol.ts"| W["Orca worker"]
  W -- "operator key: /v1/operator" --> D["pasokon daemon"]
  A["Agents: pasokon CLI, pasokon mcp, direct HTTP"] -- "agent key: /v1/agent/tools" --> D
  D --> C["pasokon-core rules"]
  D --> H["Hub: state.json, operations, gate"]
  H --> T["SpaceBackend trait"]
  T --> B["DockerBackend: embedded Cua SDK"]
  T --> F["FakeBackend: tests only"]
  B --> DK["Docker container pasokon-<id>: cua-spacesd and desktop"]
  D --> I["daemon.json: agent key and port"]
```

## Parts and who talks to whom

- **Agents** call the daemon's `/v1/agent/tools/{name}` route with an agent key. The 35 tools sit in one table in
  `crates/pasokon/src/daemon/server/agent/tools/mod.rs` with catalog metadata and search in `crates/pasokon/src/catalog/`;
  `dispatch.rs` runs the entry it finds (`crates/pasokon/src/daemon/server/agent/dispatch.rs:20-30`). The `pasokon` CLI drives
  them through the shared `src/client/`, and `pasokon tools` reads the catalog without a daemon; `pasokon run` executes
  plain async JavaScript in an in-process QuickJS engine (`src/codemode/`) that can call only the same daemon tools;
  `pasokon mcp` serves `search` and `execute` over stdio or every tool directly (`src/mcp/`), and agents can still call
  the HTTP route directly. Desktop calls
  pass the [hub](daemon-hub.md) gate; the server is in [daemon-server-and-tools](daemon-server-and-tools.md), the tool
  route, commands and files are in [agent-tools](agent-tools.md), the browser tools are in
  [agent-browser](agent-browser.md), the CLI and client are in [cli-and-client](cli-and-client.md), scripts and
  `pasokon run` are in [codemode](codemode.md), the MCP server is in [mcp](mcp.md), and the workspace project sync is in
  [project-sync](project-sync.md); project setup and the dev server are in [project-setup-service](project-setup-service.md).
- **The Orca worker** (`plugin/src/worker/main.ts:1`) starts the daemon as a child, sends the
  settings line on stdin, holds the operator token in memory, writes the page key to Orca's secrets
  and guards the keyed requests, maps the daemon's snapshot and answers every request of
  `plugin/src/protocol.ts`. It is tested over a fake loopback daemon and against the real binary;
  see [orca-worker](orca-worker.md). The fixture (`plugin/test-fixture/worker.ts:1`) remains for the
  UI page checks.
- **The daemon** owns saved state, starts and stops desktops through the backend, enforces control
  and limits, and serves both keys. Its HTTP surface is `/v1/operator`, `/v1/agent` and the
  external viewer's `/x` with its own guard ([external-viewer](external-viewer.md))
  (`crates/pasokon/src/daemon/server/router.rs:101`). `--version` and `pasokon daemon --stdio-parent` are handled
  before clap; every other command goes to the CLI (`crates/pasokon/src/main.rs:5-22`,
  `crates/pasokon/src/cli/run.rs:17-51`).
- **`pasokon-core`** holds pure rules with no Cua, network or file system: the lease, limits, start
  gate, project rules, Space ids and lookup, saved state and reconciliation, and one-time codes from authenticator secrets
  (`crates/pasokon-core/src/vault/totp.rs`). The daemon applies them; see [control-and-limits](control-and-limits.md).
- **The Docker and Cua backend** sits behind the `SpaceBackend` trait so the daemon can run on the
  in-memory fake in tests and the real Docker backend in production
  (`crates/pasokon/src/backend/space_backend.rs:9-67`). `DockerBackend` embeds Cua's SDK, creates
  the pinned Linux container and connects to its `cua-spacesd`; the real-desktop traps are in
  [cua-gotchas](cua-gotchas.md).
- **The desktop** is one `pasokon-<16hex>` Docker container per Space, with `cua-spacesd` and its
  X desktop inside (`crates/pasokon-core/src/registry/space_id.rs:34-43`). Cua's firewall blocks
  host and other-Space network access by default (`.sstack/runs/cua-orca-plugin-20261230-1622/b0-findings.md:573-575`).

## The two keys

Both keys are 32 random bytes as 64 lowercase hex, made new at each daemon start and compared in constant time
(`crates/pasokon/src/daemon/auth/tokens.rs:6-34`).

| Key | Where it goes | What it may do |
|---|---|---|
| Operator | Printed once on stdout in the daemon's ready line; held by the Orca worker by design (`crates/pasokon/src/daemon/process/run.rs:101-107`). Never in `daemon.json` | `/v1/operator`: read snapshot and long-poll; create Space; run start, resume, restart, suspend, stop, reset, delete, keep; take and hand back control; send or fetch the clipboard for a person; attach, stop or delete an orphan; sync or remove workspaces; change settings (`crates/pasokon/src/daemon/server/router.rs:48-72`) |
| Agent | Written to the 0600 `daemon.json` in the data folder, readable by local agent clients (`crates/pasokon/src/daemon/auth/info_file.rs:14-22`, `crates/pasokon/src/daemon/process/run.rs:92-100`). Never on stdout | `/v1/agent/info` and `/v1/agent/tools/{name}`: the 35 desktop, look, manage, input, command, browser, file, project and takeover tools (`crates/pasokon/src/daemon/server/router.rs:73-78`, `crates/pasokon/src/daemon/server/agent/tools/mod.rs:17-39`) |

A key for one route group is refused on the other. Both require the exact loopback `Host` and refuse any `Origin`
(`crates/pasokon/src/daemon/server/guard.rs:18-52`); details are in
[daemon-server-and-tools](daemon-server-and-tools.md).

## In main, and still missing

In `main`: `pasokon-core` with lease, limits, start gate, registry, one-time codes and their tests; `pasokon` with the Cua Docker
backend, failing/holdable fake, shared backend contract, ignored live Docker tests, the hub with reconciliation and
timers, the gate, state store, auth, desktop tools, HTTP server and process lifecycle, the CLI with its shared
daemon client, the Code Mode QuickJS engine with its `pasokon run` command, and the MCP stdio server `pasokon mcp`. On
the plugin side the worker, manifest, real pages, `plugin/src/ui` and `plugin/test-fixture` are present. The external
viewer page surface is in the daemon and worker; see [external-viewer](external-viewer.md). The computer logs are in:
the operator route reads only each Space's own container console and the worker answers `space.logs`. Project runs are in:
the daemon's project routes and state, and the worker's `project.run`, `project.output` and `project.port` (see
[project-setup-service](project-setup-service.md) and [orca-worker](orca-worker.md)). Remote
computers are in the service, hub and plugin worker; see [remote-computers](remote-computers.md). The Mac port
preview is in the service route, hub, Cua backend and live test; see [port-preview](port-preview.md),
[daemon-hub](daemon-hub.md), [daemon-server-and-tools](daemon-server-and-tools.md) and [cua-gotchas](cua-gotchas.md).

Missing from `main`:

- **Other requests.** `teleport.*` still answer
  `not_supported` with "This isn't here yet." ([orca-worker](orca-worker.md)); the worker's vault saves, lists and
  deletes credentials, though no agent can use one yet and there are no approvals ([vault](vault.md)). The clipboard is in:
  its two operator routes move text for a person and only its size reaches the page
  ([daemon-viewer-and-input](daemon-viewer-and-input.md)). The external viewer is in
  ([external-viewer](external-viewer.md)).
- **Other backends.** `Lume` is an enum value without a backend
  (`crates/pasokon-core/src/registry/record.rs:8-17`). The command, five file tools and five browser
  tools are in the tool table (`crates/pasokon/src/daemon/server/agent/tools/`); the browser is
  described in [agent-browser](agent-browser.md).

## Where to start

| Task | Open |
|---|---|
| Lease, limits, start gate, Space lookup, idle rule | [control-and-limits](control-and-limits.md) |
| CLI, shared client, retries and exit codes | [cli-and-client](cli-and-client.md) |
| Code Mode scripts, limits, stopping, report, `pasokon run` | [codemode](codemode.md) |
| MCP server, code and direct modes, stopping and privacy | [mcp](mcp.md) |
| Hub operations, state file, reconciliation, call gate | [daemon-hub](daemon-hub.md) |
| Daemon start/stop, HTTP checks and errors | [daemon-server-and-tools](daemon-server-and-tools.md) |
| Agent tool route, connection, input, commands, files | [agent-tools](agent-tools.md) |
| Workspace project sync, guest steps, limits and tests | [project-sync](project-sync.md) |
| Project setup, .pasokon.json, dev server and ready checks | [project-setup-service](project-setup-service.md) |
| Browser tools, Chromium helper, privacy and cookies | [agent-browser](agent-browser.md) |
| Real Docker/Cua traps and the backend | [cua-gotchas](cua-gotchas.md) |
| macOS image and gateway download: pins, resume, hashes, cancel | [macos-image](macos-image.md) |
| Orca worker, manifest and requests | [orca-worker](orca-worker.md) |
| UI wiring and worker protocol | [ui-architecture](ui-architecture.md) |
| Live picture, profiles and reopening | [viewer-and-video](viewer-and-video.md) |
| Remote computers, addresses, tokens and checks | [remote-computers](remote-computers.md) |
| One Mac port for a computer, route and backend | [port-preview](port-preview.md) |
| Daemon viewer routes and person input | [daemon-viewer-and-input](daemon-viewer-and-input.md) |
| External viewer pages, keys and closing | [external-viewer](external-viewer.md) |
| Takeover strip, input queue and held keys | [input-and-takeover-ui](input-and-takeover-ui.md) |
| Sidebar, full tab and `.pasokon` file | [sidebar-and-tab](sidebar-and-tab.md) |
| Focus when something changes by itself | [focus](focus.md) |
| UI fakes, fixture worker and headless checks | [plugin-testing](plugin-testing.md) |
