---
summary: Takeover and input: lease states, the request budget, held keys, lost typing, and rules that must hold
paths: plugin/src/ui/core/input/**, plugin/src/ui/core/pacing.ts, plugin/src/ui/core/pacing.test.ts, plugin/src/ui/view/lease/**, plugin/src/ui/view/surface/input.ts, plugin/src/ui/view/surface/control.ts, plugin/src/ui/view/surface/focus-kept.ts, plugin/src/ui/view/surface/page-key.ts, plugin/src/ui/view/screen/screen-input.ts, plugin/src/ui/core/agent/agent-model.ts, plugin/src/ui/view/screen/agent-pointer.css
updated: d7235ed
---

# Input and takeover

Both pages share this. [ui-architecture](ui-architecture.md) shows the path of a press;
[viewer-and-video](viewer-and-video.md) the picture it lands on.

## Lease states

| Owner | Take Control | Hand Back |
|---|---|---|
| `agent` | while the computer runs | no |
| `agent_requested_human` | yes | yes, without ever taking control |
| `human` | no | yes, with a note for the agent |

The strip is hidden when an agent owns a computer that is not running
(`plugin/src/ui/view/lease/lease-model.ts:35`). New input is taken only while the person holds the
lease, the viewer is live (a picture is painted; a press before that is dropped, never sent later),
health is `ok`, contact is up, the computer runs and no hand back is under way
(`plugin/src/ui/view/surface/input.ts:112`). A hand back refuses new input, but what was already
queued is still sent first, for up to 2 s (`plugin/src/ui/view/surface/control.ts:82`).

- The UI lays no lease change over the Snapshot until the worker answers (`plugin/src/ui/view/surface/control.ts:60`).
  `lease.take` answers once the backend holds the lease (`plugin/src/protocol.ts:320`), so the UI claims no control that
  has not been given.
- The click that takes control is not sent to the computer
  (`plugin/src/ui/view/screen/screen-input.ts:69`, PR #5): it was made on a picture the person
  did not control yet. Enter on the canvas takes control the same way.
- The strip and the line about lost typing never show `stale_lease`: the next Snapshot says who has control
  (`plugin/src/ui/view/surface/control.ts:44`). The Clipboard menu does show it, as "Control of this computer has
  changed." (`plugin/src/ui/tab/menus/clipboard-model.ts:37`, `plugin/src/ui/core/result.ts:20`).
- What the agent does is drawn over the picture ([actions](viewer-and-video.md#the-agents-actions)).
  It takes no click, focus or key (`plugin/src/ui/view/screen/agent-pointer.css:9`) and goes at the
  press of Take Control, before the answer (`plugin/src/ui/core/agent/agent-model.ts:70`).

## Who may act as the person

Only our own pages. What takes or gives back control, opens a viewer, reaches the clipboard, adds a computer, reads its console or a project's output, runs it or its project, or touches a saved credential carries the page key ([the page's side](ui-architecture.md#a-request-only-a-person-may-make), [the worker's](orca-worker.md#who-may-act-as-the-person)), so a shell using `orca plugin dev request` is refused. A person can always take control and hand back: where Orca cannot encrypt, those go without a key. It does not stop a program that may write to the plugin's folder (it can change a development plugin), one that makes the secret store fail (that opens the soft requests), or one that speaks to Orca's runtime directly (it can open a panel session and read the key).

## The request budget

Orca refuses `plugin.request` after about 120 calls in 10 s (measured on Orca 1.4.327, 30 Dec
2026), and heartbeats need their share. The token bucket holds 20 and refills 8 a second, so
input takes at most 100 in any 10 s (`plugin/src/ui/core/pacing.ts:4`). A batch of only moves
waits for 10 tokens and 125 ms, so movement never starves a click
(`plugin/src/ui/core/input/input-queue.ts:67`).

One `viewer.input` is in flight at a time and events gather behind it:

- Merged: consecutive moves outside a drag, and consecutive scrolls with the same modifiers
  (`plugin/src/ui/core/input/queued.ts:41`).
- Never merged or reordered, and never dropped to save budget: button and key events.
- A batch keeps at most 8 drag points (`plugin/src/ui/core/input/queued.ts:16`).

After `rate_limited`, no input is sent until the named wait ends, and neither pausing nor clearing the queue ends it
(`plugin/src/ui/core/input/input-queue.ts:32`, PR #15). The refused batch goes again as it was. A queue paused meanwhile
counts it as lost instead, and one cleared, as the lease or viewer moves on, drops it.

## Held keys and buttons

The queue tracks what the computer may have down: noted when a down is sent, forgotten when
its up is accepted (`plugin/src/ui/core/input/held.ts:25`).

| What happens | Who releases |
|---|---|
| A send fails | The UI owes releases and sends them at once; if those fail too, each second, up to 5 more times (`plugin/src/ui/core/input/held.ts:9`). After that, with the next send that gets through, the next press or scroll, blur or hand back |
| The lease or viewer moves on | The backend; the UI drops its queue and owes nothing (`plugin/src/ui/view/surface/input.ts:146`) |
| Contact is lost or the computer stops, same lease and viewer | The UI, when it can send again (`plugin/src/ui/view/surface/input.ts:154`) |
| The canvas loses focus | The UI (`plugin/src/ui/view/screen/screen-input.ts:114`) |

Keys from a Mac (`plugin/src/ui/core/input/keys.ts:33`):

- On a guest that is not macOS, left Command is Control. Right Command alone stays Super.
- macOS sends no keyup for a key pressed while Command is down, so such a press goes as a
  whole tap. Shift and the other modifiers pressed then are held
  (`plugin/src/ui/core/input/keys.ts:88`).
- Caps Lock gives a keydown going on and a keyup going off, so each is a tap
  (`plugin/src/ui/core/input/keys.ts:71`).
- Control+Option alone, let go, leaves the picture for Orca's own keys
  (`plugin/src/ui/core/input/keys.ts:112`).
- Command+V pastes the computer's own clipboard, and the UI says so once per page
  (`plugin/src/ui/view/screen/screen.ts:225`).
- Chords that this computer or Orca would take come from the Send keys menu in the full tab
  (`plugin/src/ui/core/input/send-keys.ts:32`).

## Lost typing

A batch that fails is said, unless it answers `stale_lease`, the UI moved to another lease or
viewer while it was away, or nothing was at stake but releases still owed and movement made while
they waited (`plugin/src/ui/core/input/input-queue.ts:132`). One left behind by a pause is said
only if it held a press or a scroll, and not if it answers `stale_lease` or `viewer_gone`
(`plugin/src/ui/core/input/input-queue.ts:113`).

Input dropped while it still waits is said, if it held a key press, click or scroll, when contact is lost, when pasokon
stops being ready, and when a hand back that dropped it fails for another reason than `stale_lease`
(`plugin/src/ui/view/surface/control.ts:90`). A computer that stops, or a lease or viewer that moves on, drops it
silently (`plugin/src/ui/view/surface/input.ts:138-159`).

The message stays at least 3 s (`plugin/src/ui/view/surface/input.ts:12`, commit ce33123), since typing on would
otherwise remove it unread. It goes once a later press or scroll has got through (any input, if only movement was lost),
but not before the 3 s are up: one that gets through within them counts, with no further press
(`plugin/src/ui/view/surface/input.ts:99`). A batch that left before typing was dropped does not count
(`plugin/src/ui/view/surface/input.ts:93`). A new lease removes the message at once.

## What must stay true

- **A press acts only on what it began on.** A Snapshot can swap what a button stands for while it is held down
  (`plugin/src/ui/view/elements/press.ts:1`, PR #6). Hand Back is keyed by computer and epoch
  (`plugin/src/ui/view/lease/lease-strip.ts:153`); the canvas click by computer
  (`plugin/src/ui/view/screen/screen-input.ts:64`).
- **While health is not `ok`, only releases go.** Anything but `ok` stops the person's input
  (`plugin/src/protocol.ts:218`), yet a key left down on the computer would outlive the fault, so what is held is still
  let go at once, however the page is drawn (`plugin/src/ui/view/surface/input.ts:161`, PR #9).
- **Hand Back stays usable.** A person must not be stuck holding a computer the agents wait for. It works while pasokon
  is not ready, and goes even when the queue will not drain in 2 s (`plugin/src/ui/view/surface/control.ts:82`, PR #9).
  It is disabled only while contact is lost or a take or hand back is in flight
  (`plugin/src/ui/view/lease/lease-model.ts:39`).
- **A repeated Enter or Space never presses a button.** A held key clicks whatever has the
  focus by then, such as a menu's first item or the neighbour of a removed button
  (`plugin/src/ui/view/elements/held-keys.ts:10`, PR #6, commit bb3c531 for Space). On the
  canvas and in the note, the Enter that brought the person there is ignored too
  (`plugin/src/ui/view/lease/lease-strip.ts:172`).
- **The aim is that nothing takes the focus from someone typing.** Keys meant for one place
  would land in another (PR #12). The lease strip scrolls a failure into view only when focus is
  already in it (`plugin/src/ui/view/lease/lease-strip.ts:81`, PR #15).
  - The answer to Take Control gives the picture the focus only while the document has it, and
    only if the focus is where it was at the press, is on the picture already, or is on the body
    with nothing else focused since and the press not from the picture
    (`plugin/src/ui/view/surface/focus-kept.ts:19-25`). The last is the button hidden by a
    Snapshot that came first. `focusin` tells that from a field visited and left, and someone who
    left the picture with Control+Option stays out. Otherwise they have control and a click on the
    picture gives it the keys. A text field never counts as where it was: a screen reader presses
    the button without leaving it. Without the document's focus they are taken to be typing
    elsewhere in Orca, which `focus()` in a frame would interrupt
    (`plugin/src/ui/view/surface/focus-kept.ts:17`); that is not yet tried in Orca.
  - A hand-back note that closes while it holds the focus, other than by Cancel, sends it to the
    strip's words, where a space presses nothing
    (`plugin/src/ui/view/lease/lease-strip.ts:130`). Never to Take Control, after the person's own
    hand back too: they may still be typing after Command+Enter, and a space there would take the
    computer back and send it the rest. Cancel leads to Hand Back, as that is their own press
    (`plugin/src/ui/view/lease/lease-strip.ts:166`). With the strip hidden, nothing moves.
  - Other moves a Snapshot makes (menus, questions, headings, the strip's words) do not check
    `hasFocus()`. None sends keys to a computer. Whether they take the keyboard from Orca has
    to be tried inside Orca.

  Menus, questions, closing lists and a change of the computer on show: [focus](focus.md).
