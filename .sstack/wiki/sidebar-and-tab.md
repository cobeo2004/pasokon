---
summary: Sidebar and full tab: which computer shows, no-room list, setup, .pasokon file, small tabs, external viewer
paths: plugin/src/ui/panel/**, plugin/src/ui/tab/**, plugin/src/ui/view/space/**
updated: c8621a8
---

# Sidebar and full tab

Both sit on one surface ([ui-architecture](ui-architecture.md)) and share the screen
([viewer-and-video](viewer-and-video.md)) and the lease strip
([input-and-takeover-ui](input-and-takeover-ui.md)).

## How they differ

| | Sidebar (`plugin/src/ui/panel/panel.ts:28`) | Full tab (`plugin/src/ui/tab/tab.ts:17`) |
|---|---|---|
| Computer shown | Chosen by rules below | The one its file names (`plugin/src/ui/tab/tab.ts:24`) |
| Picture, at most | 960 px, 12 fps | 1600 px, 15 fps (`plugin/src/protocol.ts:30`) |
| Actions | Open Full Tab; More with Logs and Delete | Toolbar: Clipboard, Send keys, More without Logs or Delete (`plugin/src/ui/tab/tab.ts:36`) |
| Not ready | Setup stands where the computer was | Says "Checking…", or to open the sidebar once health is `blocked` (`plugin/src/ui/view/screen/screen-model.ts:71`) |

`panel.ts` also connects the parts: a refusal in one opens the no-room list, a new computer
asks to be shown, and the logs stand where the list of computers does. Its live regions sit
outside everything that gets hidden, or their first words go unheard
(`plugin/src/ui/panel/panel.ts:105`).

## Which computer the sidebar shows

First match wins (`plugin/src/ui/core/state/store.ts:22`): the person's pick (until the focused
workspace changes), the shown computer while the person controls it, the focused workspace's,
one that asks for a person, one that runs.

A computer just made or re-attached is shown when a Snapshot holds it, for up to 10 s
(`plugin/src/ui/panel/shown-space/show-wish.ts:7`). Rules:

- A pick made after asking cancels it. Of several asked for, the newest wins
  (`plugin/src/ui/panel/shown-space/show-wish.ts:58`, commit 658aa16).
- While the person controls the shown one, the new one is only announced
  (`plugin/src/ui/panel/shown-space/show-wish.ts:32`). By itself the sidebar never moves off a
  computer the person holds (PR #12).
- Known limit (PR #15): a computer made while another is controlled, and ready after a newer one,
  is not announced.

## When the computer on show changes

In both pages, no focus stays on a control of the old one's. The same button, in the same place,
now acts on the new computer: a space there could take its control, hand it back or open a menu
that erases it, and what was typed next could reach it. A focus in the old one's part (in the
full tab the toolbar, strip and picture) goes to the new one's name, where a key does nothing, or
stays on the strip's words while they are on show
(`plugin/src/ui/view/elements/computer-change.ts:11`).

- That function must listen before any part of the page, to note where the focus is before the
  strip or a menu redraws. It moves it once all have
  (`plugin/src/ui/view/elements/computer-change.ts:43`).
- A menu closed by the change does not focus its button
  (`plugin/src/ui/view/space/space-menu.ts:149`, `plugin/src/ui/tab/toolbar/toolbar.ts:29`).
- With no computer to show, the sidebar goes to the logs or the list
  (`plugin/src/ui/panel/panel.ts:56`) and the full tab blurs (`plugin/src/ui/tab/tab.ts:32`).
- The list of computers, New computer, the logs and other parts are left alone.
- Known: with Suspend focused in More, a suspend from elsewhere puts Resume in its place, and a
  space resumes.
- Known: when lost contact cancels a Delete question, the focus returns to Delete…, and a space
  asks again once contact is back.

## No room

A start refused for `space_limit_reached` or `not_enough_memory`
(`plugin/src/ui/panel/no-room/no-room-model.ts:63`) opens one list, for the newest refusal.

- At the limit, a row offers Suspend where it can, since pausing frees a place. Short of memory,
  only Stop helps, and paused computers are listed too. A remote one never counts
  (`plugin/src/ui/panel/no-room/no-room-model.ts:98`).
- Try again asks for what brings it up as it is now: Start, Resume or Restart. Reset erases,
  so it stays Reset and asks again (`plugin/src/ui/panel/no-room/no-room-model.ts:31`).
- A New computer form refused for room gets the note "Then press Create again.", Docker's too
  (`plugin/src/ui/panel/no-room/no-room-model.ts:147`). A refused remote form also says "Enter the
  token again." (`plugin/src/ui/panel/new-computer/new-computer.ts:113`): the token is gone from the
  form, which never keeps it (`plugin/src/ui/panel/new-computer/new-computer.ts:95`).
- The list closes itself when what was refused no longer needs room
  (`plugin/src/ui/panel/no-room/no-room-model.ts:69`).
- A late failure never reopens a closed list. It only goes to the screen-reader live region
  (`plugin/src/ui/panel/no-room/no-room.ts:156`,
  `plugin/src/ui/panel/controls/announcer.ts:7`).
- A refusal does not take the focus while the person types. Typing in the New computer form
  that was refused does not count, since its answer is what they await
  (`plugin/src/ui/panel/no-room/no-room.ts:230`, commit 614aa5b).

A refusal of the start that comes with Take Control opens the list without taking focus: the
picture may have it, or the person may be typing elsewhere (`plugin/src/ui/panel/panel.ts:36`).

## When a list closes

The No room list and the logs give the focus back to what opened them only when the person pressed
Close, on the computer they were opened on. Otherwise, as when one closes by itself, it goes to a
heading (`plugin/src/ui/panel/controls/focus.ts:24`): a key meant for the list would press
whatever got the focus. Never to the picture, where what is typed next goes to the computer.

## Setup

While health is not `ok`, Setup replaces the shown computer. Its name and lease strip stay
above if the person has it or an agent asks for them, so it can still be handed back
(`plugin/src/ui/panel/shown-space/shown-space-model.ts:39`).

Once ready, a check that still fails gets one closed row at the foot, "1 thing needs fixing".
It never opens by itself, so a usable sidebar does not rearrange under the person, and it goes
once nothing is left to fix (`plugin/src/ui/panel/setup/fixes.ts:52`).

A Snapshot never closes an open New computer form, ready or not
(`plugin/src/ui/panel/new-computer/new-computer.ts:133`).

Create does nothing while pasokon is not ready (`plugin/src/ui/panel/new-computer/new-computer.ts:84`).
Known limit (PR #15): a computer asked for while it was ready, and answered after it stopped being
so, leaves the focus nowhere when the form closes
(`plugin/src/ui/panel/new-computer/new-computer.ts:109`).

## The `.pasokon` file

The full tab is Orca's custom editor for `.pasokon`. So far only the fixture registers it
(`plugin/test-fixture/manifest.json:26`): there is no real manifest. An editor is opened on a file in a
workspace, and Orca unloads its frame on a tab switch (Orca 1.4.327 plugin guide), so the
file is what tells a rebuilt tab which computer it was. The worker that writes it is not
built.

The content is `{"version":1,"spaceId":"app"}`, only ever read
(`plugin/src/ui/tab/space-file.ts:2`). A file from a cloned repo is safe because all it can do
is name a computer that already exists: the id must match a strict pattern
(`plugin/src/ui/tab/space-file.ts:6`), and opening it starts nothing and changes no control
(PR #9). At most it brings that computer's live picture to the tab.

## Small tabs

The lease strip and its note scroll while the strip's buttons stay in view
(`plugin/src/ui/tab/tab.css:12`), and the picture keeps a minimum height
(`plugin/src/ui/tab/tab.css:120`).

Known limit (PR #15): at 400x350 and smaller, a note reopened after a failed hand back is partly
cut off; at 400x300 a long reason shows only its first line.

## External viewer and clipboard

Orca refuses a link that is not opened straight from a press, so the address is asked for when
More opens and the item waits for it (`plugin/src/ui/view/space/space-menu.ts:129`). The link
works once. The external viewer is view only unless the person holds the lease, and hand back
cuts it off (`plugin/src/protocol.ts:256`), which the note box says if the UI opened one
(`plugin/src/ui/view/lease/lease-strip.ts:120`). The worker that does the cutting is not built.

The clipboard's text never enters the page: the UI asks the worker to move it and learns only
its size (`plugin/src/protocol.ts:259`). The items work only while the person has control with
a live picture (`plugin/src/ui/tab/menus/reason.ts:12`).
