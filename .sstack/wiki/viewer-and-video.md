---
summary: The live picture: Orca's post limits, key frames, JPEG fallback, silence, reopening, one viewer at a time
paths: plugin/src/ui/core/viewer/**, plugin/src/ui/view/surface/follow.ts, plugin/src/ui/view/screen/player.ts, plugin/src/ui/view/screen/player.test.ts, plugin/src/ui/view/screen/player.fallback.test.ts, plugin/src/ui/view/screen/screen.ts, plugin/src/ui/view/screen/screen-model.ts, plugin/src/ui/view/screen/screen.css, plugin/src/ui/view/surface/picture.ts, plugin/src/ui/view/surface/agent-posts.ts, plugin/src/ui/core/agent/**, plugin/src/ui/view/screen/agent-pointer.ts, plugin/src/worker/viewer/**, plugin/src/worker/requests/viewer.ts, plugin/src/worker/posts.ts
updated: 2a7b246
---

# Viewer and video

The viewer client (`plugin/src/ui/core/viewer/viewer-client.ts:19`) keeps one picture going for
one page. The player (`plugin/src/ui/view/screen/player.ts:47`) decodes it. Wiring:
[ui-architecture](ui-architecture.md). On top of the picture: [input-and-takeover-ui](input-and-takeover-ui.md).

## What Orca allows

Limits of Orca 1.4.327: the first is from its plugin guide, the uncited rest measured 30 Dec 2026.

- A frame has no network, so video arrives as posts from the worker.
- A post holds at most 256 KiB of JSON, so bytes travel as base64 (`plugin/src/protocol.ts:34`).
- All frames of the plugin share 200 posts per 10 s (`plugin/src/protocol.ts:30`).
- A post over either limit is dropped: no error to the sender, only a line in the plugin's log.

An H.264 delta frame builds on the one before it, so one dropped post stops the picture until
the next key frame. A stream must therefore never be thinned on the way. The rate is set where it is
encoded, by the viewer's profile (`plugin/src/protocol.ts:48`): at most 15 per second, which
leaves 50 posts in 10 s for state (`plugin/src/protocol.ts:32`) and the agent's actions. The worker
answers the viewer requests in `plugin/src/worker/requests/viewer.ts`; the one viewer slot is
`plugin/src/worker/viewer/slot.ts`, the stream `plugin/src/worker/viewer/stream.ts`, the post budget
`plugin/src/worker/posts.ts`. Agent pointer lists (`viewer/agent.ts`) go at most every 500 ms, take at most 20 of their own in the window and only while fewer than 190 posts lie in it; `viewer/hold.ts` holds a failed viewer's place for 3 s.

## From `viewer.open` to a drawn picture

1. The surface first opens a viewer for a computer once it is running with health `ok`
   (`plugin/src/ui/view/surface/follow.ts:59`). Not every later reopen checks again: after
   `timed_out` it reopens even with health `blocked` (`plugin/src/ui/core/viewer/reopen.ts:73`).
2. The offer is `h264` and `jpeg`, or only `jpeg` when WebCodecs says no or the page has given up
   on H.264 (`plugin/src/ui/view/screen/player.ts:172`).
3. An answer for a viewer that was replaced meanwhile is closed
   (`plugin/src/ui/core/viewer/open.ts:81`). An end posted before the id was known is kept and
   applied (`plugin/src/ui/core/viewer/open.ts:108`).
4. Of H.264, the frame gate draws nothing after a new epoch or a gap in `seq` until a key frame
   (`plugin/src/ui/core/viewer/frame-gate.ts:36`); JPEG frames wait for none
   (`plugin/src/ui/core/viewer/frame-gate.ts:27`). It asks for a key frame through the heartbeat,
   at most once a second (`plugin/src/ui/core/viewer/frame-gate.ts:6`).
5. The decoder is configured from the key frame's own SPS with no `description`, which is how
   Annex B works (`plugin/src/ui/view/screen/player.ts:129`). Behind by more than 3 frames, it
   skips to the next key frame (`plugin/src/ui/view/screen/player.ts:140`).
6. Only the newest picture waits to be painted and older ones are closed (`plugin/src/ui/view/screen/player.ts:75`).
   `requestAnimationFrame` stops in a hidden frame, so anything queued would pile up.
7. The viewer counts as `live` when a picture of it has been painted, not when a frame arrives
   (`plugin/src/ui/view/screen/player.ts:71`, `plugin/src/ui/core/viewer/viewer-client.ts:190-191`).
   Until then it is connecting, and no input goes ([input-and-takeover-ui](input-and-takeover-ui.md)).
A hidden frame paints nothing, so its viewer stays `connecting` until the page shows, and never
fails for that: the silence watch goes by the frames the gate accepts, the failure count by the
pictures decoded (`plugin/src/ui/view/screen/player.ts:81`). Ten seconds of accepted frames
without one decoded picture (unreadable stills, a silent decoder, a canvas with no 2D context) is
a failure like any other (`plugin/src/ui/core/viewer/failures.ts:29-31`). A hidden page that shows again
starts those ten seconds over (`plugin/src/ui/core/viewer/failures.ts:25`).

### The way down to JPEG

| Decoder failure | Next |
|---|---|
| `prefer-hardware`, before the first picture | `no-preference`, which still allows hardware (`plugin/src/ui/view/screen/player.ts:132`) |
| `no-preference`, before the first picture | JPEG (`plugin/src/ui/view/screen/player.ts:107`) |
| After pictures, third time within 30 s | JPEG (`plugin/src/ui/view/screen/player.ts:113`) |

JPEG lasts as long as the page does. The reopen for it does not take over another view's
picture (`plugin/src/ui/view/surface/picture.ts:32`).

## The agent's actions

`viewer.agent` tells the viewer's page what the agent just did with mouse and keyboard, never the
text or key: at most 16 actions a post (`plugin/src/protocol.ts:403`, `plugin/src/protocol.ts:42`),
and of a longer one the page uses the last 16 (`plugin/src/ui/view/surface/agent-posts.ts:22`).
It is drawn while the viewer is live, contact is up, health `ok`, the computer running, no take under
way and the lease owner `agent`, so not `agent_requested_human`
(`plugin/src/ui/core/agent/agent-model.ts:51`). A post for another viewer or a hidden page is dropped
(`plugin/src/ui/view/surface/agent-posts.ts:21`); one plays in at most 400 ms
(`plugin/src/ui/core/agent/playback.ts:46`). A page that becomes hidden stops and hides the pointer
at once, until the next action (`plugin/src/ui/view/screen/agent-pointer.ts:191-194`). A post that
overtakes a drag not yet shown puts the pointer at the drag's end
(`plugin/src/ui/core/agent/playback.ts:37`), as does a canvas whose box or shape changes
(`plugin/src/ui/view/screen/agent-pointer.ts:178-180`).

## Silence

With no frame past the gate for 5 s the client asks for a key frame (video only, not on the idle
profile). At 10 s it gives up on the viewer (`plugin/src/ui/core/viewer/silence.ts:32`). The
first failure reopens at once and the second in a row stays, with Try again
(`plugin/src/ui/core/viewer/viewer-client.ts:124`, `plugin/src/ui/core/viewer/failures.ts:14`).
The count starts over once pictures have been decoded for 10 s (with no such wait, a stream that
dies at once would reopen for ever; `plugin/src/ui/core/viewer/failures.ts:19-23`), on every
`open()` (a computer taken up, Try again, Show here, the reopen for JPEG), when contact returns,
and when a picture shown elsewhere comes back (`plugin/src/ui/core/viewer/viewer-client.ts:161`,
`plugin/src/ui/core/viewer/viewer-client.ts:232`, `plugin/src/ui/core/viewer/viewer-client.ts:94`).
A still desktop is not a failure because the stream still sends a key frame about every 3 s
(measured, [backend plan](../runs/cua-orca-plugin-20261230-1622/backend-plan.md)).

## Hidden and idle pages

- Hidden for 2 s, a page asks for the `idle` profile, one still every two seconds
  (`plugin/src/ui/core/viewer/profile.ts:36`). The silence watch stops while hidden
  (`plugin/src/ui/core/viewer/viewer-client.ts:211`).
- A sidebar with no person or agent active for 5 minutes does the same, unless the person holds
  the lease. A pointer or key event, an agent action on the computer watched (a newer one in a
  Snapshot, or a `viewer.agent` post), a lease change and an `open()` start the five minutes again
  (`plugin/src/ui/core/viewer/viewer-client.ts:224`, `plugin/src/ui/core/viewer/viewer-client.ts:201`,
  `plugin/src/ui/view/surface/agent-posts.ts:23`, `plugin/src/ui/core/viewer/viewer-client.ts:163`).
  The full tab does not go idle this way (`plugin/src/ui/core/viewer/profile.ts:37`).
- Whether Orca reports a closed sidebar as hidden has not been measured.
- Watching is not activity to the daemon: refresh frames and the UI's heartbeats (every 2 s while
  the page lives, `plugin/src/ui/core/viewer/heartbeat.ts:51-56`) leave its idle clock alone, or
  nothing would ever pause. An agent's request for a person and its time-out don't move it either.
  What does: [control-and-limits](control-and-limits.md), [daemon-viewer-and-input](daemon-viewer-and-input.md).

## What reopens by itself

| End | Then |
|---|---|
| `stream_failed` | Counts as a failure (above) |
| `timed_out` | Reopens once the page is visible (`plugin/src/ui/core/viewer/reopen.ts:73`) |
| Heartbeat answers `gone` | Reopens, but not twice within 30 s (`plugin/src/ui/core/viewer/ends.ts:38-42`) |
| `space_stopped`, `sidecar_lost` | Waits for a newer Snapshot with it running and health `ok` (`plugin/src/ui/core/viewer/reopen.ts:37`) |
| Open refused because it is not up | The same wait, at most one try every 2 s (`plugin/src/ui/core/viewer/reopen.ts:41`) |
| `displaced` | Asks again every 5 s without taking over, below (`plugin/src/ui/core/viewer/elsewhere.ts:9`) |
| Contact returns | A picture given up on is opened again, unless refused as `not_from_page` (`plugin/src/ui/core/viewer/viewer-client.ts:234`) |

## One live viewer at a time

Only one viewer streams in the whole plugin (`plugin/src/protocol.ts:333`). `takeOver` is true
only when a person asked: opening the page, picking a computer, Show here, Try again
(`plugin/src/ui/view/surface/follow.ts:78`), or a computer just made or re-attached being put on
show (`plugin/src/ui/panel/shown-space/show-wish.ts:46`). Without it `viewer_elsewhere` shows as
`displaced`, which is not a failure (`plugin/src/ui/core/viewer/open.ts:89`).

A `displaced` page gets the picture back by itself once the other view has gone. Its tries never
take over, show nothing until one gets a viewer, and go on after any refusal but `not_from_page`
(`plugin/src/ui/core/viewer/open.ts:88`, `plugin/src/ui/core/viewer/open.ts:115`). The other view
may be on any computer, so the page asks only while visible, and once for 5 s without a break
health has been `ok`, its own computer running, the same ones running and none busy. Busy holds
the tries for at most a minute without a break, and one `creating` never does
(`plugin/src/ui/core/viewer/elsewhere.ts:45-58`). Tries are 5 s apart, so one comes 5 to
10 s after a change. A view that had the picture reopens on the first Snapshot with its computer up,
so it is first. A computer paused or stopped for longer is given up: after Resume, its view needs
Show here. A page that hears of a restart only after that viewer has ended can still ask in between.
A press holds for 2 s (`plugin/src/ui/core/viewer/viewer-client.ts:17`); an open still waiting
for the [page key](ui-architecture.md#a-request-only-a-person-may-make) then is not sent. A retry after that does
not take over: the person may have moved on to the other view (`plugin/src/ui/core/viewer/viewer-client.ts:57`,
commit 293e8fd). The same reason makes an ask hold for its own moment (the tab's is when its file is in): a computer that is not up then does not
take the picture when it comes up (`plugin/src/ui/view/surface/follow.ts:65`).
