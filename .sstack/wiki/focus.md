---
summary: Where the focus goes when something changes by itself: computer on show, menus, questions, closing lists, forms
paths: plugin/src/ui/view/elements/computer-change.ts, plugin/src/ui/view/elements/menu.ts, plugin/src/ui/view/elements/confirm.ts, plugin/src/ui/panel/**, plugin/src/ui/tab/**, plugin/src/ui/view/space/**, plugin/src/ui/view/screen/screen.ts
updated: cafa06c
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
  (`plugin/src/ui/view/space/space-menu.ts:160`, `plugin/src/ui/tab/toolbar/toolbar.ts:29`).
- With no computer to show, the sidebar rests the focus as below and the full tab blurs
  (`plugin/src/ui/tab/tab.ts:32`).
- The list of computers, New computer, the logs and other parts are left alone.

## Menus and questions

- A menu item that goes from under the focus leaves it on the menu itself, not on its neighbour
  (`plugin/src/ui/view/elements/menu.ts:85`). A space or Enter does nothing there, the arrows go to
  the first or last item and Escape closes. An item that only moves keeps the focus.
- A menu that closes because it has no items, on the same computer, leaves it on the computer's
  name (`plugin/src/ui/tab/toolbar/toolbar.ts:29`).
- A question withdrawn while it holds the focus places it where its asker says
  (`plugin/src/ui/view/elements/confirm.ts:73`): More's and the picture's on the name of the
  computer on show, No room's and Left over's on their own heading, a removed workspace's on the
  list's or the logs'. The person's Cancel, Escape or yes returns it to what asked, and one replaced
  by another question moves nothing.

## Where the sidebar rests it

The shown name if it is on show, else Setup's heading if on show, else the list of computers or the
logs (`plugin/src/ui/panel/panel.ts:56`). The name is hidden while there is no computer, and while
pasokon is not ready unless Setup keeps the name (see
[sidebar-and-tab](sidebar-and-tab.md#setup)). This serves a No room list that closes, Setup finishing
and another computer coming on show. Left over and the fixes row, as they go, give it to the list.

## Lists and forms

- The No room list and the logs give the focus back to what opened them only when the person
  pressed Close, on the computer they were opened on. An opener in the refused New computer form
  counts on any, since the form belongs to none (`plugin/src/ui/panel/no-room/no-room.ts:233`).
- Otherwise, as when one closes by itself, the logs give it to the list's heading and No room rests
  it as above (`plugin/src/ui/panel/controls/focus.ts:28`): a key meant for the list would press
  whatever got the focus. Never to the picture, where what is typed next goes to the computer.
- A New computer form that closes while pasokon is not ready, by Cancel or because a Create was
  answered, sends it to Setup's heading, as its button is hidden then
  (`plugin/src/ui/panel/new-computer/new-computer.ts:75`).
