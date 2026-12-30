# Decisions — `pasokon` (Cua Computer-Use Plugin for Orca)

> **Amended 30 Dec 2026.** Simon approved the recon adjustments. They are written into the text below and listed under AMENDMENTS.
> Where an older sentence disagrees with AMENDMENTS, AMENDMENTS wins.
>
> Planned repo ticket path once confirmed: `.sstack/runs/cua-orca-plugin-20261230-1622/decisions.md` in `/Users/simon.nguyen/pasokon/pasokon` (to be committed by the crew on handoff; Captain does not edit repo files directly).

## PROBLEM

Today, Orca coding agents share the host desktop (or have no isolated GUI environment at all), so agents cannot safely operate full desktop applications, browsers, and native GUIs in parallel without colliding with the human user or each other — and there is no clean, in-Orca way to watch an agent's computer live, step in to handle a login/2FA/CAPTCHA/decision, and hand control straight back to the agent.

## AFFECTED USERS AND SYSTEMS

- **Users:** Simon (and future Orca users on macOS Apple Silicon first, Linux/Windows later) running one or more coding/computer-use agents in Orca.
- **Systems touched:**
  - Repo: `/Users/simon.nguyen/pasokon/pasokon` (Orca project `pasokon`, tracked in `"máy tính group"`, GitHub-only workflow).
  - Orca Plugin (`trusted-worker` TypeScript worker, `ui: "html"` right-sidebar panel with `whenHidden: "keep"`, full-pane `customEditors` tab, `statusBarItems`, `settings`, `hooks`, `events`, and `contributes.mcpServers`).
  - Rust companion sidecar & CLI (`pasokon`) built on `trycua/cua` crates (`cua-sdk`, `cua-spacesd-client`, QUIC Media Wire v2 client).
  - Local/remote Space runtimes (`cua-spacesd` on `:3211` gRPC/gRPC-Web + `:3212` QUIC Media Wire v2, `cua-driver`, Docker Linux desktops, Lume macOS/Linux VMs, Cua Cloud, remote `cua-spacesd` URLs).

## CONSTRAINTS

- **Orca plugin runtime (`engines.orca >= 1.4.291`):**
  - `sandboxed-ui` panels and custom editors have **no direct network access**; all video frames and human input events for in-Orca viewing must pass through the plugin worker IPC bridge.
  - Worker-to-panel pushes (`orca.panels.post`) are capped at **256 KiB per message** and **200 posts / 10 s (20 fps max)**, JSON-encoded; `orca.plugin.request` responses cap at **1 MiB**.
  - Total plugin bundle size is capped at **50 MiB** (so compiled Rust binaries must live outside the plugin folder and be installed/version-checked separately).
  - `agent.launch.before` hooks run on the desktop host and must leave SSH, WSL, and `runtime:` launches untouched.
- **Cua licensing & crates:**
  - `cua-sdk`, `cua-driver`, `lume`, and CLI are **MIT**; `cua-spacesd` / Cua Spaces are **FSL-1.1-MIT** (permitted for self-hosting and building Orca plugins; converts to MIT after 2 years).
  - Rust crates (`cua-sdk`, `cua-spacesd-client`) are pinned via git tags (`cua-sdk-v<version>`) using the repo's toolchain.
- **Crew & repo guardrails:**
  - All `pasokon` items, lead handoffs, decisions, and updates route through `"máy tính group"`.
  - GitHub only (no Linear tickets unless Simon asks).
  - Ask Simon before pushing, opening PRs, or merging until he extends standing yeses for `pasokon`.
  - No glossary exists in `pasokon` yet (to be checked by Engineering Lead in `recon`; never invent an empty one).

## GOAL

Build an Orca plugin (`pasokon`) backed by a Rust `trycua/cua` sidecar that gives each Orca workspace (or persistent bot) its own isolated desktop computer controllable by agents via both CLI and MCP, with an in-Orca hybrid live viewer and a hard human takeover / handback loop.

