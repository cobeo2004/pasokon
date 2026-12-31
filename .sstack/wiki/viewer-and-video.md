---
summary: The live picture: Orca's post limits, key frames, JPEG fallback, silence, reopening, one viewer at a time
paths: plugin/src/ui/core/viewer/**, plugin/src/ui/view/screen/player.ts, plugin/src/ui/view/screen/player.test.ts, plugin/src/ui/view/screen/player.fallback.test.ts, plugin/src/ui/view/screen/screen.ts, plugin/src/ui/view/screen/screen-model.ts, plugin/src/ui/view/screen/screen.css, plugin/src/ui/view/surface/picture.ts, plugin/src/ui/view/surface/agent-posts.ts, plugin/src/ui/core/agent/**, plugin/src/ui/view/screen/agent-pointer.ts, plugin/src/worker/viewer/**, plugin/src/worker/requests/viewer.ts, plugin/src/worker/posts.ts
updated: aec2050
---

# Viewer and video

The viewer client (`plugin/src/ui/core/viewer/viewer-client.ts:26`) keeps one picture going for
one page. The player (`plugin/src/ui/view/screen/player.ts:45`) decodes it. Wiring:
[ui-architecture](ui-architecture.md). On top of the picture: [input-and-takeover-ui](input-and-takeover-ui.md).

## What Orca allows

Limits of Orca 1.4.327: the first is from its plugin guide, the uncited rest measured 30 Dec 2026.

- A frame has no network, so video arrives as posts from the worker.
- A post holds at most 256 KiB of JSON, so bytes travel as base64 (`plugin/src/protocol.ts:17`).
- All frames of the plugin share 200 posts per 10 s (`plugin/src/protocol.ts:13`).
- A post over either limit is dropped: no error to the sender, only a line in the plugin's log.

An H.264 delta frame builds on the one before it, so one dropped post stops the picture until
the next key frame. A stream must therefore never be thinned on the way. The rate is set where it is
encoded, by the viewer's profile (`plugin/src/protocol.ts:31`): at most 15 per second, which
leaves 50 posts in 10 s for state (`plugin/src/protocol.ts:15`) and the agent's actions (below). The
worker answers the viewer requests in `plugin/src/worker/requests/viewer.ts`; the one viewer slot is
`plugin/src/worker/viewer/slot.ts`, the stream `plugin/src/worker/viewer/stream.ts`, and the post
budget `plugin/src/worker/posts.ts`. Agent pointer lists (`viewer/agent.ts`) take at most 20 of their own in the window and only while fewer than 190 posts lie in it; `viewer/hold.ts` holds a failed viewer's place for 3 s.

## From `viewer.open` to a drawn picture

1. The surface first opens a viewer for a computer once it is running with health `ok`
   (`plugin/src/ui/view/surface/surface.ts:100`). Not every later reopen checks again: after
   `timed_out` it reopens even with health `blocked` (`plugin/src/ui/core/viewer/reopen.ts:73`).
2. The offer is `h264` and `jpeg`, or only `jpeg` when WebCodecs says no or the page has given up
   on H.264 (`plugin/src/ui/view/screen/player.ts:169`).
3. An answer for a viewer that was replaced meanwhile is closed
   (`plugin/src/ui/core/viewer/open.ts:75`). An end posted before the id was known is kept and
   applied (`plugin/src/ui/core/viewer/open.ts:97`).
4. Of H.264, the frame gate draws nothing after a new epoch or a gap in `seq` until a key frame
   (`plugin/src/ui/core/viewer/frame-gate.ts:36`); JPEG frames wait for none
   (`plugin/src/ui/core/viewer/frame-gate.ts:27`). It asks for a key frame through the heartbeat,
   at most once a second (`plugin/src/ui/core/viewer/frame-gate.ts:6`).
5. The decoder is configured from the key frame's own SPS with no `description`, which is how
   Annex B works (`plugin/src/ui/view/screen/player.ts:126`). Behind by more than 3 frames, it
   skips to the next key frame (`plugin/src/ui/view/screen/player.ts:137`).
6. Only the newest picture waits to be painted and older ones are closed
   (`plugin/src/ui/view/screen/player.ts:73`). `requestAnimationFrame` stops in a hidden frame,
   so anything queued would pile up.
7. The viewer counts as `live` when a picture of it has been painted, not when a frame arrives
   (`plugin/src/ui/view/screen/player.ts:69`, `plugin/src/ui/core/viewer/viewer-client.ts:194-195`).
   Until then it is connecting, and no input goes ([input-and-takeover-ui](input-and-takeover-ui.md)).

A hidden frame paints nothing, so its viewer stays `connecting` until the page shows. The silence
watch and the failure count go by the frames the gate accepts, not by paint: stills that cannot be
read leave the page connecting for good (`plugin/src/ui/view/screen/player.ts:162`).

### The way down to JPEG

| Decoder failure | Next |
|---|---|
| `prefer-hardware`, before the first picture | `no-preference`, which still allows hardware (`plugin/src/ui/view/screen/player.ts:129`) |
| `no-preference`, before the first picture | JPEG (`plugin/src/ui/view/screen/player.ts:104`) |
| After pictures, third time within 30 s | JPEG (`plugin/src/ui/view/screen/player.ts:110`) |

JPEG lasts as long as the page does. The reopen for it does not take over another view's
picture (`plugin/src/ui/view/surface/picture.ts:31`).

## The agent's actions

`viewer.agent` tells the viewer's page what the agent just did with mouse and keyboard, never the
text or key: at most 16 actions a post (`plugin/src/protocol.ts:292`, `plugin/src/protocol.ts:25`).
It is drawn while the viewer is live, contact is up, health `ok`, the computer running, no take under
way and the lease owner `agent`, so not `agent_requested_human`
(`plugin/src/ui/core/agent/agent-model.ts:51`). A post for another viewer or a hidden page is dropped
(`plugin/src/ui/view/surface/agent-posts.ts:12`); one plays in at most 400 ms
(`plugin/src/ui/core/agent/playback.ts:45`). The budget agreed for the worker: one post per 500 ms at
most and 30 in 10 s, within the 190 of `plugin/src/worker/posts.ts:9`, the first to be left out.

## Silence

With no frame past the gate for 5 s the client asks for a key frame (video only, not on the idle
profile). At 10 s it gives up on the viewer (`plugin/src/ui/core/viewer/silence.ts:32`). The
first failure reopens at once and the second in a row stays, with Try again
(`plugin/src/ui/core/viewer/viewer-client.ts:130`, `plugin/src/ui/core/viewer/failures.ts:12`).
The count starts over once frames have been accepted for 10 s (with no such wait, a stream that
dies at once would reopen for ever; `plugin/src/ui/core/viewer/failures.ts:18-21`), on every
`open()` (a computer taken up, Try again, Show here, the reopen for JPEG), when contact returns,
and when a picture shown elsewhere comes back (`plugin/src/ui/core/viewer/viewer-client.ts:167`,
`plugin/src/ui/core/viewer/viewer-client.ts:236`, `plugin/src/ui/core/viewer/viewer-client.ts:97`).
A still desktop is not a failure because the stream still sends a key frame about every 3 s
(measured, [backend plan](../runs/cua-orca-plugin-20261230-1622/backend-plan.md)).

## Hidden and idle pages

- Hidden for 2 s, a page asks for the `idle` profile, one still every two seconds
  (`plugin/src/ui/core/viewer/profile.ts:36`). The silence watch stops while hidden
  (`plugin/src/ui/core/viewer/viewer-client.ts:215`).
- A sidebar with no pointer or key event for 5 minutes does the same, unless the person holds
  the lease. A lease change or an `open()` starts the five minutes again
  (`plugin/src/ui/core/viewer/viewer-client.ts:169`, `plugin/src/ui/core/viewer/viewer-client.ts:205`).
  The full tab does not go idle this way (`plugin/src/ui/core/viewer/profile.ts:37`).
- Whether Orca reports a closed sidebar as hidden has not been measured.

## What reopens by itself

| End | Then |
|---|---|
| `stream_failed` | Counts as a failure (above) |
| `timed_out` | Reopens once the page is visible (`plugin/src/ui/core/viewer/reopen.ts:73`) |
| Heartbeat answers `gone` | Reopens, but not twice within 30 s (`plugin/src/ui/core/viewer/ends.ts:39-43`) |
| `space_stopped`, `sidecar_lost` | Waits for a newer Snapshot with it running and health `ok` (`plugin/src/ui/core/viewer/reopen.ts:37`) |
| Open refused because it is not up | The same wait, at most one try every 2 s (`plugin/src/ui/core/viewer/reopen.ts:41`) |
| `displaced` | Asks again every 5 s without taking over, below (`plugin/src/ui/core/viewer/elsewhere.ts:9`) |
| Contact returns | A picture given up on is opened again (`plugin/src/ui/core/viewer/viewer-client.ts:238`) |

## One live viewer at a time

Only one viewer streams in the whole plugin (`plugin/src/protocol.ts:251`). `takeOver` is true
only when a person asked: opening the page, picking a computer, Show here, Try again
(`plugin/src/ui/view/surface/surface.ts:240`), or a computer just made or re-attached being put on
show (`plugin/src/ui/panel/shown-space/show-wish.ts:46`). Without it `viewer_elsewhere` shows as
`displaced`, which is not a failure (`plugin/src/ui/core/viewer/open.ts:78`).

A `displaced` page gets the picture back by itself once the other view has gone. Its tries never
take over, show nothing until one gets a viewer, and go on after any refusal
(`plugin/src/ui/core/viewer/open.ts:77`, `plugin/src/ui/core/viewer/open.ts:104`). The other view
may be on any computer, so the page asks only while visible, and once for 5 s without a break
health has been `ok`, its own computer running, none busy (one `creating` aside) and the same ones
running (`plugin/src/ui/core/viewer/elsewhere.ts:41-51`). Tries are 5 s apart, so one comes 5 to
10 s after a change. A view that had the picture reopens on the first Snapshot with its computer up,
so it is first. A computer paused or stopped for longer is given up: after Resume, its view needs
Show here. A page that hears of a restart only after that viewer has ended can still ask in between.

A press holds for 2 s (`plugin/src/ui/core/viewer/viewer-client.ts:17`). A retry after that
does not take over, because the person may have moved on to the other view
(`plugin/src/ui/core/viewer/viewer-client.ts:124`, commit 293e8fd). The same reason makes an ask
hold for its own moment (the tab's is when its file is in): a computer that is not up then does not
take the picture when it comes up (`plugin/src/ui/view/surface/surface.ts:106`).

## Watching is not activity

The plan pauses a computer after 30 minutes without an agent call, human input or lease change.
Watching does not count, nor do the stream's refresh frames
([backend plan](../runs/cua-orca-plugin-20261230-1622/backend-plan.md), line 98). The UI sends
heartbeats every 2 s for as long as the page lives, viewer or not
(`plugin/src/ui/core/viewer/heartbeat.ts:51-56`), so counting those would never pause anything; the
daemon takes no heartbeat route. An agent's request for a person and its time-out don't restart the
idle clock. What moves it, and when closing a viewer releases held input, are in
[control-and-limits](control-and-limits.md) and [daemon-viewer-and-input](daemon-viewer-and-input.md).
