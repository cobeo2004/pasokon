---
summary: UI layers, how a Snapshot reaches the screen and a press reaches the worker, and where to start a change
paths: plugin/src/protocol.ts, plugin/src/ui/core/state/**, plugin/src/ui/core/result.ts, plugin/src/ui/view/surface/surface.ts, plugin/src/ui/view/surface/picture.ts, plugin/src/ui/view/surface/settling.ts, plugin/src/ui/view/surface/bridge.ts, plugin/src/ui/view/surface/page-key.ts, plugin/src/ui/view/surface/agent-posts.ts, plugin/src/ui/view/surface/selected-space.ts, plugin/src/ui/view/surface/follow.ts, plugin/src/ui/view/surface/idle-setting.ts, plugin/src/ui/view/approval/**, plugin/src/ui/view/elements/**, plugin/src/ui/view/words.ts, plugin/src/ui/view/base.css, plugin/src/worker/main.ts
updated: c9b7dfc
---

# UI architecture

The UI is two Orca frames, a sidebar panel and a full editor tab, that talk to one worker. The real worker is
`plugin/src/worker/` and the real pages are `plugin/src/ui/panel/index.html` and `plugin/src/ui/tab/index.html` (see
[orca-worker](orca-worker.md)); the stand-in worker (`plugin/test-fixture/worker.ts:1`) still drives the headless page
checks. This slice does not load the plugin into Orca or draw a real desktop.

Read next: [viewer-and-video](viewer-and-video.md) for the picture, [input-and-takeover-ui](input-and-takeover-ui.md)
for control, [sidebar-and-tab](sidebar-and-tab.md) for the two pages, [plugin-testing](plugin-testing.md). The backend
entry page is [architecture](architecture.md).

## Layers

```mermaid
flowchart TD
  W[worker] <-->|protocol.ts| B[view/surface/bridge.ts]
  B --- S[view/surface: one surface]
  S --> C[core: store, viewer, input queue, keys]
  P[panel/] --> S
  T[tab/] --> S
  S --> V[view/screen: player]
  P --> X[view: screen, lease, space, approval, elements]
  T --> X
```

- `core/` has no DOM and imports nothing from `view/`. Time, timers and `request` are passed in,
  which is why tests can drive it with a fake clock (PR #1).
- `createSurface` wires store, picture, input, control and the settling clock, and both pages build
  on what it returns (`plugin/src/ui/view/surface/surface.ts:28`). The picture is the viewer client
  and the player wired to each other (`plugin/src/ui/view/surface/picture.ts:8`). Only the bridge
  calls `orca` (`plugin/src/ui/view/surface/bridge.ts:1`), so a change in Orca's frame API lands in one file.
- There is no framework and no bundler. A frame can import only the plugin's own files, so a
  bare package would not resolve (Orca 1.4.327), and the UI is small enough to do without.

## One Snapshot, from the worker to the screen

1. The worker posts `state.changed` (`plugin/src/protocol.ts:405`). The surface also asks
   `state.get` when it opens (`plugin/src/ui/view/surface/surface.ts:165`).
2. The store keeps it unless its `rev` is older (`plugin/src/ui/core/state/store.ts:58`).
3. `update` runs (`plugin/src/ui/view/surface/surface.ts:79`). The settling clock hears the health
   first, so that no part takes away what is about to be kept
   (`plugin/src/ui/view/surface/surface.ts:81`). `follow.watch` (`plugin/src/ui/view/surface/follow.ts:47`) picks the shown computer with the page's
   own `choose` and feeds the viewer client. `bind` tells control and input that
   the lease, viewer, contact or health moved (`plugin/src/ui/view/surface/surface.ts:66`). Then each part renders itself.

Video frames skip all of this: they go from the bridge to the viewer client and the player
(`plugin/src/ui/view/surface/surface.ts:147`). The first paint is the exception: the player tells the client, the state
turns `live`, so `bind` runs and the parts redraw (`plugin/src/ui/view/surface/picture.ts:28`,
`plugin/src/ui/view/surface/surface.ts:99-102`). `viewer.agent` skips it too: `view/surface/agent-posts.ts` hands it to
`onAgent` (`plugin/src/ui/view/surface/surface.ts:184`), and `view/screen/agent-pointer.ts` draws it, with its pure
parts in `core/agent/`: what to show, where the word goes and how a post plays.

`ready` follows the live health. `settling` is for drawing only: true for up to 3 s after health
leaves `ok`, then the parts draw what is true
(`plugin/src/ui/view/surface/settling.ts:28`; see [sidebar-and-tab](sidebar-and-tab.md#setup)).

## One press, back to the worker

- Take Control: `lease.take` (`plugin/src/ui/view/surface/control.ts:54`). The answered lease is
  laid over the Snapshot by epoch until a fresh `state.get` arrives
  (`plugin/src/ui/view/surface/selected-space.ts:25`), so the UI never goes back to the old owner.
- A key or pointer on the picture: `bind` runs first, so a press is judged against the newest
  lease (`plugin/src/ui/view/surface/input.ts:116`). The queue then sends `viewer.input` with the
  viewer id and lease epoch (`plugin/src/ui/view/surface/input.ts:89`).
- A button such as Start or Stop: `space.run` (`plugin/src/ui/view/screen/screen.ts:97`). The
  effect arrives in a later Snapshot.

## A request only a person may make

Eighteen requests carry `pageKey`: those that take or give back control, open a viewer of either kind, use the clipboard, add a computer or read its console or a project's output, run a computer or a leftover, run a project or allow its port, and list, change or answer for a [saved credential](vault.md). No caller sees it. `view/surface/page-key.ts` wraps the bridge's `request`, adds the key the surface read from `orca.secrets` when it was made, and on `not_from_page` reads once more and repeats once (`plugin/src/ui/view/surface/page-key.ts:51`). Only these wait for a read, for 2 s at most (`plugin/src/ui/view/surface/bridge.ts:35`), so input keeps its order. A `viewer.open` asks `still` after each wait, so one that waited too long is never sent late. Keep and Delete of a removed workspace's credentials ask it too, and go only while the count on show is the same (`plugin/src/ui/panel/credentials/left-overs.ts:83`). Give a new request `pageKey` in `protocol.ts` and the type check names the lists that miss it. Why, and what it does not stop: [orca-worker](orca-worker.md#who-may-act-as-the-person).

## The contract

`plugin/src/protocol.ts` is what both sides import; saved logins and keys sit in `vault-protocol.ts`,
which it re-exports ([vault](vault.md)). It is frozen, and a change needs the UI and backend leads to agree (`plugin/src/protocol.ts:1`). It holds types and constants only,
including the limits and video profiles (`plugin/src/protocol.ts:34`). It is over the
250-line guide, because it is one agreed contract (PR #14).

## `rev`

The worker posts whole Snapshots because a post can be dropped (`plugin/src/protocol.ts:8`). Every heartbeat answers the
current `rev`, and a higher one makes the UI refetch (`plugin/src/ui/core/state/store.ts:117`).

The UI counts on the worker's `rev` starting from its clock, so that it goes backwards only when that clock was set
back. A heartbeat that was sent after the stored Snapshot arrived, and answers a lower `rev`, forces a refetch
(`plugin/src/ui/core/state/store.ts:118`, commit 369195c). Its answer becomes the new baseline, or a newer Snapshot
posted meanwhile does (`plugin/src/ui/core/state/store.ts:79`). Without that, later Snapshots would be ignored as old
until the `rev` caught up.

## Lost, not ready and rate limited

| | Means | Seen as | What the UI does |
|---|---|---|---|
| Lost contact | The worker did not answer | `state.get` failed for another reason than rate limit (`plugin/src/ui/core/state/store.ts:95`) | Says so, retries after 1, 2, 4, then every 8 s (`plugin/src/ui/core/state/store.ts:14`), stops input |
| Not ready | The worker answers, but pasokon can't be trusted with input | `health.state` is not `ok` (`plugin/src/protocol.ts:221`) | Nothing new goes to a computer, releases still do, control can't be taken |
| Rate limited | Orca refused the call | error code `rate_limited` | Waits `retryAfterMs`. Says nothing about the worker (`plugin/src/ui/core/state/store.ts:90`) |

Two unanswered heartbeats only trigger a `state.get`; only its failure says contact is lost
(`plugin/src/ui/view/surface/surface.ts:105`).

## Errors are values

A handler answers `{ ok: false, error }` and never throws a pasokon code, because Orca passes
only its own codes through and turns any other into `action_failed`
(`plugin/src/protocol.ts:6`). What the UI does catch is Orca's side: rate limit, time limit, a
dead worker. A caller that wants a result turns that into `backend_failed`, as `answered` does
(`plugin/src/ui/core/result.ts:50`).
Input, opens, heartbeats and `state.get` have short time limits, the last two so a worker that
stopped answering is noticed (`plugin/src/ui/view/surface/bridge.ts:16`). A new `ErrorCode`
without a sentence fails the type check (`plugin/src/ui/core/result.ts:13`).

## Text from outside

Agent reasons and labels, what a credential is asked for, names, failure messages and a project's output can say anything, so they enter as
text only: `el` throws on `innerHTML` (`plugin/src/ui/view/elements/el.ts:18`) and `setText`
writes `textContent` (`plugin/src/ui/view/elements/el.ts:31`).

## Stylesheets

A page links `base.css`, `screen/screen.css`, `screen/agent-pointer.css`, `lease/lease.css`,
`elements/menu.css`, then `panel.css` or `tab.css`, then any part's own sheet (`plugin/test-fixture/pages/panel.html:6`,
`plugin/test-fixture/pages/tab.html:6`, PR #14). Later rules win, so the order matters.
`[hidden]` is forced to hide whatever a component's rules say (`plugin/src/ui/view/base.css:18`).

## Where to start

| Task | Open |
|---|---|
| Add a request | `protocol.ts` (agree it first), its time limit in `view/surface/bridge.ts`, the real worker in `src/worker/requests/` and its tests, the stand-in in `test-fixture/worker/`, the fake in `ui/testing/fake-host.ts` |
| Add a status or operation | `protocol.ts`, `view/words.ts`, `view/space/status-words.ts`, `view/screen/screen-model.ts`, `view/space/more-model.ts`, `panel/no-room/no-room-model.ts`, the stand-in's `test-fixture/worker/spaces.ts`, a scenario |
| Change words | `view/words.ts` for sentences both pages share, else the part's model file |
| Change which computer shows | `core/state/selection.ts`; `view/surface/selected-space.ts` holds it, `follow.ts` points the picture at it |
| Change a rule both pages use | `view/words.ts` (words, `removeLabel`, `timeText`), `core/result.ts` (`answered`), `core/state/space-order.ts`, `view/elements/timer.ts` |
| Add a sidebar part | `panel/panel.ts`, plus its stylesheet link in `panel/index.html` and `test-fixture/pages/panel.html` |
| Change [sync, setup, server or port](project-setup.md) | `view/project/` (model, words, requests), `panel/project/`, `tab/menus/project.ts` |
| Change the [approval card](vault.md#the-approval-card) | `view/approval/`; where it stands is `panel/panel.ts` and `tab/tab.ts` |
| Add a tab button | `tab/tab.ts` and `tab/toolbar/` |
| Change input timing | `core/pacing.ts`, `core/input/input-queue.ts`, `core/input/held.ts` |
| Change the picture | `core/viewer/` (the client; `elsewhere.ts`, `failures.ts`, `ends.ts`), `view/screen/player.ts`, `view/surface/picture.ts`, the profiles in `protocol.ts` |
| Change the agent's pointer | `core/agent/`, `view/screen/agent-pointer.ts` and `.css`, its words in `view/words.ts` |

The type check names no file for a new `space.run` operation, so the list in that row is all there
is to go by. A new status or busy `op` does fail it in `view/words.ts`, and a status in
`view/space/status-words.ts` too.
