// What goes to the Space: the queue and the keys, what a change of lease, viewer or contact does to
// them, and what is said when input is lost (ui-plan section 5).

import type { InputEvent, Space } from '../../../protocol.ts'
import { createInputQueue } from '../../core/input/input-queue.ts'
import { createKeys, type KeyPress } from '../../core/input/keys.ts'
import { errorText, fail } from '../../core/result.ts'
import type { createStore, Request } from '../../core/state/store.ts'
import type { createViewerClient } from '../../core/viewer/viewer-client.ts'

/** A message about lost input stays this long, though what is typed next gets there. */
const SAID_MS = 3000

export function createInput({
  request,
  now,
  setTimer,
  store,
  client,
  shownSpace,
  handing,
  bind,
  changed
}: {
  request: Request
  now: () => number
  setTimer: (run: () => void, ms: number) => () => void
  store: Pick<ReturnType<typeof createStore>, 'snapshot' | 'lost'>
  client: Pick<ReturnType<typeof createViewerClient>, 'viewerId' | 'state'>
  shownSpace: () => Space | null
  /** True from the press of Hand Back until it is answered. */
  handing: () => boolean
  /** The surface's `bind`, which ends in the one here. */
  bind: () => void
  changed: () => void
}) {
  let inputError: string | null = null
  /** When `inputError` was last set. */
  let saidAt = 0
  /** Stops the wait to take away a message that what got through since has made good. */
  let cancelUnsay: (() => void) | null = null
  /** True while pointer movement is all that `inputError` is about. */
  let onlyMovesLost = false
  /** How often typing has been dropped here: what left before a drop cannot answer for it. */
  let drops = 0
  let boundInput = ''
  /** True while what is held is owed to the Space, until it can be sent. */
  let paused = false
  let wasReady = false
  let keys = createKeys('linux')

  /** False while pasokon is not ready: what is held may still be let go, and nothing new may go. */
  const ready = () => store.snapshot?.health.state === 'ok'

  /** False while contact is lost or the Space is not running: nothing may be sent to it. */
  const reachable = () => !store.lost && shownSpace()?.status.kind === 'running'

  /** A loss: its message is up from now, and nothing that got through before it takes it away. */
  function say(message: string, movesOnly: boolean): void {
    // A loss already made good does not add to this one, though its message is still up.
    onlyMovesLost = movesOnly && (inputError === null || cancelUnsay !== null || onlyMovesLost)
    cancelUnsay?.()
    cancelUnsay = null
    inputError = message
    saidAt = now()
  }

  function unsay(): void {
    cancelUnsay?.()
    cancelUnsay = null
    inputError = null
  }

  /** What was typed and never got there is said, as any other lost input is. */
  function sayLost(): void {
    say(errorText('backend_failed'), false)
    drops++
  }

  const queue = createInputQueue({
    now,
    setTimer,
    send: async (events) => {
      const viewerId = client.viewerId
      const lease = shownSpace()?.lease
      // `bind` empties the queue when either moves, so these are what the events were made under.
      if (!viewerId || lease?.owner !== 'human') return fail('stale_lease', errorText('stale_lease'))
      const before = drops
      const result = await request('viewer.input', { viewerId, epoch: lease.epoch, events })
      // Lost movement is made good by any input. After more than that, a move, or a release getting
      // through that we may have owed, says nothing of what was lost.
      const news = () => events.some((e) => e.kind !== 'move' && (!('down' in e) || e.down))
      if (result.ok && before === drops && inputError !== null && (onlyMovesLost || news())) {
        const takeAway = () => {
          unsay()
          changed()
        }
        // Gone at once it would not be read. Only the message waits: input goes on as ever.
        const left = saidAt + SAID_MS - now()
        if (left <= 0) takeAway()
        else cancelUnsay ??= setTimer(takeAway, left)
      }
      return result
    },
    onError: (failure, movesOnly) => {
      say(failure.message, movesOnly)
      changed()
    }
  })

  const controlling = () =>
    ready() && reachable() && !handing() && client.state.kind === 'live' && shownSpace()?.lease.owner === 'human'

  /** True when input may be sent now. Always asked before anything joins the queue. */
  function open(): boolean {
    bind()
    return controlling()
  }

  return {
    get error() {
      return inputError
    },
    ready,
    reachable,
    controlling,
    sayLost,
    /** A new lease: its guest's keys, and nothing said of what was lost under another. */
    leaseMoved(guest: Space['guest']): void {
      keys = createKeys(guest)
      unsay()
    },
    /**
     * Input belongs to one lease and one viewer. When either moves on, what waits and what is held go:
     * the backend has released it, and none of it may arrive under a later epoch. While the same lease
     * and viewer cannot be reached the Space still holds what it held, so its release is owed.
     */
    rebind(lease: string): void {
      const input = `${lease}:${client.viewerId}`
      const cut = !reachable()
      const turned = wasReady !== ready()
      wasReady = ready()
      if (input !== boundInput) {
        boundInput = input
        paused = cut
        queue.clear()
        keys.reset()
      } else if (cut !== paused) {
        paused = cut
        keys.reset()
        if (cut) {
          // A computer that stopped or paused is there to be seen. Lost contact is not.
          if (queue.pause() && store.lost) sayLost()
        } else if (!handing()) queue.releaseAll()
      } else if (turned && !cut) {
        // What waits may not go once pasokon is not ready, though a hand back is draining it. Coming
        // back it gives the releases their tries afresh: the first one sent then may fail too.
        if (queue.pause() && !ready()) sayLost()
        // Once for each change: asked again, it would stop the retries of releases that failed. As it
        // comes back, this sends those that ran out of tries. A hand back lets go by itself.
        if (!handing()) queue.releaseAll()
        keys.reset()
      }
    },

    keyDown(event: KeyPress): void {
      if (open()) for (const next of keys.down(event)) queue.push(next)
    },
    /** `leave` says Control+Option was let go alone: give the keyboard back to Orca. */
    keyUp(event: KeyPress): { leave: boolean } {
      if (!open()) return { leave: false }
      const { events, leave } = keys.up(event)
      for (const next of events) queue.push(next)
      return { leave }
    },
    /**
     * A chord from a menu, queued as it is. Whatever is held is let go first, so it cannot join the
     * chord. False, with nothing queued, when input may not go to the Space.
     */
    sendKeys(events: readonly InputEvent[]): boolean {
      if (!open()) return false
      queue.releaseAll()
      keys.reset()
      for (const next of events) queue.push(next)
      return true
    },
    /** The modifiers of a pointer event, as the Space should see them. */
    mods(flags: Parameters<typeof keys.mods>[0]) {
      return keys.mods(flags)
    },
    pointer(event: InputEvent): void {
      if (open()) queue.push(event)
    },
    /** For blur: lets go of everything held, now or, where it cannot go yet, when it can. */
    releaseAll(): void {
      bind()
      if (reachable() && !handing()) queue.releaseAll()
      keys.reset()
    },

    /** A hand back starts: lets go of what is held, where it can. */
    letGo(): void {
      if (reachable()) queue.releaseAll()
      keys.reset()
    },
    /** Settles when what is queued has gone, or it has taken too long. */
    drain: () => queue.drain().catch(() => {}),
    /** Stops what has not gone. True when typing was dropped with it. */
    pause: () => queue.pause(),
    /** Sends what a pause left owed. */
    releaseOwed: () => queue.releaseAll(),
    /** The surface closes. */
    clear(): void {
      unsay()
      queue.clear()
    }
  }
}
