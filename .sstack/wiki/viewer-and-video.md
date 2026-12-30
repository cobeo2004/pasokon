---
summary: The live picture: Orca's post limits, key frames, JPEG fallback, silence, reopening, one viewer at a time
paths: plugin/src/ui/core/viewer/**, plugin/src/ui/view/screen/player.ts, plugin/src/ui/view/screen/player.test.ts, plugin/src/ui/view/screen/player.fallback.test.ts, plugin/src/ui/view/screen/screen.ts, plugin/src/ui/view/screen/screen-model.ts, plugin/src/ui/view/screen/screen.css
updated: ebdccd6
---

# Viewer and video

The viewer client (`plugin/src/ui/core/viewer/viewer-client.ts:24`) keeps one picture going for
one page. The player (`plugin/src/ui/view/screen/player.ts:43`) decodes it. See
[ui-architecture](ui-architecture.md) for how they are wired, and
[input-and-takeover-ui](input-and-takeover-ui.md) for what happens on top of the picture.

## What Orca allows

Limits of Orca 1.4.327: the first is from its plugin guide, the rest were measured on 30 Dec
2026 where no file is cited.

- A frame has no network, so video arrives as posts from the worker.
- A post holds at most 256 KiB of JSON, so bytes travel as base64
  (`plugin/src/protocol.ts:17`).
- All frames of the plugin share 200 posts per 10 s (`plugin/src/protocol.ts:13`).
- A post over either limit is dropped. The sender gets no error; the only trace is a line in
  the plugin's log.

An H.264 delta frame builds on the one before it, so one dropped post stops the picture until
the next key frame. A stream is therefore never thinned on the way. The rate is set where it is
encoded, by the viewer's profile (`plugin/src/protocol.ts:30`): at most 15 per second, which
leaves 50 posts in 10 s for state (`plugin/src/protocol.ts:15`). The worker that must keep to
this is not built.

## From `viewer.open` to a drawn picture

1. The surface opens a viewer only for a running computer with health `ok`
   (`plugin/src/ui/view/surface/surface.ts:99`).
2. The offer is `h264` and `jpeg`, or only `jpeg` when WebCodecs says no
   (`plugin/src/ui/view/screen/player.ts:165`).
3. An answer for a viewer that was replaced meanwhile is closed
   (`plugin/src/ui/core/viewer/open.ts:72`). An end posted before the id was known is kept and
   applied (`plugin/src/ui/core/viewer/open.ts:91`).
4. The frame gate draws nothing after a new epoch or a gap in `seq` until a key frame
   (`plugin/src/ui/core/viewer/frame-gate.ts:36`). It asks for one through the heartbeat, at
   most once a second (`plugin/src/ui/core/viewer/frame-gate.ts:6`).
5. The decoder is configured from the key frame's own SPS with no `description`, which is how
   Annex B works (`plugin/src/ui/view/screen/player.ts:123`). Behind by more than 3 frames, it
   skips to the next key frame (`plugin/src/ui/view/screen/player.ts:134`).
6. Only the newest picture waits to be painted and older ones are closed
   (`plugin/src/ui/view/screen/player.ts:70`). `requestAnimationFrame` stops in a hidden frame,
   so anything queued would pile up.

A viewer counts as `live` only once a frame is drawn
(`plugin/src/ui/core/viewer/viewer-client.ts:200`).

### The way down to JPEG

| Decoder failure | Next |
|---|---|
| Hardware, before the first picture | Software, `no-preference` (`plugin/src/ui/view/screen/player.ts:126`) |
| Software, before the first picture | JPEG (`plugin/src/ui/view/screen/player.ts:101`) |
| After pictures, third time within 30 s | JPEG (`plugin/src/ui/view/screen/player.ts:107`) |

JPEG lasts as long as the page does. The reopen for it does not take over another view's
picture (`plugin/src/ui/view/surface/surface.ts:130`).

## Silence

With no drawn frame for 5 s the client asks for a key frame (video only, not on the idle
profile). At 10 s it gives up on the viewer (`plugin/src/ui/core/viewer/silence.ts:32`). The
first failure reopens at once and the second in a row stays, with Try again
(`plugin/src/ui/core/viewer/viewer-client.ts:118`). The count starts over only after a picture
lasted 10 s, or a stream that dies at once would reopen for ever.

A still desktop is not a failure because the stream still sends a key frame about every 3 s
(measured, [backend plan](../runs/cua-orca-plugin-20261230-1622/backend-plan.md)).

## Hidden and idle pages

- Hidden for 2 s, a page asks for the `idle` profile, one still every two seconds
  (`plugin/src/ui/core/viewer/profile.ts:36`). The silence watch stops while hidden
  (`plugin/src/ui/core/viewer/viewer-client.ts:220`).
- A sidebar with no pointer or key event for 5 minutes does the same, unless the person holds
  the lease. The full tab does not (`plugin/src/ui/core/viewer/profile.ts:37`).
- Whether Orca reports a closed sidebar as hidden has not been measured.

## What reopens by itself

| End | Then |
|---|---|
| `stream_failed` | Counts as a failure (above) |
| `timed_out` | Reopens once the page is visible (`plugin/src/ui/core/viewer/reopen.ts:73`) |
| Heartbeat answers `gone` | Reopens, but not twice within 30 s (`plugin/src/ui/core/viewer/viewer-client.ts:148`) |
| `space_stopped`, `sidecar_lost` | Waits for a newer Snapshot with it running and health `ok` (`plugin/src/ui/core/viewer/reopen.ts:37`) |
| Open refused because it is not up | The same wait, at most one try every 2 s (`plugin/src/ui/core/viewer/reopen.ts:41`) |
| `displaced` | Waits for the person (`plugin/src/ui/core/viewer/viewer-client.ts:142`) |

When contact returns, a picture given up on is opened again
(`plugin/src/ui/core/viewer/viewer-client.ts:242`).

## One live viewer at a time

Only one viewer streams in the whole plugin (`plugin/src/protocol.ts:234`). `takeOver` is true
only when a person asked: opening the page, picking a computer, Show here or Try again
(`plugin/src/ui/view/surface/surface.ts:243`). Without it `viewer_elsewhere` shows as
`displaced`, which is not a failure (`plugin/src/ui/core/viewer/open.ts:74`).

A press holds for 2 s (`plugin/src/ui/core/viewer/viewer-client.ts:15`). A retry after that
does not take over, because the person may have moved on to the other view
(`plugin/src/ui/core/viewer/viewer-client.ts:110`, commit 293e8fd). The same reason clears the
ask a surface was opened with, so a computer that starts much later does not steal the picture
(`plugin/src/ui/view/surface/surface.ts:105`).

## Watching is not activity

Frames and heartbeats must not keep a computer from pausing: the idle pause counts agent calls,
a person's input and lease changes only
([backend plan](../runs/cua-orca-plugin-20261230-1622/backend-plan.md)). The UI sends
heartbeats every 2 s for as long as the page lives, viewer or not
(`plugin/src/ui/core/viewer/heartbeat.ts:51`), so a backend that treats them as use would never
pause anything.