## DONE WHEN

1. `orca plugin validate <dir> --json`, `orca plugin test <dir> --json`, `orca plugin check <dir> --json`, and `orca plugin shot` (sidebar panel + full-pane custom editor) all exit `0` with no errors.
2. `cargo test` passes all unit and mock-`cua-spacesd` integration tests (takeover preemption, `space_busy` contention, crash/orphan reconciliation, timeout, and frame backpressure).
3. An end-to-end smoke test on macOS boots a real local Docker Cua Space, auto-binds it to an Orca workspace, executes both `pasokon` CLI and `pasokon` MCP calls (`state`, `screenshot`, `click`, `type`, `exec`), renders live frames in Orca's viewer, enforces hard pause when human clicks **Take Control** and on agent `request_human_takeover`, resumes with human note on **Hand Back**, and tears down cleanly leaving zero unmanaged containers.

## REQUIREMENTS

- **R1 (Orca Plugin Surface & Clean Off-Switch):** Manifest v2 (`execution: "trusted-worker"`, `engines.orca >= 1.4.291`) contributing: right-sidebar `ui: "html"` panel (`whenHidden: "keep"`), full-pane custom editor tab, status bar item, Settings (`contributes.settings`), `agent.launch.before` hook, workspace/agent event listeners, and `contributes.mcpServers` registering `pasokon`. Total plugin bundle stays `< 50 MiB`. Disabling the plugin stops the sidecar and detaches MCP cleanly without deleting Spaces.
- **R2 (Rust Companion Sidecar):** Compiled Rust binary/daemon (`pasokon`) using `cua-sdk` and `cua-spacesd-client` (gRPC and the `/media` WebSocket on the Space's `:3211` port; no QUIC for local Docker, A4), shipped outside the plugin bundle, auto-detected on `PATH` (or installed via one-command setup / GitHub release download), and version-checked by the plugin worker on startup.
- **R3 (Pluggable Space Backends):** Unified backend interface supporting **local Docker** (Linux desktop) and **remote `cua-spacesd` URLs** first-class, with **Lume** (macOS/Linux VMs on Apple Silicon) supported via the same `cua-sdk` provider layer. Cua Cloud is dropped (A1).
- **R4 (Workspace-Bound & Standalone Persistent Spaces):** Default 1-to-1 Space binding per Orca workspace (persists across agent turns/restarts; prompts/cleans up on `workspace.removed`), plus standalone named persistent Spaces (`cua-bots` style) pinned independently of any single worktree.
- **R5 (Unified CLI + MCP Computer-Control API):** Single Rust daemon backing both the `pasokon` CLI (`--json` supported) and the `pasokon` MCP server, exposing:
  - **Observe & AX:** `get_desktop_state` / `state`, `screenshot`, `get_accessibility_tree` / `ax-tree`, `get_screen_size` / `screen-size`
  - **Mouse & Keyboard:** `click`, `move_mouse`, `drag`, `scroll`, `type_text`, `press_key`
  - **Windows & Apps:** `list_apps`, `list_windows`, `launch_app`, `focus_window`, `set_window_frame`
  - **Browser (CDP):** `browser_open`, `browser_state`, `browser_click`, `browser_type`, `browser_eval` (passthrough to `cua-driver` `browser_*`)
  - **Shell & Files:** `exec`, `fs_read`, `fs_write`, `fs_list`, `fs_copy_in`, `fs_copy_out`
  - **Human Takeover:** `request_human_takeover`, `takeover_status`
  - **Space Read-Only:** `space_info`, `space_list`
  - Destructive lifecycle ops (`create`, `delete`, `reset`) and App Teleportation stay human/UI-only unless explicitly enabled in Settings.
- **R6 (Automatic Agent Environment Injection):** `agent.launch.before` injects `PASOKON_SPACE_ID` and the local daemon auth token into local agent launches so CLI and MCP calls automatically target that workspace's Space (still overridable via `--space` / `space_id`), leaving SSH, WSL, and `runtime:` launches unchanged.
- **R7 (Hard Takeover Lease & Agent-Initiated Handover):** Every Space maintains an explicit lease (`agent` | `human` | `agent_requested_human`). Clicking **Take Control** or interacting with the desktop canvas immediately preempts the agent lease; mutating/observation calls from agents while `owner == human` block briefly (configurable) or return structured `{ code: "human_in_control" }`. Agents calling `request_human_takeover(reason, timeout)` transition state to `agent_requested_human`, trigger an Orca desktop notification + status bar badge, and wait until explicit **Hand Back to Agent** (returning `{ handed_back: true, human_note }`) or timeout (`takeover_timeout`, default 15 min, leaving Space in `human` control).
- **R8 (Hybrid Live Viewer UI):** Interactive `<canvas>` viewer in both the Orca right-sidebar panel and a full-pane custom editor tab, decoding worker-bridged H.264 NAL frames via WebCodecs `VideoDecoder` (with JPEG/PNG fallback) paced strictly inside Orca's IPC limits (≤256 KiB/post, adaptive 12–15 fps, ≤200 posts/10 s), forwarding human mouse/keyboard input back to `cua-spacesd` via `orca.plugin.request`, plus a one-click **Open External Viewer** action (`shell.openExternal`) for full 60 fps QUIC + audio.
- **R9 (Concurrency & Crash/Orphan Reconciliation):** Managed containers are recognised by Cua's own `ai.cua.home` stamp for pasokon's private Cua home, plus the sidecar's state file, which holds the workspace binding (A3). On worker/sidecar start, live runtimes reconcile against that state file: active Spaces re-attach automatically and orphaned runtimes surface in the sidebar with explicit **Re-attach / Stop / Delete** actions (never silently deleted). One active agent writer lease per Space; concurrent agent callers receive `{ code: "space_busy" }`.
- **R10 (Resource Caps & Idle Lifecycle):** Configurable Orca Settings with defaults: max **3** concurrent running Spaces (warn/block on 4th start), **2 GiB** memory per Docker desktop with a start refused as `not_enough_memory` when Docker lacks room (A2), **30 min** idle auto-suspend (Docker pause / Lume stop preserving state), **15 min** default `request_human_takeover` timeout, **10 MiB** max per file transfer, and **12–15 fps** panel bridge frame pacing.
- **R11 (Security, Secrets & Takeover Privacy):** Local Rust daemon/MCP binds strictly to `127.0.0.1` with a per-session bearer token; remote `cua-spacesd` tokens are stored only in `orca.secrets` (OS keyring); zero logging of keystrokes, clipboard contents, or screenshots while `owner == human`; host↔Space clipboard sync and App Teleportation are explicit click-to-sync only; Space filesystems are isolated from host home directories by default.
- **R12 (First-Run Setup & Operability):** `pasokon doctor` CLI and an in-panel Setup/Health checklist check Orca version, `pasokon` sidecar version, Docker/Lume availability, and base desktop image, presenting one-command setup/pull steps and per-Space **Logs / Restart / Suspend / Reset** controls.
- **R13 (Verification Suite):** Automated coverage across: (1) Rust unit + mock-`cua-spacesd` integration tests for all failure modes below; (2) Orca plugin validation, unit tests, static/render checks, and visual `orca plugin shot` checks; (3) one live local Docker Space end-to-end smoke test covering CLI + MCP + takeover/handback + clean teardown.

## FAILURE MODES AND LIMITS

| Case | Expected Behaviour | Requirement |
|---|---|---|
| Sidecar or Orca crashes leaving containers/VMs running | Reconcile runtimes carrying pasokon's Cua home stamp on restart (A3); re-attach known Spaces; list orphans in UI with Re-attach/Stop/Delete; never silently destroy | R9 |
| Two agents call mutating tools on the same Space concurrently | Single-writer lease rejects second caller immediately with structured `space_busy` error | R9 |
| Human clicks Take Control while agent is mid-task | Lease preempts immediately to `human`; agent calls pause briefly or fail with `human_in_control` so cursor never fights human | R7 |
| Agent calls `request_human_takeover` and human never responds | After configured timeout (default 15 min), tool returns `takeover_timeout` cleanly while Space remains in `human` control until explicitly handed back | R7, R10 |
| Video frame or burst exceeds Orca's 256 KiB / 200-per-10s IPC cap | Rust sidecar asks Cua for the right rate, size and bitrate at the source; after an oversized or lost frame it skips to the next key frame (A6). Delivery stays ≤15 fps and <256 KiB per post; falls back to JPEG keyframe if WebCodecs decode fails | R8, R10 |
| User attempts to start a 4th Space (past default cap of 3) | Block/warn in UI and CLI/MCP (`space_limit_reached`) with option to stop another Space or raise cap in Settings | R10 |
| Space sits idle past 30 min | Auto-suspend (Docker pause / Lume stop) preserving disk/session state; auto-resume on next interaction or UI click | R10 |
| File transfer exceeds 10 MiB | Reject before streaming with structured `file_too_large` error citing the configured limit | R10 |
| Docker / Lume daemon stopped or `pasokon` binary missing/mismatched | Panel shows Setup/Health banner and `pasokon doctor` reports exact failing prerequisite and remediation command; no cryptic stack trace | R2, R12 |
| Sensitive input (passwords/2FA/clipboard) typed during human takeover | Zero keystroke, clipboard, or screenshot logging while `owner == human`; clipboard sync never runs automatically | R11 |
| Plugin disabled or uninstalled by user | Worker stops sidecar process and detaches MCP cleanly; user's existing Spaces and volumes remain intact | R1 |
| Agent launched on SSH / WSL / `runtime:` host | `agent.launch.before` leaves command/env unchanged so desktop-only socket/paths never break remote launches | R6 |

## DECISIONS

- **Q1 (Project home & group):** Repo is `/Users/simon.nguyen/pasokon/pasokon`; `"máy tính group"` is its dedicated project group.
- **Q2 (Agent-to-computer topology):** Agents stay in Orca workspaces/terminals and control their assigned Cua Space via **both CLI and MCP**.
- **Q3 (Space ownership & persistence):** Default 1-to-1 Space per Orca workspace (persists across turns until removal/delete) + standalone persistent named Spaces (`cua-bots` style).
- **Q4 (Space backends):** Pluggable backend via `cua-sdk`: local Docker + remote `cua-spacesd` URLs first, plus Lume (macOS VM). Cua Cloud dropped (A1).
- **Q5 (Live viewer surface):** Hybrid viewer — interactive in-Orca `<canvas>` (sidebar panel + full-pane custom editor via worker bridge) + one-click **Open External Viewer** escape hatch.
- **Q6 (Rust vs TypeScript):** Rust companion sidecar (`cua-sdk` + `cua-spacesd-client` + QUIC + MCP/CLI daemon) managed by a thin TypeScript Orca plugin worker.
- **Q7 (Takeover semantics):** Hard takeover lease (both human-initiated and agent-initiated `request_human_takeover`), with explicit **Hand Back to Agent** (+ optional note).
- **Q8 (Naming & default permissions):** Both CLI binary and MCP server named `pasokon`; Observe/AX, Input, Windows/Apps, Browser, Shell/Files, Takeover, and read-only Space info enabled for agents by default; destructive Space ops (`create`, `delete`, `reset`) and App Teleportation stay human/UI-only unless enabled in Settings.
- **Q9 (Concurrency & crash recovery):** Recognise managed runtimes by Cua's home stamp and the sidecar's state file (A3), reconcile on startup, surface orphans in UI, single active agent lease per Space (`space_busy`).
- **Q10 (Resource caps & timeouts):** Defaults in Settings: max 3 running Spaces, 30 min idle auto-suspend, 15 min takeover request timeout, 10 MiB file transfer cap, 12–15 fps bridge pacing.
- **Q11 (Security & privacy):** `127.0.0.1`-only daemon with per-session bearer token, secrets in `orca.secrets` (OS keyring), zero logging during human takeover, explicit click-to-sync clipboard & App Teleportation, isolated Space filesystems by default.
- **Q12 (Platforms, packaging & off-switch):** macOS Apple Silicon first (portable Rust crate for Linux/Windows later), `engines.orca >= 1.4.291`, `pasokon` binary distributed outside the 50 MiB plugin bundle, disabling plugin stops sidecar cleanly without deleting Spaces.
- **Q13 (First-run setup & operability):** `pasokon doctor` + in-panel Setup/Health checklist + per-Space Logs/Restart/Suspend/Reset controls.
- **Q14 (Verification bar):** Rust unit + mock-`cua-spacesd` integration tests + Orca plugin validate/test/check/shot + real Docker Space end-to-end smoke test.
- **Q15 (Crew workflow):** GitHub only (no Linear unless asked); ask Simon before pushing, opening PRs, or merging until he extends standing yeses.

## AMENDMENTS

Approved by Simon on 30 Dec 2026, through cô mai anh. Reasons and evidence: `backend-plan.md` section 3 and `ui-plan.md`.

- **A1. Cua Cloud is dropped.** It ended on 18 October 2026. Backends are Docker, remote URL and Lume.
- **A2. 2 GiB per Docker desktop, with a memory guard.** A paused desktop keeps its memory, so paused ones count. When memory is
  short, the offered action is **Stop** (keeps files, closes apps, frees memory), not Suspend.
- **A3. Ownership comes from Cua's own container stamp and the sidecar's state file**, not a `pasokon.managed` label.
- **A4. Local Docker video uses the `/media` WebSocket.** Cua does not publish the QUIC port for containers.
- **A5. `request_human_takeover` waits in steps of up to 45 s** and answers `waiting`; `takeover_status` waits again. The total is
  still `takeover_timeout`, 15 minutes by default.
- **A6. Frames are paced at the source.** The bridge never thins an H.264 stream.
- **A7. The full tab uses a Git-ignored `.pasokon/` file** in the workspace, because Orca opens an editor only for a file.
- **A8. The external viewer opens in the browser, view only unless the person has control.** Handing back closes it.
- **A9. When a workspace is removed, its computer is kept** and the person is asked to Keep or Delete it.
- **Pins:** `cua-sdk` and `cua-spacesd-client` `=0.36.21` from crates.io; Rust 1.97.1; image
  `ghcr.io/trycua/linux:24.04@sha256:ba25cc7555f4d8e84f4df46244ff50ed376c83de27bed8eeec04a586af7ade26`.
- **Repository:** private `cobeo2004/pasokon`. Simon approved pushing the first commit to `main`. Every other push, PR and merge
  still needs his yes.

## OUT OF SCOPE

- Running the coding agent *inside* the Space via Orca `vmRecipes` (explicitly deferred; agents stay on Orca host and drive Spaces via CLI + MCP).
- Native 60 fps + audio rendering inside Orca's sandboxed iframe (handled via the **Open External Viewer** escape hatch due to Orca's no-network frame + 20 fps IPC bridge limits).
- Automatic background host↔Space clipboard syncing or automatic App Teleportation.
- Windows and Linux host desktop support in the first release (architecture stays portable, but verification targets macOS Apple Silicon first).
- Publishing to Orca's public plugin catalog (only when Simon explicitly asks).

## OPEN

Nothing. The three open points were settled by recon; see AMENDMENTS.
