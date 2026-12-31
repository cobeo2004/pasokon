# pasokon

An Orca plugin that gives each workspace its own desktop computer, which agents drive through a CLI and MCP and a person can take over at any time. Work in progress.

## Install for now

1. Install the daemon binary with Rust 1.97.1, from this repository:

   ```sh
   cargo install --locked --path crates/pasokon
   ```

   The plugin finds `pasokon` in `PATH` or in `~/.cargo/bin`, `~/.local/bin`,
   `/opt/homebrew/bin` or `/usr/local/bin`. Computers need Docker running on this Mac.
2. Install the plugin folder `plugin/` in Orca (`orca plugin install plugin`), then approve the
   access Orca lists: `workspace:read`, `workspace:write`, `notifications:show` and
   `settings:own`. Orca only loads a trusted worker after that approval.

The clipboard is here: while a person has control, "Send my clipboard to this computer" and "Copy
this computer's clipboard to my Mac" move text through the daemon, and only its size reaches the
page. The teleport, external viewer and logs are not here yet; those requests answer that they are
not supported yet. `pasokon mcp` serves the tools over stdio in code mode (`search` and `execute`,
the default) or with `--mode direct`; see `.sstack/wiki/mcp.md`.
