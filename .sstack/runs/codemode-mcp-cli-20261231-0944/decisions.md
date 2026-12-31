# Decisions — `pasokon` Code Mode (MCP + CLI)

> Planned repo ticket path once confirmed: `.sstack/runs/codemode-mcp-cli-20261231-0944/decisions.md` in `/Users/simon.nguyen/pasokon/pasokon` (to be committed by Engineering Lead on handoff; Captain does not edit repo files directly).

## PROBLEM

`pasokon` already exposes ~30 computer-use tools (desktop observe/AX, windows, mouse, keyboard, takeover, shell commands, files, browser CDP). Advertising all ~30 full JSON schemas on every MCP turn consumes ~4–6k prompt tokens per turn, and multi-step computer-use workflows (inspect accessibility tree, locate element, click, poll until state changes, take screenshot) force many LLM round trips and dump large intermediate trees into the model context.

## AFFECTED USERS AND SYSTEMS

- **Users:** Simon and every Orca coding/computer-use agent connecting to `pasokon` via MCP or CLI.
- **Systems touched:**
  - Repo: `/Users/simon.nguyen/pasokon/pasokon` (private GitHub `cobeo2004/pasokon`, `"máy tính group"`).
  - Rust binary `crates/pasokon`: embedded QuickJS-NG (`rquickjs`) script runner, generated tool catalog (`search` / `list` / `describe`), `pasokon mcp` server (`codemode` default + `--mode direct` fallback), `pasokon tools` & `pasokon run` CLI commands, and `pasokon doctor`.
  - Existing daemon HTTP route (`POST /v1/agent/tools/{name}` + takeover lease gate) — reused as the single enforcement boundary for every tool call inside a script.
  - Orca plugin settings (`mcpMode: "codemode" | "direct"`, default `"codemode"`) in the upcoming Orca worker slice.
  - Repo sstack wiki (`.sstack/wiki/codemode-and-mcp.md`, linked from `architecture.md` and `daemon-server-and-tools.md`).

## CONSTRAINTS

- **Single Rust binary:** `rquickjs` compiles statically into `pasokon` with zero external Node/Deno runtime dependency.
- **Takeover lease integrity:** Scripts must never bypass `POST /v1/agent/tools/{name}` or the daemon's takeover lease; human takeover must immediately halt running scripts.
- **Privacy & token isolation:** The agent bearer token never enters the JS realm; script source, typed text, and `console.log` contents are never written to daemon or Orca logs.
- **No disruption to in-flight slices:** Active browser (`5c`) and direct CLI (`item:836`) builders finish uninterrupted; Code Mode folds into the upcoming MCP + `pasokon tools`/`run` slices.
- **Modularity & wiki rules:** Follow `AGENTS.md` folder/file-size conventions (topic folders, ~250 lines max per file) and update `.sstack/wiki/` with `sstack-wiki stamp/index/lint` (0 errors).

## GOAL

Add Cloudflare-style Code Mode (`search` + sandboxed `execute`) to `pasokon` MCP (as default, with `--mode direct` fallback) and CLI (`pasokon tools` + `pasokon run`) using an embedded QuickJS-NG (`rquickjs`) runtime so agents discover only needed tool signatures and run multi-step desktop workflows in one low-token turn while strictly obeying the takeover lease.

## DONE WHEN

1. `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked` pass all unit and integration tests covering all six verification groups in **R11** (catalog parity, hard limits, sandbox isolation, takeover/disconnect interrupts, native MCP image blocks, error reporting).
2. `pasokon mcp` in default Code Mode advertises only 2 tools (`search`, `execute`) with total MCP tool-list schema overhead `<= 1,500` tokens, while `pasokon mcp --mode direct` exposes all individual tools.
3. Live local Docker smoke tests pass for both MCP (`search` → multi-step `execute` with screenshot image block + human takeover/handback) and CLI (`pasokon tools search` + `pasokon run`), leaving zero leftover containers.
4. `.sstack/wiki/codemode-and-mcp.md` is stamped, cross-linked, and `sstack-wiki lint --scope repo` exits with `0` errors.

## REQUIREMENTS

