# pasokon

An Orca plugin that gives each workspace its own isolated desktop computer,
driven by agents through a CLI and MCP and taken over by a person at any time.

## Layout

- `Cargo.toml`, `rust-toolchain.toml` (Rust 1.97.1), `Cargo.lock`
- `crates/pasokon-core/` pure rules (no network, no Cua):
  - `src/shared/` errors and the private string wrapper
  - `src/lease/` takeover lease, requests, writer pen and notes
  - `src/limits/` settings, start gate, file size check and idle rule
  - `src/registry/` space ids, saved state, workspaces, resolution and reconciliation
  - `tests/{shared,lease,limits,registry}/` tests grouped by the same topics
- `crates/pasokon/` the `pasokon` binary (`src/backend/`, `src/daemon/`, `src/cli/`, `src/mcp/`, `tests/`)
- `crates/b0-spike/` throwaway proofs of the Cua assumptions on a real desktop
- `plugin/` Orca plugin manifest, worker, UI and shared protocol

## Checks (all must exit 0)

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

The plugin's checks, from the repo root:

```sh
orca plugin types plugin                         # writes plugin/.orca/types, which Git ignores
(cd plugin && npx -p typescript tsc -p .)        # type check
orca plugin test plugin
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
- Never log input, clipboard, notes, reasons, screenshots or tokens.
- Tests never touch `~/.cua` or containers they did not create.
