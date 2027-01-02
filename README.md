# pasokon

An Orca plugin that gives each workspace its own desktop computer, which agents drive through a CLI and MCP and a person can take over at any time. Work in progress.

To host a computer on your own Linux VM, see [examples/remote-docker-server](examples/remote-docker-server/README.md).

## Install

1. Install the daemon binary with Rust 1.97.1, from this repository:

   ```sh
   cargo install --locked --path crates/pasokon
   ```

   The plugin finds `pasokon` in `PATH` or in `~/.cargo/bin`, `~/.local/bin`,
   `/opt/homebrew/bin` or `/usr/local/bin`. Computers need Docker running on this Mac. Run
   `pasokon doctor` to see what is missing and what to do:

   ```sh
   pasokon doctor
   ```
2. Install the plugin folder `plugin/` in Orca (`orca plugin install plugin`), then approve the
   access Orca lists: `workspace:read`, `workspace:write`, `notifications:show` and
   `settings:own`. Orca only loads a trusted worker after that approval.

   After installing a new `pasokon` program, use "Restart service" in the Pasokon panel in
   Orca to switch the running service to it.

The clipboard is here: while a person has control, "Send my clipboard to this computer" and "Copy
this computer's clipboard to my Mac" move text through the daemon, and only its size reaches the
page. The external viewer is here too: a one-time loopback link opens Cua's viewer page in the
browser through the daemon, view only unless the person holds control, and hand back closes it
(`.sstack/wiki/external-viewer.md`). The teleport and logs are not here yet; those requests answer
that they are not supported yet. Pasokon's MCP server comes by itself in every agent Orca starts; the "Tools for
agents" setting picks `codemode` (`search` and `execute`, fewer tokens) or `direct` (every tool by
itself) for agents started afterwards. If you added `pasokon mcp` to an agent by hand, remove that
entry or the agent sees it twice. `--mode` overrides the mode; when left out, `pasokon mcp` reads
the 0600 `mcp.json` the daemon keeps in its data folder and uses `codemode` when it is missing,
unreadable or holds an unknown word; see `.sstack/wiki/mcp.md`.

## Open one Mac port

A person can let one Docker computer reach one port of this Mac's localhost, for example a dev
server, so the browser inside the computer can open it. The operator route
`PUT /v1/operator/spaces/<id>/port` takes `{"port": 5173}` or `{"port": null}`, and the snapshot
shows the open port as `hostPort`. Only ports 1024 to 49151 can be opened; reserved ports and ports
used by Orca, Docker, remote-access or other protected programs and system services are refused.
The dev server must listen on 127.0.0.1 on that port. It is one port per computer, kept through a
pause, and it is off after a stop, a delete, a reset, a restart and after every start of the
service. While the port is open, agents in that computer can use whatever answers on it; the
program check works by name. See `.sstack/wiki/daemon-hub.md` and
`.sstack/wiki/daemon-server-and-tools.md`.