- **R1 (MCP Dual Mode, Code Mode Default):** `pasokon mcp` defaults to Code Mode exposing only two MCP tools — `search` and `execute` — and supports `--mode direct` (wired to Orca plugin setting `mcpMode: "codemode" | "direct"`, default `"codemode"`) to expose all individual tools when needed.
- **R2 (CLI Code Mode Surface):** Preserve all direct CLI commands (`pasokon click`, `pasokon exec`, etc.) and add `pasokon tools list|search|describe` plus `pasokon run <file | -e '...' | ->` sharing the exact same Rust catalog and sandbox runner as MCP.
- **R3 (Zero-Drift Registry Catalog & `search`):** Generate the `search` catalog directly from the daemon's real tool registry (`query`, optional `category`, `includeSchema`). Empty queries list categories and tool names; targeted queries return compact TypeScript `.d.ts` function signatures, 1-line descriptions, and short examples. Every registered daemon tool is discoverable in `search` and callable on `pasokon.*`.
- **R4 (Embedded QuickJS-NG Sandbox):** Embed `rquickjs` statically inside `pasokon` running plain async JavaScript (with `.d.ts` signatures from `search`). Every `execute` / `pasokon run` call creates a **fresh, ephemeral runtime** destroyed on exit so zero JS state leaks across runs.
- **R5 (Native MCP Image Blocks from `execute`):** Support returning screenshots as native MCP `image` content blocks (via `pasokon.attachImage(shot)` or returning a screenshot result directly), capped at **4** images per run, rather than dumping raw base64 into JSON text.
- **R6 (Hard Resource Limits):** Enforce per-run caps: **32 MiB** JS heap (`set_memory_limit`), **512 KiB** stack, **64 KiB** max script input size, **64 KiB** max combined return JSON + `console.log` text output (truncated cleanly with `truncated: true`), max **50** `pasokon.*` tool calls per run (`tool_call_limit_exceeded`), max **4** concurrent in-flight tool calls, and **60 s** default wall timeout (configurable up to **300 s**), pausing the wall-clock timer while waiting inside `pasokon.requestHumanTakeover(...)`.
- **R7 (Hard Takeover Interrupt & Cancellation):** Every `pasokon.*` call routes through the daemon's `POST /v1/agent/tools/{name}` gate. When a human takes control (`human_in_control`) or the MCP client / CLI caller disconnects, immediately cancel all in-flight daemon HTTP calls (triggering daemon `caller_gone` + held-key release) and **hard-interrupt** the QuickJS engine (`set_interrupt_handler`, uncatchable by JS `try/catch`). `await pasokon.requestHumanTakeover(...)` inside a script waits cleanly and resumes with `{ handedBack: true, humanNote }` on handback.
- **R8 (Structured Partial-Progress Errors):** Any JS syntax/runtime error, tool failure, limit hit, timeout, takeover interrupt, or cancellation returns a structured payload `{ ok: false, error: { code, message, line? }, logs, callsMade }` preserving exact daemon error codes (`human_in_control`, `space_busy`, `timeout`, etc.) and `console.log` lines captured before stopping.
- **R9 (Sandbox Security & Human Privacy):** Expose **only** a frozen `pasokon` object, bounded in-memory `console` (`log`/`warn`/`error`), and cancellable `sleep(ms)` inside JS (no `fs`, `net`, `fetch`, `os`, `env`, `process`, or module imports). Keep the daemon bearer token strictly inside Rust host closures (unreachable from JS). Never log script source or `console.log` contents to daemon/Orca logs (metadata only: duration, `callsMade`, outcome code). Drop any in-flight screenshot if interrupted by `human_in_control`.
- **R10 (Operability & Wiki):** `pasokon doctor` checks and reports embedded QuickJS sandbox readiness/version. Add `.sstack/wiki/codemode-and-mcp.md` cross-linked from `architecture.md` and `daemon-server-and-tools.md`, stamped and linted with `sstack-wiki`.
- **R11 (Verification Suite):** Automated tests covering all 6 groups: (1) zero-drift catalog parity (`search` ↔ `execute` ↔ daemon registry); (2) hard limit enforcement (`while(true){}`, huge-array OOM, >50 tool calls, >64 KiB output, >4 images); (3) sandbox isolation (no host fs/net/env/token access); (4) mid-loop takeover hard-interrupt (even inside `try/catch`), `requestHumanTakeover` timer pause + note return, and client-disconnect abort; (5) native MCP `image` content block output; (6) live local Docker smoke test for MCP `search`+`execute` and `pasokon run`.

## FAILURE MODES AND LIMITS

