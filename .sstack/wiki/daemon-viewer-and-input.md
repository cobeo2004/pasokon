---
summary: The daemon's live picture, agent pointer, person input and clipboard: routes, one viewer, gate, stills and release
paths: crates/pasokon/src/daemon/desktop/viewer/**, crates/pasokon/src/daemon/desktop/input/**, crates/pasokon/src/daemon/desktop/browser/**, crates/pasokon/src/daemon/desktop/connections.rs, crates/pasokon/src/daemon/desktop/person/**, crates/pasokon/src/daemon/desktop/input/held.rs, crates/pasokon/src/daemon/desktop/clipboard/**, crates/pasokon/src/daemon/hub/person.rs, crates/pasokon/src/daemon/server/operator/viewer.rs, crates/pasokon/src/daemon/server/operator/input.rs, crates/pasokon/src/daemon/server/operator/clipboard.rs, crates/pasokon/src/daemon/server/router.rs, crates/pasokon/src/daemon/server/start.rs, crates/pasokon/src/daemon/server/wire/viewer.rs, crates/pasokon/tests/viewer/**, crates/pasokon/tests/live_docker/viewer*.rs, crates/pasokon/tests/live_docker/clipboard.rs
updated: 9140eac
---

# Daemon viewer and person input

This is the daemon side of the live picture and a person's mouse and keyboard: four operator routes, one viewer in the
whole daemon, a bounded record stream, H.264 with a size gate, JPEG stills, and input admitted under a per-Space person
lock. The external viewer's browser page is separate and uses Cua's own viewer through `/x`; see
[external-viewer](external-viewer.md). A viewer client and the worker are described in [viewer-and-video](viewer-and-video.md); agent tools and their held input are
in [agent-tools](agent-tools.md); core rules are in [control-and-limits](control-and-limits.md).

## Routes and the open handshake

| Route | Body | Answer |
|---|---|---|
| `POST /v1/operator/spaces/{id}/viewer` | `{profile, codecs}` | 200 `application/octet-stream`, records; only after the picture is open |
| `POST /v1/operator/viewers/{viewerId}/profile` | `{profile}` | `{}` |
| `POST /v1/operator/viewers/{viewerId}/key` | `{}` | `{}` |
| `POST /v1/operator/viewers/{viewerId}/input` | `{epoch, events}` | `{}` |

The viewer routes sit behind the operator guard (`crates/pasokon/src/daemon/server/operator/viewer.rs`). Opening needs
the Space `running` with no operation, else `space_not_running`; it never starts or resumes one. Open accepts 1 or 2
distinct codecs and gives up after 8 s with `backend_failed`. The open lock in `ViewerRegistry` serialises openings so
there is one live viewer: when a new one is open, the old one is told `replaced`. A failed open leaves the old viewer
alive. An unknown or ended viewer id answers 404 `viewer_gone` "The picture was closed."
(`crates/pasokon/src/daemon/server/error.rs`).

A record is `u32` BE header length, `u32` BE payload length, header JSON, payload (`viewer/record.rs`). The first
record is `{"type":"opened","viewerId":"<32 hex>"}`; frames carry `epoch`, `codec`, `key`, `width`, `height`,
`timestampUs`; an `agent` record carries agent actions for the pointer; the last is `ended` with `space_stopped`,
`stream_failed`, `replaced` or `closing`. The HTTP response body is built by `RecordStream`: opened first, agent
records from a bounded channel of 16 polled before frames from a bounded channel of 4, then `ended` after the sender
drops. The task stores the end reason beside the channel before dropping its sender, so a caller that stays connected
always gets `ended`; a caller that closes the connection cancels the viewer task and still closes its media session.

## Agent pointer actions

While an agent uses the mouse or keyboard, a small task per viewer turns each action into an `agent` record for the
open viewer (`viewer/agent/action.rs`, `viewer/agent/task.rs`). `Shown` carries only a `Kind` (`move`, `click`,
`double_click`, `right_click`, `drag`, `scroll`, `type`, `key`) and desktop pixel places; text, key names and selectors have no field, and nothing is logged. An action has `seq` (1 per viewer, also used up when a full output channel drops it) and `at` (milliseconds since 1970, taken when it is sent in), `x`/`y` as 0..1 or null, and `toX`/`toY` only for a drag with a known end. An empty list hides the pointer. `record.rs` writes one `agent` record per action.

`Connections` owns the one `ViewerRegistry`; `ViewerRegistry::show(space, shown)` stamps the time and `try_send`s to
`LiveViewer.agent` only when the live viewer watches that Space, with no await. The task has a 32-action input channel
(`mpsc::channel::<Shown>(32)`) and a 16-record output channel (`mpsc::channel::<Vec<u8>>(16)`); a full input channel drops the action. Its output goes to `RecordStream`; `opened` stays first, `ended` stays last, and after `ended` nothing more is sent. When a viewer is replaced or finishes, its `LiveViewer` drops with its sender, ending the task.

Places are pixel over the primary display size from `primary_size`, cached 5 s with a 1 s limit; a failed or zero size
gives null (a drag then has no end). `Type`, `Key` and actions without a place take the last known place, or null; a drag remembers its end. When `hub.human_owns(space)` becomes true the task sends one empty list (waiting for room if needed), drops waiting actions and forgets the last place; before each action it checks again and drops the action while a person owns the Space.

`Hands::step_shown` shows after the last refusal check and the press record, directly before sending: click, move and
scroll in their one step; a drag on its `Down` step with both ends (moves and `Up` show nothing); `type_text` on its
first chunk and again on the first chunk starting 1 s or more after the last shown; `press_key` on the first repeat only. `browser/helper.rs` takes an optional `Shown` and shows it inside the closure before `invoke`: `browser_click` gives its click kind without a place, `browser_type` gives `type`, and eval and open give none. Looking, windows, files, commands, launch and a person's input show nothing; a refused, cancelled or unprepared call shows nothing. A browser click is shown just before it is sent, so a click on an element that does not exist still shows.

## Video, gate and stills

Profiles live in `viewer/profile.rs`: panel 960/12 fps/2000 kbps, tab 1600/15/4000, idle 960 one still every 2 s.
H.264 is used when `h264` is offered and the profile is not `idle`; otherwise stills. `viewer/media.rs` builds
`OpenMediaRequest` itself (primary display, H.264, `ViewOnly`, 30 s ticket, no audio) because the client helper sends
bitrate 0 and no policy. The media socket is `client.endpoint().ws_url(&response.ws_path)` with an 8 MiB cap; it uses `cua_spacesd_client::connect_websocket` (same config, the request `limit` as its time limit), so `wss` and proxies work as in Cua's calls and Docker viewers behave as before; WebSockets trust only the bundled certificate roots, so a private certificate falls back to still pictures. URLs and tickets never appear in errors or `Debug`.
`CloseGuard` in `media.rs` spawns `CloseMedia` (2 s limit) whenever a session is dropped, including failed connects and
the caller going away, and only then drops the socket.

`viewer/packet.rs` parses binary packets and skips anything that is not `<h264` video. `viewer/gate.rs` is the pure
decision: epoch starts at 1 and rises on a new session, a `codec_epoch` change or a size change; after a rise nothing
passes until a key frame. A payload over 184,320 bytes is dropped, then everything until the next key frame, with one
key request; two size drops in a row step down through 1600, 1280, 960, 720, 540 and halve the bitrate (floor 500), and
a profile change resets to that profile's own size. At 540 it just drops. A full output channel drops until the next key
frame with one request and never steps down. A key request (ours or the route's) that brings no key frame in 2 s
reopens; requests while one is waiting coalesce. The socket or a screenshot failing reopens at once, after 500 ms, then
after 1 s; a fourth failure within 10 s ends `stream_failed`.

Stills (`viewer/stills.rs`) call `ComputerService.Screenshot` on the primary display with the cursor, at qualities 70,
50, then 35 over the size limit, then the next smaller dimension. One request is in flight at a time; the profile rate
sets the next tick. Identical bytes to the last sent still are held back until 2 s have passed; `key` is always true and
`timestampUs` is the daemon clock in microseconds. Watching never touches `last_active_at`.

## A person's input

`server/operator/input.rs` checks the whole batch first (`person/events.rs`, at most 64 events, coordinates 0 to 1,
scroll up to 100,000 pixels, key/code up to 64 characters, known mods, no unknown fields) and then `hub/person.rs`
runs the events in order. `Hub::person_input` checks owner `human`, the same epoch (`stale_lease`) and a running Space
with no operation, then moves `last_active_at` and marks state dirty without bumping the change counter, so input does
not wake long polls. The viewer is still the open one and `Hub::person_input` is checked under the per-Space person
lock (`Connections::person`) before every event, and again after each wait inside an event; a refusal there answers
`viewer_gone` or the core error without sending anything.

`Connections` keeps `PersonHands` per Space beside the input turns and one `HeldRecord` per Space that outlives dropped
connections (`desktop/input/held.rs`). Both agent `Hands` and `PersonHands` add a press to the record before sending it
and remove a release only after it succeeds. `lift_all` sends Up for the record newest first, then Left/Middle/Right
and Shift/Control/Alt/Meta, skipping `except` and anything already lifted; `Hands::reset` uses it too. A key the desktop
refuses to lift is skipped while the record is lifted and dropped from the record once the fixed buttons and modifiers
are lifted too. The first input
of a new epoch lifts everything and tries the agent turn without waiting: if the turn is busy it sets `owed`, and a
later input lifts again except what the person holds once the turn frees. On a hand back the person lock is taken (at
most 1 s), the lease is checked, everything is lifted, and `hub.hand_back` runs while still holding the lock; if the
lock or release fails, hand back still runs and the connection is marked for reset. A viewer ending releases the same
way only while the lease owner is Human; a watching viewer that closes or is replaced sends nothing and leaves the
agent's held input and reset mark alone. An event whose viewer ended lifts everything before it gives up the person
lock and answers `viewer_gone`, so a press that outlasts the viewer's own 1 s release is still lifted.
Handing back first closes external viewer pages (`ExternalViewers::close(space)`) before taking the person lock, holding its bar until `hub.hand_back` answers; see [external-viewer](external-viewer.md).

`person/keys.rs` maps modifier codes to plain/right keys and `AltGraph` to `KEY_ALT_RIGHT`, named keys, one space,
F1-F21 and one Unicode character; `Dead`, `Process`, `Unidentified` and media keys are ignored. Key Up uses the stored
`KeyInput` for that code. A repeat that is already held sends nothing. A character Down refused as `DeliveryFailed` is
sent once as `KeyboardType` and nothing is held. `person/scroll.rs` turns pixels into whole 40-pixel lines, keeps the
remainder and clears it on a new epoch or a direction change. Neighbouring moves in a batch become the last one unless a
button is held (`events.rs`). Positions are normalised to the primary display, capped at width - 1/height - 1, and the
screen size is re-read after 5 s.

## The clipboard

Two operator routes move text for a person: `POST /v1/operator/spaces/{id}/clipboard/send` and `/fetch`, body `{}`,
answer `{"bytes": n}` (`crates/pasokon/src/daemon/server/operator/clipboard.rs`). They are under the operator guard
only; there is no agent clipboard route. `Hub::person_epoch` returns the lease epoch when the owner is `human`, else
`stale_lease` with core's message "The lease has changed."; `person_input` then checks the Space runs
(`crates/pasokon/src/daemon/hub/person.rs`). An agent never holds or waits for anything here, and the agents' turn is
not taken.

`send` reads the Mac with `/usr/bin/pbpaste -Prefer txt`, gets the cached connection, takes the per-Space person lock
(`Connections::person`), checks `person_input` again with the same epoch, then calls `set_clipboard` within
`timeouts().request` while still holding the lock. A hand back waits up to 1 s for a send that is setting the
desktop's clipboard; a slower one can still land after it. A fetch checks the lease just before pbcopy starts, so its
write can end after a hand back. `fetch` calls `get_clipboard` within `timeouts().request`, refuses text over 1 MiB
with `file_too_large` "The clipboard holds more than 1 MB of text.", checks `person_input` again with the same epoch,
then writes the Mac. Empty text either way answers `{bytes: 0}` and leaves the other side alone.
`tests/viewer/clipboard/races.rs` covers a hand back while `pbpaste` runs (nothing reaches the desktop) and while
`get_clipboard` runs (the Mac is not changed), and a caller that goes away while the spawned work finishes.

`HostClipboard` in `crates/pasokon/src/daemon/desktop/clipboard/host.rs` runs its two tools by absolute path
(`/usr/bin/pbpaste` and `/usr/bin/pbcopy` by default) with a clean environment, `LC_ALL=en_US.UTF-8`, stderr null,
`kill_on_drop`, and a 5 s limit; it reads at most 1 MiB plus one byte and kills the tool after that. pbpaste text that
is not UTF-8 is `invalid_input` "Your clipboard could not be read as text."; text starting `{\rtf` or `%!PS-Adobe`
counts as empty. `write` refuses text starting `{\rtf` or `%!PS` with `invalid_input` "That computer's clipboard could
not be copied as text.". Failures use the fixed sentences "Your clipboard could not be read." and "Your clipboard
could not be changed." with `backend_failed`. Text is `Private` everywhere and only the byte size is answered: no log,
error or `Debug` carries it or its size. A zero byte is kept exactly as Cua keeps it.

Sent text stays in the desktop's clipboard after a hand back. Tests use small scripts in their own temporary folder
through the `testing` `RunningServer::start_with_clipboard`; a test server started without it gets tool paths that do
not exist, so no test ever reads or changes this Mac's clipboard. Remote records use the same viewer, agent pointer and person input paths through `Hub::connect`; see [remote-computers](remote-computers.md).

## What live desktops taught

On the real desktop, holding a key down autorepeats by itself: 1.5 s on `a` typed 21 `a`s, so repeat events send
nothing. Cua's character input did not lift the person's Shift: Shift down, `A`, `B`, ArrowLeft, Shift up left "AB"
with B selected, and Backspace left "A". Panel streamed 960x600 at about 11.8 fps and tab 1280x800 at about 14.6 fps in
the live test. `tests/viewer/` uses a fake front that peeks at new connections: `GET /media` is a WebSocket player,
everything else goes to `GrpcWebServer`; `tests/live_docker/viewer.rs` covers the same paths on Docker.
