---
summary: Where the focus goes when something changes by itself: computer on show, menus, questions, closing lists, forms
paths: plugin/src/ui/view/elements/computer-change.ts, plugin/src/ui/view/elements/menu.ts, plugin/src/ui/view/elements/confirm.ts, plugin/src/ui/panel/**, plugin/src/ui/tab/**, plugin/src/ui/view/space/**, plugin/src/ui/view/screen/screen.ts, plugin/src/ui/view/approval/**
updated: 2a7b246
---

# Focus when something changes by itself

The rule for both pages: the focus never lands on a button that acts. It goes to a name or a
heading, where a key does nothing. The lease strip's own moves, and the answer to Take Control, are
in [input-and-takeover-ui](input-and-takeover-ui.md#what-must-stay-true). The pages are described in
[sidebar-and-tab](sidebar-and-tab.md).

## The computer on show changes

No focus stays on a control of the old one's. The same button, in the same place, now acts on the
new computer: a space there could take its control, hand it back or open a menu that erases it, and
what was typed next could reach it. A focus in the old one's part (in the full tab the toolbar,
strip and picture) goes to the new one's name, or stays on the strip's words while they are on show
(`plugin/src/ui/view/elements/computer-change.ts:11`).

- That function must listen before any part of the page, to note where the focus is before the
  strip or a menu redraws. It moves it once all have
  (`plugin/src/ui/view/elements/computer-change.ts:43`).
- A menu closed by the change does not focus its button
  (`plugin/src/ui/view/space/space-menu.ts:165`, `plugin/src/ui/tab/toolbar/toolbar.ts:39`).
- With no computer to show, the sidebar rests the focus as below and the full tab blurs
  (`plugin/src/ui/tab/tab.ts:31`).
- The list of computers, New computer, the logs and other parts are left alone.

## Menus and questions

- A menu item that goes from under the focus leaves it on the menu itself, not on its neighbour
  (`plugin/src/ui/view/elements/menu.ts:85`). A space or Enter does nothing there, a space does not
  scroll the page either (`plugin/src/ui/view/elements/menu.ts:99`), the arrows go to the first or
  last item and Escape closes. An item that only moves keeps the focus.
- A menu left with no items has no button. On the same computer, a focus on its button or its list
  goes to the computer's name (`plugin/src/ui/tab/toolbar/toolbar.ts:35-39`).
- A question withdrawn while it holds the focus places it where its asker says
  (`plugin/src/ui/view/elements/confirm.ts:73`): More's and the picture's on the name of the
  computer on show, No room's and Left over's on their own heading, a removed workspace's on the
  list's or the logs', also when its row stays and only the question goes
  (`plugin/src/ui/panel/computers/removed-questions.ts:94-95`). The person's Cancel, Escape or yes
  returns it to what asked, and one replaced by another question moves nothing.
- The shown computer withdraws More's question before it blurs what hides, so the question can
  still place the focus (`plugin/src/ui/panel/shown-space/shown-space.ts:54-55`).
- A No room button that would now do something else, as Stop… turning into Suspend, gives the focus
  to that list's heading (`plugin/src/ui/panel/no-room/room-row.ts:29-32`).
- A button over the picture that had the focus and goes, as Restart does once its computer is busy,
  gives it to the computer's name; one that stays, off or with another word, keeps it
  (`plugin/src/ui/view/screen/screen.ts:152`).

## The project

- A button of the [Project](project-setup.md) section that goes from under the focus, as Sync does
  when a job starts and Cancel when one ends, gives it to the `Project` heading
  (`plugin/src/ui/panel/project/project.ts:187`). A section that goes gives it to the shown
  computer's name (`plugin/src/ui/panel/project/project.ts:188`).
- Its question withdrawn by itself does the same in the sidebar
  (`plugin/src/ui/panel/project/project.ts:120`); the tab's goes to the computer's name, as More's
  does (`plugin/src/ui/tab/tab.ts:41`).
- After the person's own Allow the focus goes to Stop allowing, and after Stop allowing to the port's
  field, only if it was in that part (`plugin/src/ui/panel/project/port.ts:102-103`).

## The approval card

- It never takes the focus by itself. If the focus was in it when it goes or changes to another
  question, it goes to the next card's title, or where the page rests it: never to a button
  (`plugin/src/ui/view/approval/approval.ts:129`).
- So a person who controls the picture keeps typing into it while a card comes.
- Its buttons wait out a press that was meant for what stood there ([vault](vault.md#the-approval-card)).

## Where the sidebar rests it

The shown name if it is on show, else Setup's heading if on show, else the list of computers, the
logs or the credentials view (`plugin/src/ui/panel/panel.ts:59`). The name is hidden while there is no computer, and once
pasokon has been not ready for 3 s unless Setup keeps the name (see
[sidebar-and-tab](sidebar-and-tab.md#setup)). This serves a No room list that closes, Setup finishing
and another computer coming on show. Left over and the fixes row, as they go, give it to the list.

## Credentials

- Opening the view puts the focus on its heading, opening the form on Name, and Cancel or Escape on
  what opened the form. After a save or a delete the heading takes a focus that nothing has; one that
  went elsewhere meanwhile stays (`plugin/src/ui/panel/credentials/credentials.ts:92`).
- A row is kept by its credential's id, so a new list leaves the focus where it was; a row that goes
  gives it to the heading (`plugin/src/ui/panel/credentials/groups.ts`). The same after a delete.
- Close gives it back to the button, as for the logs. A view that closes by itself rests it below.
- After Revoke all, Keep or Delete of a removed workspace, the heading takes a focus that nothing
  has (`plugin/src/ui/panel/credentials/credentials.ts:93`).

## Lists and forms

- The No room list and the logs give the focus back to what opened them only when the person
  pressed Close, on the computer they were opened on. An opener in the refused New computer form
  counts on any, since the form belongs to none (`plugin/src/ui/panel/no-room/no-room.ts:197`).
- Otherwise, as when one closes by itself, the logs give it to the list's heading and No room rests
  it as above (`plugin/src/ui/panel/controls/focus.ts:28`): a key meant for the list would press
  whatever got the focus. Never to the picture, where what is typed next goes to the computer.
- A New computer form that closes, by Cancel or because a Create was answered, gives the focus back
  to its button. After 3 s of pasokon not ready that button is hidden, so Setup's heading takes it
  (`plugin/src/ui/panel/new-computer/new-computer.ts:87`).