| Case | Expected Behaviour | Requirement |
|---|---|---|
| Infinite JS loop (`while(true){}`) | `set_interrupt_handler` terminates execution promptly at wall timeout; returns structured `script_timeout` + captured logs | R6, R8 |
| Memory-bomb script (`new Array(1e9)`) | QuickJS `32 MiB` heap cap rejects allocation cleanly without crashing `pasokon`; returns `script_oom` | R6, R8 |
| Runaway tool loop (>50 `pasokon.*` calls) | 51st call refused before hitting daemon; script stops with `tool_call_limit_exceeded` + `callsMade: 50` + logs | R6, R8 |
| Script spawns >4 parallel `pasokon.*` promises | Bounded semaphore queues/caps at 4 in-flight HTTP calls (and daemon serializes mutating input per Space) | R6 |
| Script returns or logs >64 KiB of text | Output truncated cleanly at 64 KiB with `truncated: true`; process memory stays bounded | R6 |
| Script attaches >4 screenshots | 5th image refused or dropped with clear warning/error; at most 4 MCP `image` blocks returned | R5, R6 |
| Human clicks Take Control mid-script (even inside `try/catch`) | In-flight daemon HTTP calls cancelled immediately; JS hard-interrupted (uncatchable); any in-flight screenshot dropped; returns `human_in_control` + prior logs | R7, R8, R9 |
| Agent calls `await pasokon.requestHumanTakeover(...)` inside script | Wall-clock script timeout pauses while waiting on human; resumes with `humanNote` on handback (or returns `takeover_timeout` cleanly) | R6, R7 |
| MCP client disconnects or CLI receives SIGINT/SIGTERM mid-script | In-flight HTTP calls aborted (`caller_gone` releases held keys/buttons) and JS runtime hard-interrupted cleanly | R7 |
| Script attempts to read host files, network, env vars, or daemon token | No host globals or imports exist (`ReferenceError`/`undefined`); bearer token lives only in Rust closures | R9 |
| Script contains JS syntax or runtime error | Returns structured `{ ok: false, error: { code: "script_error", message, line }, logs, callsMade }` without crashing MCP server | R8 |
| MCP client cannot use Code Mode | Flip `mcpMode` to `"direct"` in Orca Settings (or run `pasokon mcp --mode direct`) to expose all individual tools | R1 |

## DECISIONS

- **Q1 (MCP default mode):** Code Mode (`search` + `execute`) by default, with `--mode direct` / Orca setting fallback.
- **Q2 (CLI surface):** Keep direct subcommands (`pasokon click`, `pasokon exec`, etc.) and add `pasokon tools list|search|describe` + `pasokon run <file | -e '...' | ->` sharing the same runner.
- **Q3 (Sandbox engine & language):** Statically embedded QuickJS-NG (`rquickjs`) running plain async JavaScript (with `.d.ts` signatures from `search`).
- **Q4 (Images from `execute`):** Return attached/returned screenshots as native MCP `image` content blocks (max 4 per run).
- **Q5 (Takeover & disconnect mid-script):** Hard-interrupt QuickJS (uncatchable by `try/catch`) + cancel in-flight HTTP calls on `human_in_control` or disconnect; `requestHumanTakeover` pauses script wall-clock timer and resumes on handback.
- **Q6 (`search` design):** Structured query over the Rust tool registry returning compact `.d.ts` signatures + descriptions + examples (zero drift).
- **Q7 (Sequencing):** Leave active browser (`5c`) and direct CLI builders untouched; fold Code Mode into the upcoming MCP + `pasokon tools`/`run` slices.
- **Q8 (Resource limits):** Fresh ephemeral runtime per run; 32 MiB heap, 512 KiB stack, 64 KiB script input, 64 KiB text output, 50 tool calls max, 4 concurrent in-flight calls, 60 s default wall timeout (max 300 s, paused during `requestHumanTakeover`).
- **Q9 (Failure & partial progress):** Cancel in-flight HTTP calls immediately and return structured `{ ok: false, error, logs, callsMade }` preserving daemon error codes.
- **Q10 (Security & privacy):** Frozen `pasokon`, bounded `console`, cancellable `sleep(ms)` only; bearer token stays in Rust closures; metadata-only logging; drop in-flight screenshots on `human_in_control`.
- **Q11 (Packaging & off-switch):** Static `rquickjs` inside single `pasokon` binary; Orca Settings `mcpMode: "codemode" | "direct"`; `pasokon doctor` sandbox check.
- **Q12 (Wiki):** Add `.sstack/wiki/codemode-and-mcp.md` linked from `architecture.md` and `daemon-server-and-tools.md`.
- **Q13 (Verification):** All 6 automated test groups required before clearing the PR.

## OUT OF SCOPE

- Full TypeScript compilation/type-stripping inside the sandbox (plain async JS with `.d.ts` signatures from `search` avoids bundling a TS compiler).
- Persistent JS state across separate `execute` calls (every run uses a fresh ephemeral runtime).
- Arbitrary JS execution inside `search()` (not needed for ~30–50 tools; structured registry search is simpler and zero-drift).
- Network/filesystem access from inside the JS sandbox (all desktop file/command/browser work goes through `pasokon.*` tools).

## OPEN

- Exact `rquickjs` crate version and feature flags (`bindgen`/`bundled` QuickJS-NG build check on macOS Apple Silicon) to pin during Engineering Lead's pre-plan research.
- Whether `pasokon run` (CLI) should also support saving attached images to `--out-dir <dir>` alongside JSON stdout (Engineering Lead can pick the cleanest CLI ergonomics in the plan).
