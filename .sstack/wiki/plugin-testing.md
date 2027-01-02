---
summary: UI tests: fakes, stand-in worker, headless Chrome checks, shots, random sessions, and the traps in each
paths: plugin/test-fixture/**, plugin/src/ui/testing/**, plugin/src/ui/view/approval/privacy.test.ts, plugin/src/ui/privacy.test.ts, plugin/src/ui/view/surface/surface.random.test.ts, plugin/src/ui/view/surface/surface.health.random.test.ts
updated: 2a7b246
---

# Plugin testing

The commands are listed in [AGENTS.md](../../AGENTS.md). Nothing here runs inside Orca or
against a real desktop. What is under test is described in [ui-architecture](ui-architecture.md).

## Three layers

| Layer | What runs | Catches | Misses |
|---|---|---|---|
| Unit tests beside the code, with fakes from `plugin/src/ui/testing` | Node, through `orca plugin test plugin` | Models, store, viewer, queue, whole-surface timing | Layout and styles: the fake document has none (`plugin/src/ui/testing/fake-dom.ts:1`) |
| Stand-in worker (`plugin/test-fixture/worker.ts:1`) | Its own tests, under the same command | The contract from the worker's side: scenarios, streaming, one viewer | What a real backend does |
| Page checks (`plugin/test-fixture/checks/run.mjs:1`) | The fixture pages in headless Chrome | Real events, focus, geometry, decoding, styles | Orca itself |

`orca plugin validate` and `check` run on the built fixture. Orca's own tools cannot drive HTML panels (`plugin shot
--act` and `*.check.ts` do not work on them, Orca 1.4.327), so the repo has its own Chrome harness. A custom editor can
be shot and driven through Orca, with its window hidden or minimized.

The stand-in enforces neither Orca's post budget nor its request limit, refuses settings
(`plugin/test-fixture/preview/stand-in.mjs:137`) and draws with approximate theme colours
(`plugin/test-fixture/preview/theme.mjs:3`).

## Adding a scenario

A scenario is a whole Snapshot by name. Sidebar ones go in `sidebar-scenarios.ts`, a project's in
`project-scenarios.ts`, [credentials'](vault.md#trying-it) in `vault-scenarios.ts` and `approval-scenarios.ts`, shared ones in `scenarios.ts` (`plugin/test-fixture/worker/acts.ts:20`). A test requires every
computer status and lease shape to have a shared scenario (`plugin/test-fixture/scenarios.test.ts:8`).

For a moment rather than a state, such as a lost frame, a stall, lost contact or a refusal, use `fixture.act`
(`plugin/test-fixture/worker/acts.ts:24`). `fixture.calls` reads back the requests the UI made, the last 5,000 of them
(`plugin/test-fixture/worker/requests.ts:12`). Its `do: 'agent'` posts `viewer.agent` to the live viewer's page: the
actions without `seq` and `at`, which the stand-in adds, `at` rising by `apartMs`
(`plugin/test-fixture/worker/stream.ts:159`). While `offline` the stand-in posts nothing, neither pictures nor these
(`plugin/test-fixture/worker/stream.ts:160-161`). `do: 'connect'` makes the next connection to a remote computer, by
Create or Connect again, take `ms` and fail with `trouble` if that is given (`plugin/test-fixture/scripted.ts:11`). A
[project](project-setup.md#trying-it) has its own two.

The stand-in writes a page key at start, one secret store for a worker and its page, and refuses a missing or wrong key as [pasokon's worker](orca-worker.md#who-may-act-as-the-person) does (`plugin/test-fixture/worker/page-key.ts:35`). `do: 'page_key'` gives a new key, as a restart does; `do: 'no_secrets'` is a Mac that cannot encrypt: every read fails and no key is asked for. A page reads its key as it opens, so a check of the second reloads the page after the act (`plugin/test-fixture/checks/page-key.check.mjs`). `fixture.calls` leaves the key out and says `keyed: true`.

## Adding a unit test

- Time is `fakeClock`: `advance(ms)` runs due timers in order and settles resolved promises between them
  (`plugin/src/ui/testing/fake-clock.ts:22`). Nothing sleeps. A promise chain longer than `settle`'s 30 turns needs
  another call (`plugin/src/ui/testing/fake-clock.ts:4`).
- Start from a rig: `surface-rig.ts`, `viewer-rig.ts`, `queue-rig.ts`, `control-rig.ts`, `player-rig.ts`,
  `agent-pointer-rig.ts`, `approval-rig.ts` (the card alone), or `fake-host.ts` for a whole surface over a worker that can be cut off, rate limited or made
  to fail. `panel-page.ts` and `tab-page.ts` start a whole page, `credentials-page.ts` one for [credentials](vault.md),
  and `project-page.ts` waits out the 500 ms a [new project button](project-setup.md) takes no press.
- Compare fake elements with `assert.ok(a === b)`. A failed `assert.equal` on two of them takes
  minutes to print their trees.
- A rig's worker puts the page key into a request only a person may make, unless the test writes its own; `keyed: false` asks as a shell would (`plugin/src/worker/testing/rig.ts`, `plugin/test-fixture/worker/rig.ts`).
- A fake surface must have `ready`. Without it controls turn off and nothing fails the type
  check (`plugin/src/ui/testing/fake-surface.ts:26`). It may leave `settling` out, which reads as false.
- The test host ignores a request's `timeoutMs`: a test of no answer rejects the request itself.
  `written()` takes `console.error`, so a debug line printed inside it is never seen.
- A frame is not a picture: a viewer is `live` only once painted. `viewer-rig.ts` paints what it sends, and
  `surface-rig.ts` runs animation frames at once unless a test holds them with `holdPaint` and runs them with `paint`
  (`plugin/src/ui/testing/surface-rig.ts:153-154`). A bare `createViewerClient` needs `decoded()` and `painted()` from
  its `onFrame`, as `viewer-rig.ts` and `plugin/test-fixture/worker/surfaces.ts` have: without the first, 10 s of frames
  fail the viewer.
- `pageHost` and `panelPage` take a `Browser`, to give a page a window with `VideoDecoder` or a
  canvas with no 2D context (`plugin/src/ui/testing/page-host.ts:10`).
- `privacy.test.ts` holds the rule that typed text, tokens, the page key, log and output lines and a failure's details
  reach no log, storage or error (`plugin/src/ui/privacy.test.ts:25`), nor an element what an agent's post carries beyond
  its own fields (`plugin/src/ui/privacy.test.ts:202`).

## Adding a page check and taking shots

Add `check(name, options, run)` to a `*.check.mjs` file in `checks/`; `run.mjs` picks up every
one, three at a time, and fails a check if the page reported an error
(`plugin/test-fixture/checks/run.mjs:42`). A check's second argument opens another page over the same
worker, as a second Orca window is (`plugin/test-fixture/preview/page.mjs:47`). One that has not ended in 120 s fails and frees its lane
(`plugin/test-fixture/checks/run.mjs:15`). Pass part of a name to run fewer. `harness.mjs` has
the common steps, such as waiting for a picture and taking control. The option `reducedMotion`
emulates the system setting (`plugin/test-fixture/preview/page.mjs:95`).

`preview/preview.mjs` draws one page to a PNG, with a scenario, size, theme and input steps
(`plugin/test-fixture/preview/preview.mjs:5`); `preview/take-shots.mjs <folder>` takes the
listed set. Shots are not committed. Two runs differ in the video and pulsing status text
(measured 31 Dec 2026), so compare by looking before calling a difference a change.

A mark on its way is held for a still: `{"freeze": ms}` pauses every animation and transition at
that time (`plugin/test-fixture/preview/act.mjs:130`), and a shot with `settle: 0` is taken at once
(`plugin/test-fixture/preview/shoot.mjs:15`). `preview/agent-run.mjs <folder> [panel|tab]` plays each
kind of agent action, one a second, and takes a picture of each
(`plugin/test-fixture/preview/agent-run.mjs:4`). The Chrome path is the macOS one (`plugin/test-fixture/preview/chrome.mjs:9`).

## Random sessions

In the repo, each with fixed seeds so a failure can be replayed:

| Test | Holds |
|---|---|
| `plugin/src/ui/core/input/input-queue.random.test.ts:114` | Nothing left down, nothing released under a finger without a failure, order kept |
| `plugin/src/ui/view/surface/surface.random.test.ts:214` | Only a press takes control; no input after a hand back is asked, without the lease, to a stopped computer or while contact is lost; nothing left down |
| `plugin/src/ui/view/surface/surface.random.test.ts:231` | The same with health coming and going: only releases go while not ready |
| `plugin/src/ui/view/surface/surface.health.random.test.ts:75` | Once ready again, no key stays down without a further press |

Longer runs were throwaway and are not committed. To write one again (PR #15 work): 1000 seeds
of 80 steps, then 160 steps weighted to typing, with readiness, contact, rate limits and
failures changing; check that no key is down at the end, no input leaves before a rate limit's
wait ends (a wait Orca does not name included), and every queued press, click or scroll arrives,
or a message shows within 6 s, or the computer stops or the lease moves within 6 s. That shows
a message was up, not that this loss put it there.

For a refactor, running old and new code over the same random sessions and comparing the
requests in order found no drift in PR #14.

## Traps

- To measure a moving mark at a known point, hold it through `document.getAnimations()` instead of
  sleeping (`plugin/test-fixture/checks/agent-pointer.check.mjs:27`).
- `test command | grep` returns grep's exit code. A failing test was committed that way. In
  zsh, read `${pipestatus[1]}`.
- `test-fixture/.build` is a copy made by `build.mjs` (`plugin/test-fixture/build.mjs:12`).
  Rebuild it before testing the built plugin, or the old code is what passes. Page checks and
  previews read the sources, not the copy.
- `fixture.act` with `stale_lease` makes the next `viewer.input` or `lease.handBack`, whichever
  comes first, answer that (`plugin/test-fixture/worker/viewer.ts:55`,
  `plugin/test-fixture/worker/spaces.ts:156`); `times` can cover both. A rate limit or a gone
  viewer set in the fixture is answered before `stale_lease`
  (`plugin/test-fixture/worker/viewer.ts:49-55`), so then the next `viewer.input` is not the one
  that answers it. The fixture cannot refuse a lease request with another error, such as
  `backend_failed`, and leave the rest working. A check that needs that replaces
  `window.orca.plugin.request` in the page
  (`plugin/test-fixture/checks/reason-in-view.check.mjs:19`).
- A page check's `document.hasFocus()` is true: `preview/page.mjs` turns focus emulation on
  (`plugin/test-fixture/preview/page.mjs:94`). Only a unit test can say otherwise.
- The stand-in answers `viewer.open` even while it says health is `blocked`, where pasokon answers
  `not_ready`. A restart test refuses it in its own `request`
  (`plugin/test-fixture/worker/surfaces.ts:67`, the two-view harness). Its `becomes` gives one
  computer any status through `fixture.act`'s `status`, so a test can hold it `busy`, which the
  stand-in's `space.run` does only for a remote one's `connect`
  (`plugin/test-fixture/worker/surfaces.ts:46`).
- A run has hung with node holding no socket to Chrome (31 Dec 2026, 2 Jan 2027), and on 3 Jan a
  batch of shots said `Chrome closed` as the Mac went to sleep: look at `pmset -g log` first. A call
  made after that fails at once (`plugin/test-fixture/preview/chrome.mjs:43`), and the 120 s limit
  ends any other wait. SIGINT to the runner closes its Chrome and profile.
- A check that clicks a spot has to assert what stands there (`elementFromPoint`): a line drawn
  above moves the buttons, and a second click on nothing passes for the wrong reason. Chrome's
  second click of a double-click is the `clickagain` step (`plugin/test-fixture/preview/act.mjs:88`).
- A box inside the frame can still scroll sideways inside itself: compare `scrollWidth` with
  `clientWidth`, as the Project menu needed (`plugin/test-fixture/checks/project-tab.check.mjs:84`).
- The test host gives every caller the panel id `test-panel`, so worker tests with two
  surfaces wrap it (`plugin/test-fixture/worker/rig.ts:19`).
