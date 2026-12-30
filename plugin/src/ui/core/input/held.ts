// What is held down, what the Space may have down, and what is owed to it after a failed send: the
// releases that pay it, and their tries.

import type { InputEvent } from '../../../protocol.ts'
import { change, type Point, type Queued, type Release } from './queued.ts'

const RELEASE_AGAIN_MS = 1000
/** How often the releases are sent again after the first go fails. */
const RELEASE_TRIES = 5

export function createHeld({
  setTimer,
  add,
  pump
}: {
  setTimer: (run: () => void, ms: number) => () => void
  /** Puts an event in the queue, which hands it back to `track`. */
  add: (event: InputEvent) => void
  /** Sends what waits. */
  pump: () => void
}) {
  /** What is down once the queue has gone out, oldest first, with the event that lets each go. */
  const held = new Map<string, Release>()
  /** What the Space may have down: noted when a down is sent, forgotten when its up is accepted. */
  const onSpace = new Map<string, Release>()
  /** Releases owed since a send failed: of what the person has not pressed or released since. */
  const owed = new Set<string>()
  /** The events made to pay them. A failure that loses nothing else is not said again. */
  const payments = new WeakSet<InputEvent>()
  let tries = 0
  let cancelRelease: (() => void) | null = null
  /** True after a try has failed, until what is owed is sent again. */
  let lapsed = false
  let buttons = 0
  let pointer: Point = { x: 0, y: 0 }

  function hold(id: string, release: Release | null): void {
    const wasHeld = held.has(id)
    if (release && !wasHeld) held.set(id, release)
    if (!release && wasHeld) held.delete(id)
    if (id.startsWith('button:') && Boolean(release) !== wasHeld) buttons += release ? 1 : -1
  }

  /** Queues an up for `id`, marked when it pays a release that is owed. */
  function letGo(id: string, release: Release): void {
    const up = release(pointer)
    if (owed.has(id)) payments.add(up)
    add(up)
  }

  function stopWaiting(): void {
    cancelRelease?.()
    cancelRelease = null
  }

  /** Lets go of everything still owed, newest first. */
  function pay(): void {
    lapsed = false
    for (const [id, release] of [...onSpace].reverse()) if (owed.has(id)) letGo(id, release)
  }

  return {
    /** Takes note of an event that joins the queue. */
    track(event: InputEvent): void {
      if (event.kind !== 'key') pointer = { x: event.x, y: event.y }
      const changed = change(event)
      if (changed) hold(changed.id, changed.release)
    },
    /** True while a button is held: a move then keeps the shape of the path. */
    dragging: () => buttons > 0,
    /** The person pushes an event, which has not joined the queue yet. */
    pushed(event: InputEvent): void {
      // Pressed or released by the person again: that key or button is theirs, and no longer owed.
      const changed = change(event)
      if (changed) owed.delete(changed.id)
      if ((changed?.release || event.kind === 'scroll') && lapsed) {
        // A press or a scroll must not land while an old Shift or Control is still down there.
        stopWaiting()
        pay()
      }
    },
    /** Queues an up for everything held, newest first. */
    releaseAll(): void {
      stopWaiting() // what is owed is held too, so it goes out here
      lapsed = false
      for (const [id, release] of [...held].reverse()) letGo(id, release)
    },
    /** The lease or the viewer moved on: nothing is held, down or owed. */
    forget(): void {
      held.clear()
      onSpace.clear()
      owed.clear()
      stopWaiting()
      lapsed = false
      buttons = 0
    },
    /** Stops trying, and owes a release of all the Space may have down, with its tries afresh. */
    pause(): void {
      stopWaiting()
      lapsed = false
      tries = 0
      held.clear()
      buttons = 0
      for (const [id, release] of onSpace) {
        hold(id, release)
        owed.add(id)
      }
    },
    /** A batch is on its way, so the Space may have its downs. */
    sending(events: InputEvent[]): void {
      for (const event of events) {
        const changed = change(event)
        if (changed?.release) onSpace.set(changed.id, changed.release)
      }
    },
    /** A batch got through. */
    arrived(events: InputEvent[]): void {
      for (const event of events) {
        const changed = change(event)
        if (changed?.release) onSpace.set(changed.id, changed.release)
        else if (changed) {
          onSpace.delete(changed.id)
          owed.delete(changed.id)
        }
      }
      if (owed.size === 0) stopWaiting()
      else if (lapsed && !cancelRelease) {
        // Something got through, so the Space answers again: pay now, though the tries are spent.
        tries = 0
        pay()
      }
    },
    /** What waits is about to be dropped behind a failed batch. */
    dropping(waiting: readonly Queued[]): void {
      // What the person did behind the failed batch is dropped with it, so an up in there is owed too.
      for (const { event } of waiting) {
        const changed = change(event)
        if (changed?.release) owed.delete(changed.id)
        else if (changed && onSpace.has(changed.id)) owed.add(changed.id)
      }
    },
    /** After a failed batch, with the queue empty: pays at once, or again in a while. */
    recover(releasesFailed: boolean): void {
      held.clear()
      buttons = 0
      for (const [id, release] of onSpace) hold(id, release)
      stopWaiting()
      lapsed = releasesFailed
      if (!releasesFailed) {
        tries = 0
        for (const id of onSpace.keys()) owed.add(id)
        pay()
      } else if (tries < RELEASE_TRIES && owed.size > 0) {
        tries++
        cancelRelease = setTimer(() => {
          cancelRelease = null
          pay()
          pump()
        }, RELEASE_AGAIN_MS)
      }
    },
    /** True while a release is owed. */
    owes: () => owed.size > 0,
    /** True while the Space may have something down. */
    spaceHolds: () => onSpace.size > 0,
    /** True for an event made to pay a release. */
    paid: (event: InputEvent) => payments.has(event)
  }
}
