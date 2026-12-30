# pasokon UI plan: live viewer and takeover

Owner: UI Engineering Lead. Ticket: `decisions.md` beside this file. Contract: `protocol.draft.ts` beside this file
(it becomes `src/protocol.ts`; type-checked against Orca 1.4.327's generated types on 30 Dec 2026).
Status: contract agreed and frozen on 30 Dec 2026. Backend side: `backend-plan.md`. The probe (slice 0) ran on 30 Dec: `ui-probe-report.md`.

## 1. What the platform allows

Confirmed in Orca's own guides and types, or in Cua's source (`trycua/cua`, main, 30 Dec 2026).

| Fact | What we do |
|---|---|
| 200 posts per 10 s and 256 KiB of JSON per post, with no binary | Base64 frames of at most 184,320 raw bytes, one stream at a time, at most 15 fps |
| An H.264 delta frame depends on the frames before it, so dropping one corrupts the picture until the next key frame | Never thin a stream in the bridge. Ask Cua for the right rate: `OpenMedia` takes `max_fps`, `max_dimension` and `bitrate_kbps`. After any gap, skip to the next key frame |
| Cua sends H.264 as one Annex B access unit per packet, with SPS and PPS in each key frame | Configure WebCodecs with no `description`; read the codec string from the SPS |
| Cua's stream codecs are H.264, PNG and raw BGRA. It has no JPEG | The JPEG fallback comes from Cua's Screenshot call. One every 2 s is safe to plan on; about 5 fps is not measured yet |
| Only Orca's own error codes survive a thrown handler error | Every handler returns `{ ok, value }` or `{ ok, error }` |
| About 120 `plugin.request` calls per 10 s; going over refuses calls for up to 8 s (measured). Whether two frames share it is untested, so we assume they do | A token bucket for input (section 5), one heartbeat every 2 s |
| Orca does not promise a sign that a kept panel is hidden. In the probe `visibilityState` matched, but the test was not controlled | Use it only as a hint to slow down (section 4) |
| A tab switch unloads the full tab's frame | The tab rebuilds from its document and `state.get`; it holds nothing worth losing |
| A custom editor opens only for a file inside a workspace | Section 6 |
| `shell.openExternal` takes only http, https and mailto, and needs a press | Section 7 |
| No API opens a plugin's sidebar panel | The status bar item opens the full tab of the Space that needs a person |
| `plugin shot --act` and `*.check.ts` scenarios do not work on HTML panels | A fixture plugin draws each state (section 9) |

Proved by the probe: H.264 decodes in both frames (30 of 30 pictures, first one within 74 ms) with no `description`; 245,760-character
posts arrive at 15 per second with no gaps; the 200-post budget is shared by both frames; dropped posts do not reach the plugin log.
Measured by Engineering Lead on a real desktop with light motion: frames of 15 to 62 KB, far under the limit. The desktop is
1280x800, so the full tab gets that size, not 1600 wide. Not measured: 12 and 15 fps, frame sizes in full motion, and long
tasks while visible.

## 2. Files

The plugin root is `plugin/`. Engineering Lead owns `src/worker/**`, the manifest's non-UI parts and all Rust.

    plugin/src/protocol.ts            shared; changed only when both leads agree
    plugin/src/ui/core/               no DOM: store, viewer client, input queue, geometry, keys, frame gate
    plugin/src/ui/view/               DOM: el(), canvas player, lease strip, dialogs, icons, base.css
    plugin/src/ui/panel/              index.html, main.ts, panel.css, sections/*
    plugin/src/ui/desktop/            index.html, main.ts, desktop.css, toolbar.ts, stage.ts
    plugin/test-fixture/              fixture worker, scenarios, recorded clip, build script

Plain TypeScript and DOM, no framework: bare packages cannot be imported and the UI is about ten parts.
`el(tag, props, ...children)` builds nodes. Each section has `mount()` and `update(snapshot)`; `update` never replaces a
focused input. Lists are keyed by id. Untrusted text (agent reason, names, logs, messages) goes in through `textContent`
only; `innerHTML` is banned.

## 3. State

- `store.ts` keeps the newest Snapshot. It ignores a lower `rev`. It calls `state.get` on load, and again when a
  heartbeat answers a higher `rev`.
- The worker starts `rev` from its clock. If a heartbeat sent after the stored Snapshot arrived answers a lower `rev`, the clock was
  set back: call `state.get` and accept its answer as the new baseline.
- Input and frames never raise `rev`. `lastActiveAt` and `lastActionAt` may be up to 30 s old, so never show them to the second.
- Heartbeat every 2 s from each open surface, with or without a viewer.
- If `state.get` fails, keep the last screen, dim it, and show "Lost contact with pasokon. Trying again…". Retry after
  1, 2, 4, then every 8 s.
- No optimistic lease changes. A pressed button shows its busy text until the answer arrives.

**Which Space the panel shows**, first match wins: the one the person picked, until the focused workspace changes; the
focused workspace's Space; the first Space that needs a person; the first running Space; none. While the person controls
the shown Space, it never changes by itself.

## 4. Viewer

**Opening.** `viewer.open` with codecs `['h264','jpeg']` when `VideoDecoder` exists and
`VideoDecoder.isConfigSupported({ codec: 'avc1.42E01F' })` says yes; otherwise `['jpeg']`.

**One stream.** The newest viewer wins. The full tab displaces the panel, which keeps its last picture dimmed, with
"Live in the full tab" and a **Show here** button. The panel's lease controls keep working. When the tab closes, the
panel stays as it is until **Show here** is pressed. Only a person's action (opening the surface, picking a Space, **Show here**,
**Try again**) opens with `takeOver: true`. Every reopen the UI does by itself sends `false`; if that answers `viewer_elsewhere`,
show the same displaced state and wait for the person. The panel changing Space by itself also sends `false`. The displaced text is
"Live in the full tab" on the panel and "Live in another view" on the full tab.

**Frame gate** (`frame-gate.ts`, pure). Drop frames from another `viewerId`. On a new `epoch`, or a gap in `seq`, wait
for a key frame and set `needKey` on an immediate heartbeat, at most once a second. JPEG frames are always key
frames, so gaps do not matter: keep only the newest.

**Decode** (`player.ts`).
- On a key frame in a new epoch, close the old decoder and configure a new one with
  `{ codec, optimizeForLatency: true, hardwareAcceleration: 'prefer-hardware' }`.
- If hardware fails before its first picture, rebuild with `no-preference`. If that also fails, reopen with `['jpeg']`
  and stay on JPEG for the life of the page.
- Any later decoder error, including the browser taking the decoder back: rebuild from the next key frame. Three
  failures in 30 s also switches to JPEG.
- If `decodeQueueSize` passes 3, skip to the next key frame.
- Keep only the newest `VideoFrame`. Draw it in `requestAnimationFrame` and close it. Close every superseded frame, and
  all of them when the viewer ends.
- Canvas context `{ alpha: false }`. The canvas's pixel size is the frame's size; CSS scales it.

**Idle profile.** After 5 minutes with no pointer or key event in the panel and no lease change, the panel uses `idle`
(one JPEG every 2 s). A pointer over the panel, a key press or a lease change restores `panel`. It never applies while
the person has control, or in the full tab.

**Hidden.** When `document.visibilityState` is `hidden` for 2 s, either surface switches to `idle`, and back as soon as it is
visible. A wrong hint only slows the picture. Browsers slow the timers of hidden pages, so a hidden viewer may end as `timed_out`;
reopen it when visible. `requestAnimationFrame` stops while hidden, so superseded frames are closed in the decoder's output
callback, never only when drawing.

**Silence and lost viewers.** On a still desktop Cua sends only a key frame about every 3 s, and
answers a request in about 8 ms (measured), so 10 s of silence is a real failure. Only a frame that is drawn counts. After 5 s without one, ask for a key frame; 10 s without
one is a failure. The first failure reopens at once; the second in a row shows "Can't show the desktop right now."; the count
resets once a picture has lasted 10 s. This does not run while hidden. A refused profile change waits 2 s before it is asked again.
If `viewer.open` answers `space_not_running`, `space_busy` or `not_ready`, show its message and wait for a Snapshot newer than the
one held when the open was sent, with the Space running and health ok; at most one such reopen every 2 s. A heartbeat that answers `gone` with no reason reopens when visible, once in
30 s. After `space_stopped` or `sidecar_lost`, reopen once when a Snapshot shows the Space running and health ok.

**Watching is not activity.** Frames and heartbeats must not reset the 30-minute idle suspend. Agent calls, human input
and lease changes do. A Space is never suspended while its owner is `human` or `agent_requested_human`.

**Picture states** (over the canvas, centred):

| State | Text | Action |
|---|---|---|
| connecting | Connecting to the desktop… | |
| no frame for 10 s | The picture has stopped. Reconnecting… | the viewer reopens itself |
| stream failed twice | Can't show the desktop right now. | **Try again** |
| suspended, idle | Paused after 30 minutes without use. Apps stay open and it still uses memory. | **Resume**, **Stop** |
| suspended, person | Suspended. Apps stay open and it still uses memory. | **Resume**, **Stop** |
| stopped | This computer is off. Its files are kept. | **Start** |
| busy | Creating… / Starting… / Restarting… / Suspending… / Resuming… / Stopping… / Resetting… / Deleting… | |
| failed | the message from the worker | **Restart**, **Logs** |

The idle minutes come from the setting `idleSuspendMinutes`; without it the text is "Paused after a while without use." Clicks and Enter on
the canvas take control only over a live picture. Lost contact dims the canvas, stops input and forgets held keys. Scroll deltas are
CSS pixels, positive down.

## 5. Takeover

The strip sits directly above the canvas on both surfaces.

| Lease | Tone | Text | Buttons |
|---|---|---|---|
| agent, none active | muted | No agent is using this computer | **Take Control** |
| agent, active | muted | {agent} is in control | **Take Control** |
| agent_requested_human | warning | {agent} needs you, then the reason, then "Waits until 14:35" | **Take Control**, **Hand Back** |
| human | primary | You're in control. Agents can't click or type until you hand back | **Hand Back** |
| human, agent waiting | primary | You're in control. {agent} asked: {reason} | **Hand Back** |
| human, request timed out | primary | You're in control. {agent} stopped waiting | **Hand Back** |

- **Take Control** shows "Taking control…". The canvas gets focus once the lease is `human`.
- **A click on the canvas** while the owner is not `human` takes control, and that click is not sent to the Space.
  Hovering, scrolling and tabbing onto the canvas never take control. With the canvas focused, Enter does.
- Hovering the canvas while not in control shows "Click to take control".
- **Hand Back** opens one inline box: "Note for the agent (optional)", at most 2,000 characters, with **Hand Back to
  Agent** and **Cancel**. Command+Enter sends. The note is cleared after sending and is never stored.
- Before handing back, the UI stops input, releases held keys and buttons, and waits for the input queue to empty.
- `stale_lease` on hand back means someone already did it: show the new state, no error.
- If the person controls one Space while another asks for them, a row above everything reads "{space} needs you" with
  **Show**. It never switches by itself.
- Never say that everything the agent does has stopped: commands it already started on the computer keep running.
- While an external viewer is open, the hand-back box adds: "This also closes the external viewer." The UI knows because it
  opened one since the person took control.
- Lease changes are announced through one polite live region; a request uses an assertive one.

**Input** (`input-queue.ts`, pure, given a `send` function).
- One `viewer.input` in flight. Events gather meanwhile, at most 64 at once.
- A token bucket holds 20 and refills 8 a second, so input uses at most 100 calls in 10 s. A batch with a button, key or scroll
  goes as soon as there is a token. A batch of only moves needs 10 tokens and 125 ms since the last batch, so clicks and typing
  never wait behind pointer movement.
- While a button is held, keep up to 8 evenly spaced `move` points per batch, so drags keep their shape. Otherwise only the last
  move counts.
- Only consecutive `move` events merge, and only consecutive `scroll` events with the same modifiers add up. Button and
  key events are never merged, dropped or reordered.
- `rate_limited`: wait `retryAfterMs`, then resend the same batch. `stale_lease` (silent) and `viewer_gone`: drop the queue and
  forget what is held, because the backend has released it. Any other failure: drop the queue, show the reason, and send one
  release for everything the Space may still have down. If that fails too, keep the list so blur and hand back try again.
- The backend releases everything held when a viewer ends, the lease moves or a viewer goes silent, so a closed tab
  never leaves a key down.
- On `blur`: send releases for every held key and button.

**Position** (`geometry.ts`, pure). The canvas uses `object-fit: contain`. Work out the drawn rectangle from the
canvas's box and the frame's size, then `x = (clientX - left) / width`, limited to 0 to 1. Presses that start in the
letterbox are ignored; a drag that leaves the picture continues through `setPointerCapture`. Positions are fractions, so
device pixel ratio and Orca's zoom cancel out.

**Keys** (`keys.ts`, pure).
- `preventDefault` on every key while in control.
- For Linux and Windows guests, left Command is sent as Control, and right Command without left as Super, chords and drags
  included. macOS guests get Command.
- The browser may give no keyup for keys pressed with Command. So while Command is down, a non-modifier key sends down and up at
  once; releasing Command also releases any key pressed before it that is still held.
- Remember what was sent for each `code`, so a release always matches its press.
- Caps Lock: macOS gives a keydown when it goes on and a keyup when it goes off. Send a full press and release for each, and
  never count it as held, so Control+Option still works. Linux and Windows hosts, later, must send it on keydown only.
- Esc goes to the Space. **Control+Option pressed and released alone** gives the keyboard back to Orca and keeps the
  lease. Under the canvas: "Press Control+Option to leave the desktop". This is the accessible way out.
- Orca keeps some shortcuts for itself, so the tab has a **Send keys** menu: Ctrl+W, Ctrl+T, Ctrl+N, Ctrl+Q, Alt+Tab,
  Super, Print Screen.
- Input methods that compose text (Vietnamese Telex, for example) do not compose on a canvas. People use the Space's own
  input method or **Send my clipboard**.

## 6. Full tab

- **File.** `tab.open` writes `.pasokon/<space-id>.pasokon` in a workspace and calls `editor.open`. Contents:
  `{"version":1,"spaceId":"…"}`. `.pasokon/.gitignore` holds `*`, so Git never shows the folder; no tracked file and no
  `.git` file changes. This is how Orca hides its own `.orca/` folder.
- A workspace's Space uses its own workspace. A standalone Space uses the focused local workspace. With none, the answer
  is `no_local_workspace`: "Open a workspace on this computer first."
- `editor.open` on a workspace that is not showing answers ok but loads nothing (measured), so the worker calls `workspace.open`
  first.
- Deleting a Space deletes its file. The editor never edits the file.
- The spaceId must match `^[a-z0-9][a-z0-9-]{0,63}$` and be known to the worker. A file from a cloned repo can therefore
  only name a Space the person already has, and opening it never starts one.
- **Layout.** A 40 px toolbar: Space name and status; lease text; then **Take Control** or **Hand Back**, **Clipboard**
  menu, **Send keys**, **Open External Viewer**, and a **More** menu (Restart, Suspend, Stop, Reset, Logs). The canvas fills the
  rest and always fits; there is no zoom in the first version. Under 720 px wide, everything except the lease button
  moves into **More**.
- Unreadable file: "This file doesn't point to a computer." Unknown Space: "This computer no longer exists."

## 7. Clipboard, external viewer, teleport

- **Send my clipboard to this computer** and **Copy this computer's clipboard to my Mac** work only while the person has
  control. The worker and sidecar move the text (first version: plain text, at most 1 MiB). It never enters the frame.
  Results: "Sent", "Copied", "Your clipboard has no text", "That's over 1 MB".
- The first Command+V in a session shows: "That pasted this computer's clipboard. To paste from your Mac, use Send my
  clipboard."
- **External viewer.** Opening the menu that holds it calls `external.prepare`, so the press itself can call
  `openExternal` straight away. The item reads "Preparing…" until then, and prepares again once the URL expires. It opens
  in the default browser. It is **view only unless the person has control**, otherwise it would be a way around the
  takeover lock. Handing back cuts it off completely, so the menu item has a second line: "Closes when you hand back. Open it
  again to watch."
- **Teleport** (only when `can.teleport`, in the full tab's More menu, "Move an app here…"): pick an app; see what would be
  copied with its size; sensitive items carry a warning mark and start unticked; **Copy to this computer** sends exactly
  the ticked items. Nothing is preselected and nothing is remembered.

## 8. Sidebar panel

One column, designed for 280 px and checked at 280, 340 and 480. From the top:

1. "{space} needs you" row, when it applies.
2. **Setup**, only when health is not `ok`. Title: "pasokon isn't ready yet" (or "Checking…"). One row per check with
   its status, one sentence, and a fix: a command in a code box with **Copy**, or an action button with progress.
   **Check again** at the foot. `optional_missing` (Lume) is grey and does not block. When blocked, the viewer is hidden and
   the list stays visible.
3. **The shown Space**: name, backend and status; lease strip; canvas (box ratio from the frame, 16:10 before the first
   one); then **Open Full Tab** and a **More** menu: Open External Viewer, Logs, Restart, Suspend or Resume, Stop, Reset…, Delete…
4. **Computers**: This workspace, Other workspaces, Standalone. A row has a status dot, the name, status text, and a
   marker when an agent needs a person. Pressing it shows that Space. Heading: "2 of 3 running".
   A Space with `removedWorkspace` sits under Standalone with an inline question: "{workspace} was removed. Keep its computer?"
   **Keep** and **Delete…** (the usual confirmation). It stays usable until answered, and nothing is deleted by itself.
5. **Left over**: orphans. "These were started by pasokon but aren't linked to anything." Each has **Re-attach**, **Stop**
   (when running) and **Delete…**.
6. **New computer**: name, then Docker on this Mac or Remote address (address and token, the token in a password field,
   cleared on submit).

Empty: "{workspace} has no computer yet." with **Start one**. Not local: "Computers work only with workspaces on this Mac."
No workspace: "Open a workspace, or make a standalone computer."

At the limit, start and create answer `space_limit_reached`: "3 computers are already running." with a list of running
ones, each with **Suspend**, and "You can raise the limit in Settings → Plugins."

`not_enough_memory` shows the worker's message with the same list, but each row has **Stop** instead, under "Stopping one frees
its memory. Its files are kept, but open apps close." Suspended computers are listed too, because they still hold memory.

**Confirmations** are inline and focus lands on Cancel.
- Stop: "Stop {name}? Its files are kept, but open apps close and unsaved work is lost." **Stop**
- Reset: "Reset {name}? Everything on it is erased and it starts fresh." **Reset**
- Delete: "Delete {name}? Its files are gone for good." **Delete**
- Delete an orphan: "Delete this leftover computer? Its files are gone for good." **Delete**
- For a remote Space, Delete reads **Remove** and says "This removes it from pasokon. The remote computer keeps running."

**Logs** open in place of the list: the last 200 lines in a monospace box, **Refresh**, **Save…** (`files.saveAs`), **Close**.

**Look.** Orca's variables only, with these additions in `base.css` (contrast measured): warning `#7a4b00` on `#fff4d6`
(6.8:1) light, `#ffd479` on `#3a2c0a` (9.7:1) dark; running dot `#1d6b3a` light, `#7fd6a0` dark. Status always has text as
well as colour. The variables update in place, so no `theme` handler is needed: nothing on the canvas is drawn in theme
colours. Focus rings use `--orca-ring`. `prefers-reduced-motion` turns the busy animation off.

**Status bar and notifications** (worker, Engineering Lead): hidden with no Spaces; "{n} running" neutral; "Needs you"
warning; "You're in control" accent. Pressing it opens the full tab of the Space that needs a person, else the one they
control, else the most recent. Notification: title "{agent} needs you", body the Space's name only, because the reason may
hold private details.

## 9. Tests

- **Unit, `orca plugin test`**, on the DOM-free modules:
  - geometry: letterbox on both axes, edges, pixel ratios 1 and 2, a resized frame;
  - input queue: order kept, moves merged, a press never lost, rate limit resend, stale lease, blur release;
  - keys: Command as Control, right Command alone, release matches press, Control+Option leaves;
  - frame gate: sequence gap, new epoch, wrong viewer, key request at most once a second;
  - store: older `rev`, missed post, failed refresh, which Space shows;
  - failures: every `ErrorCode` has text.
- **Privacy test**: run every input, note and clipboard path with `console.*` captured and storage watched; assert that
  nothing typed appears in either.
- **Fixture plugin**: `plugin/test-fixture/build.mjs` copies `src/ui` and `src/protocol.ts` into a git-ignored folder with
  its own manifest and a small worker that serves named scenarios and a recorded H.264 clip. `orca plugin dev request`
  with `fixture.set` picks the scenario and `fixture.calls` reads back what the UI sent. It never ships.
- **Shots**, light and dark: panel at 280 and 340 px for blocked setup, empty, agent working, agent asks, human in
  control, hand-back note open, limit reached, orphans, removed workspace, failed Space; tab at 1280 and 700 px for agent working, human in
  control, suspended, unknown Space. `--theme` works only while Orca's window is hidden.
- **Driven tab test**: `plugin shot --editor … --act` clicks the canvas, types and drags; `fixture.calls` must show one
  `lease.take`, no click sent before it, and the right fractions after it.
- **Panel interactions** cannot be driven by Orca's tools, so its sections are thin over the tested core and the real run in
  slice 5 covers them by hand.
- `plugin validate`, `test`, `check` and `npx -p typescript tsc -p .` exit 0.
- Type gotcha: a handler with a block body widens `ok: true`. Return through `done()` and `fail()` helpers.

## 10. Slices

Builders run on Claude Sonnet 5.6, high effort (extra high for 1 and 3). At most two at once.

| # | Slice | Needs | Runs beside |
|---|---|---|---|
| 0 | Probe plugin, thrown away: `VideoDecoder` and secure context in both frames; `plugin.request` and post rates; whether a hidden panel can be noticed; `editor.open` on `.pasokon/`; whether dropped posts log their contents | Simon's approval to load it | |
| 1 | Protocol file, `ui/core`, `player.ts`, fixture plugin, unit tests | Git repo, 0 | |
| 1b | Shared screen with input, lease strip, menus, confirmations, `surface.ts`, and a headless Chrome preview tool for shots without Orca | 1 | |
| 2 | Sidebar: layout, shown Space, computers list | 1b | 3 |
| 3 | Full tab: toolbar, Send keys, clipboard, external viewer | 1b | 2 |
| 4 | Sidebar: setup, new computer, orphans, removed workspace, limit, logs, confirmations | 2 | 5 |
| 5 | Real backend: Docker Space, takeover both ways, shots, then teleport | 3, and Engineering Lead's B0 report, B4 and B5 | 4 |

Shared-file rule: after slice 1, `ui/core` and `ui/view` change only with my say, and `protocol.ts` only with both leads'.
Each slice goes to the Reviewer. Nothing is pushed until Simon says so for this project.

## 11. For Simon

1. Approve loading the probe, and later the fixture and real plugins, into his Orca. Orca shows the exact access each time.
2. The full tab needs a small Git-ignored `.pasokon` folder in the workspace.
3. "Open External Viewer" opens in his browser, because Orca allows only web links there.

## 12. Sources

- Orca 1.4.327: `orca skills get orca-plugin-authoring` references, and the types from `orca plugin types`
- H.264 in WebCodecs: https://www.w3.org/TR/webcodecs-avc-codec-registration/
- WebCodecs needs a secure context: https://developer.mozilla.org/en-US/docs/Web/API/VideoDecoder
- Cua: `libs/cua/proto/cua/env/v1/stream.proto`; `libs/cua/crates/cua-spacesd-html5/web/src/core/mediaSession.ts` (FSL-1.1-MIT);
  `apps/cua-spaces-desktop/docs/video.md`; `apps/cua-spaces/TELEPORT.md`
- The W3C WebCodecs page itself refused our fetch, so the decoder recovery rules follow Cua's production viewer.

## Follow-ups from the slice 1 review (not blockers)

- Slice 1b: call the queue's `clear()` on every lease epoch or viewer change; give `viewer.input` a 5 s timeout.
- Before slice 5: wait 700 ms for the Snapshot post before `state.get`; heartbeats must not cut short a `state.get` retry wait;
  ask for a key frame at once if one came before `viewer.open` answered; Command's release must not release a held Control;
  keep drag points around a key press; make the software retry `prefer-software` instead of `no-preference`.
- Fixture: never reuse a Space id after a delete; never type real secrets into it.
