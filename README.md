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
