---
summary: Project section and menu: what shows when, which workspace, the question, the port, why a button is off
paths: plugin/src/ui/view/project/**, plugin/src/ui/panel/project/**, plugin/src/ui/view/elements/new-buttons.ts, plugin/src/ui/tab/menus/project.ts, plugin/test-fixture/worker/project.ts, plugin/test-fixture/project-scenarios.ts
updated: c9b7dfc
---

# Project: sync, setup, server and port

A computer can hold a copy of a workspace in `/workspace`, run that project's setup and server, and
open one port on this Mac. This page is the page side. What a sync copies is in
[project-sync](project-sync.md). A computer with `project: null` shows none of this
(`plugin/src/ui/view/project/project-model.ts:109`), so it stays away until the service sends one.

Both surfaces use one model (`plugin/src/ui/view/project/project-model.ts:106`), one set of requests
each (`plugin/src/ui/view/project/project-requests.ts:66`) and one rule for what to say
(`plugin/src/ui/view/project/project-news.ts:21`). See [ui-architecture](ui-architecture.md) and
[sidebar-and-tab](sidebar-and-tab.md).

## What shows when

The sidebar section is under the shown computer only while it runs
(`plugin/src/ui/panel/project/project.ts:171`, `plugin/src/ui/panel/panel.ts:120`). The tab's menu
stays for any status, every item off.

Line 1 is what was copied, line 2 the job or else the server
(`plugin/src/ui/view/project/project-words.ts:62`). The buttons
(`plugin/src/ui/view/project/project-model.ts:137-147`):

| State | Buttons |
|---|---|
| A job runs | Cancel only |
| No job | Sync; Run setup if the manifest is ok and there is a workspace for it; Stop server while one runs, whatever the manifest says; else Start server if it has `start` and the project is `ready` |

A failure shows its message, five details at most and how many are left, Show output if it has
any, and Dismiss. Show output opens the logs view on the output, in the sidebar only
(`plugin/src/ui/panel/panel.ts:80`); the tab's Dismiss item points there.

A mistake in `.pasokon.json` shows where a failure would, if none stands. The tab keeps Run setup in
the menu, off, with that reason, and no details
(`plugin/src/ui/view/project/project-model.ts:169`).

## Which workspace

Sync copies the computer's own workspace, else the focused local one. Run setup runs the
computer's own, else the one last synced (`plugin/src/ui/view/project/project-model.ts:98`). A press
that began while a button showed another computer, workspace, port, job or failure does nothing: the
sidebar by the press's target (`plugin/src/ui/panel/project/project.ts:52`,
`plugin/src/ui/panel/project/port.ts:31-33`), the tab by the item's id
(`plugin/src/ui/tab/menus/project.ts:82`).

## The question

Syncing another workspace than the one last synced asks first
(`plugin/src/ui/view/project/project-words.ts:33`). In the sidebar it stands where the buttons do.
In the tab it lies over the picture in the layer More's uses, one at a time, the picture inert
(`plugin/src/ui/tab/tab.ts:78-92`). A Snapshot that changes what it asks about withdraws it
(`plugin/src/ui/panel/project/project.ts:185`, `plugin/src/ui/tab/menus/project.ts:124`).

A computer with no workspace of its own and nothing synced also says that its agents may then sync
that workspace by themselves (`plugin/src/ui/view/project/project-model.ts:154`).

## Why a button is off

The first that holds (`plugin/src/ui/view/project/project-model.ts:114-122`): `Lost contact`,
`pasokon isn't ready`, `Start this computer first`, `Hand back first` (Sync, Run setup and Start
server only: Stop server, Cancel and Dismiss stay on), and for Sync alone
`Open a workspace on this Mac first`. While health is only settling, buttons are off with no reason.

A computer has one request on its way at a time (`plugin/src/ui/view/project/project-requests.ts:28-64`).
It ends at a refusal, at the first Snapshot after the ok answer, or 2 s after that answer. So where
the Snapshot beats the answer, buttons stay off up to 2 s. The sidebar's pressed button reads
`Syncing…` and the like. The tab's items keep their words and each says `Working…`
(`plugin/src/ui/tab/menus/project.ts:108-109`).

Take Control cancels a job, but the last short step of a copy finishes. So no sentence says that
nothing changed.

## A new button waits 500 ms

In the sidebar section, a button that was not there before takes no press that begins in its first
500 ms (`plugin/src/ui/panel/project/project.ts:19`; the guard is shared with the approval card,
`plugin/src/ui/view/elements/new-buttons.ts:33`). Sync and Cancel take each other's place, so
the second click of a double-click would undo the first. `detail` was not relied on: it may start at
1 again when another button stands under the pointer. It is not shown as off and nothing is said. On
another computer every button is new.

## What is said

Only a change seen while the computer was on show (`plugin/src/ui/view/project/project-news.ts:38`):
a new failure, and what a finished job got to (`Setup finished`, the server line or the synced
line). A job this page cancelled, and the Cancel accepted, says nothing; until the answer says which,
it is held back. A refusal is shown, under the buttons or the port, and said unless what was held is
said instead. The sidebar uses its live region, the tab its message line.

## The port

Sidebar only, and only for a Docker computer (`plugin/src/ui/panel/project/port-model.ts:46`). Off: a
field, Allow and what allowing would do. On: the line and Stop allowing. A port is 1024 to 49151
(`plugin/src/ui/panel/project/port-model.ts:13`). The field starts from the manifest's `preview.port`,
and what is typed stays until another computer comes on show
(`plugin/src/ui/panel/project/port.ts:90-94`). Both buttons stay on while the person has control.
Where the focus goes is in [focus](focus.md#the-project).

## Traps

- Names, details, output, the address and a failure's message come from the project. They go in as
  text, never markup or a link, and never into a log (`plugin/src/ui/privacy.test.ts`).
- `project.run`, `project.output` and `project.port` carry the [page key](ui-architecture.md#a-request-only-a-person-may-make), which
  `surface.request` adds (`plugin/src/ui/view/surface/page-key.ts:51`). Where Orca cannot encrypt, `project.run` and
  `project.port` answer `not_supported` and the pages show that sentence, while `project.output` goes on like `space.logs`.

## Trying it

The stand-in answers the three requests (`plugin/test-fixture/worker/project.ts`): a job runs to its
end in 50 ms steps, Take Control cancels it, and stop, restart and delete turn the port off.
`fixture.act` with `{do: 'job', stepMs, trouble}` slows or fails the next one, `{do: 'project',
spaceId, project}` sets a whole project. Scenarios are in `plugin/test-fixture/project-scenarios.ts`
(see [plugin-testing](plugin-testing.md)).
