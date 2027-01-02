---
summary: Sidebar and full tab: shown computer, approval card, no-room list, setup, .pasokon, small tabs, external viewer
paths: plugin/src/ui/panel/**, plugin/src/ui/tab/**, plugin/src/ui/view/space/**, plugin/src/ui/view/approval/**
updated: 9f2a2fc
---

# Sidebar and full tab

Both sit on one surface ([ui-architecture](ui-architecture.md)) and share the screen
([viewer-and-video](viewer-and-video.md)) and the lease strip
([input-and-takeover-ui](input-and-takeover-ui.md)). Where the focus goes when something changes by
itself is in [focus](focus.md).

## How they differ

| | Sidebar (`plugin/src/ui/panel/panel.ts:34`) | Full tab (`plugin/src/ui/tab/tab.ts:21`) |
|---|---|---|
| Computer shown | Chosen by rules below | The one its file names (`plugin/src/ui/tab/tab.ts:28`) |
| Picture, at most | 960 px, 12 fps | 1600 px, 15 fps (`plugin/src/protocol.ts:40`) |
| Actions | Open Full Tab; More with Logs and Delete (remote: Remove… only); [Project](project-setup.md), with the port; [Credentials](vault.md) | Toolbar: Project, Clipboard, Send keys, More without Logs or Delete (`plugin/src/ui/tab/tab.ts:44`); a remote one has no More |
| [Approval card](vault.md#the-approval-card) | Above everything, for any computer; Show for one not on show (`plugin/src/ui/panel/panel.ts:144`) | Over the top of the picture, moving nothing; inert behind a question (`plugin/src/ui/tab/tab.ts:87`) |
| Not ready | After 3 s, Setup stands where the computer was | Says "Checking…"; after 3 s, to open the sidebar once health is `blocked` (`plugin/src/ui/view/screen/screen-model.ts:73`) |

`panel.ts` also connects the parts: a refusal in one opens the no-room list, a new computer
asks to be shown, and the logs, a project's output or [Credentials](vault.md) stand where the list does. Its live regions sit
outside everything that gets hidden, or their first words go unheard
(`plugin/src/ui/panel/panel.ts:143`). The tab says the card in one of its own (`plugin/src/ui/tab/tab.ts:69`).

## Remote computers

One reached by address ([remote-computers](remote-computers.md)) is only running, busy or failed.
More drops Logs, Restart and Stop, which the service refuses for it, and what `can` says no to, so
only Remove… is left (`plugin/src/ui/view/space/more-model.ts:48`). A failed one offers just Connect
again (`plugin/src/ui/view/screen/screen-model.ts:83`), and one starting reads Connecting…
(`plugin/src/ui/view/words.ts:74`). The form says it takes Linux computers only and, while it waits,
that this can take up to a minute (`plugin/src/ui/panel/new-computer/new-computer.ts:160`).

## Which computer the sidebar shows

First match wins (`plugin/src/ui/core/state/selection.ts:19`): the person's pick (until the focused
workspace changes), the shown computer while the person controls it, the focused workspace's, the
one on show already while the focused workspace stays the same, one that asks for a person, one
that runs. So a computer that pauses or stops stays on show: the sidebar leaves it only when it is
deleted, the person picks another or changes workspace, or the focused workspace gets its own.

A computer just made or re-attached is shown when a Snapshot holds it, for up to 10 s
(`plugin/src/ui/panel/shown-space/show-wish.ts:8`). Rules:

- A pick made after asking cancels it. Of several asked for, the newest wins
  (`plugin/src/ui/panel/shown-space/show-wish.ts:72`, commit 658aa16).
- While the person controls the shown one, the new one is only announced, and so is one asked for
  earlier and ready later, which is never shown (`plugin/src/ui/panel/shown-space/show-wish.ts:44`).
  By itself the sidebar never moves off a computer the person holds (PR #12).
- Several ready at once are one message, the wanted one last
  (`plugin/src/ui/panel/shown-space/show-wish.ts:36-50`).

## No room

A start refused for `space_limit_reached` or `not_enough_memory`
(`plugin/src/ui/panel/no-room/no-room-model.ts:70`) opens one list, for the newest refusal.

- A row's button acts at once for Suspend and asks first for Stop
  (`plugin/src/ui/panel/no-room/row-actions.ts:63`).
- At the limit, a row offers Suspend where it can, since pausing frees a place. Short of memory,
  only Stop helps, and paused computers are listed too. A remote one never counts
  (`plugin/src/ui/panel/no-room/no-room-model.ts:105`).
- Try again asks for what brings it up as it is now: Start, Resume or Restart, for a remote one only
  Connect again. Reset stays Reset and asks again (`plugin/src/ui/panel/no-room/no-room-model.ts:32`).
- A New computer form refused for room gets the note "Then press Create again.", Docker's too
  (`plugin/src/ui/panel/no-room/no-room-model.ts:155`). A refused remote form, if still remote with no
  token typed since, says "Enter the token again." (`plugin/src/ui/panel/new-computer/new-computer.ts:132`):
  the form never keeps it (`plugin/src/ui/panel/new-computer/new-computer.ts:111`).
- The list closes itself when what was refused no longer needs room
  (`plugin/src/ui/panel/no-room/no-room-model.ts:76`).
- A late failure never reopens a closed list. It only goes to the screen-reader live region
  (`plugin/src/ui/panel/no-room/no-room.ts:127`,
  `plugin/src/ui/panel/controls/announcer.ts:7`).
- A refusal does not take the focus while the person types. Typing in the New computer form
  that was refused does not count, since its answer is what they await
  (`plugin/src/ui/panel/no-room/no-room.ts:203`, commit 614aa5b).

A refusal of the start that comes with Take Control opens the list without taking focus: the
picture may have it, or the person may be typing elsewhere (`plugin/src/ui/panel/panel.ts:40`).

## Setup

Once health has been away from `ok` for 3 s, Setup replaces the shown computer
(`plugin/src/ui/view/surface/settling.ts:7`). Its name and lease strip stay above if the person has
it or an agent asks for them, so it can still be handed back
(`plugin/src/ui/panel/shown-space/shown-space-model.ts:40`).

A restart of the service takes health through `blocked` and `checking` back to `ok` within about
2.5 s, so for those 3 s only the drawing holds back. The picture dims and says "Checking…"
(`plugin/src/ui/view/screen/screen.ts:191`) and the name stays. Setup stays away, and an open list
of fixes keeps its rows and words with every button off: both are drawn from the Snapshot last
seen while not settling, with contact taken as lost (`plugin/src/ui/panel/setup/setup.ts:69-72`,
`plugin/src/ui/panel/setup/fixes.ts:44`). So a button pressed in the list, such as "Restart
service", cannot send twice. New computer stays, and so does Start one, disabled
(`plugin/src/ui/panel/new-computer/start-one-model.ts:34-35`). Control does not wait: input stops
at once. A page that has never been `ok` gets Setup at once.

Once ready, a check that still fails gets one closed row at the foot, "1 thing needs fixing".
It never opens by itself, so a usable sidebar does not rearrange under the person, and it goes
once nothing is left to fix (`plugin/src/ui/panel/setup/fixes.ts:54`).

A Snapshot never closes an open New computer form, ready or not
(`plugin/src/ui/panel/new-computer/new-computer.ts:152`). Create does nothing while pasokon is not ready (`plugin/src/ui/panel/new-computer/new-computer.ts:100`).
A computer asked for while it was ready is still made if the answer comes after; where the focus
goes as that form closes is in [focus](focus.md#lists-and-forms).

## The `.pasokon` file

The full tab is Orca's custom editor for `.pasokon`. The real manifest registers it
(`plugin/orca-plugin.json:1`). An editor is opened on a file in a workspace, and Orca unloads its
frame on a tab switch (Orca 1.4.327 plugin guide), so the file is what tells a rebuilt tab which
computer it was. The worker writes it in `tab.open` (`plugin/src/worker/requests/tab.ts:1`) after
checking with `lstat` that the folder and both files are real and not symlinks, and without
rewriting equal content.

The content is `{"version":1,"spaceId":"app"}`, only ever read
(`plugin/src/ui/tab/space-file.ts:2`). A file from a cloned repo is safe because all it can do
is name a computer that already exists: the id must match a strict pattern
(`plugin/src/ui/tab/space-file.ts:7`), and opening it starts nothing and changes no control
(PR #9). At most it brings that computer's live picture to the tab.

## Small tabs

The lease strip and its note scroll while the strip's buttons stay in view
(`plugin/src/ui/tab/tab.css:12`), and the picture keeps a minimum height
(`plugin/src/ui/tab/tab.css:120`).
A note that opens is scrolled into view once the lines above it are drawn
(`plugin/src/ui/view/lease/lease-strip.ts:163`). Known limit (PR #15): at 400x300 and smaller, a
note reopened after a failed hand back is still partly cut off, and a long reason shows only its
first line.

## External viewer and clipboard

Orca refuses a link that is not opened straight from a press, so the address is asked for when
More opens and the item waits for it (`plugin/src/ui/view/space/space-menu.ts:144`). The link
works once. The external viewer is view only unless the person holds the lease, and hand back
cuts it off (`plugin/src/protocol.ts:332`), which the note box says if the UI opened one
(`plugin/src/ui/view/lease/lease-strip.ts:120`). The worker's `external.prepare` asks the daemon for
the one-time address; the daemon serves the page through `/x` ([external-viewer](external-viewer.md)).

The clipboard's text never enters the page: the UI asks the worker to move it and learns only
its size (`plugin/src/protocol.ts:335`). The items work only while the person has control with
a live picture (`plugin/src/ui/tab/menus/reason.ts:21`). A send that worked also says that the text
stays on that computer's clipboard after hand back (`plugin/src/ui/tab/menus/clipboard-model.ts:15`).
