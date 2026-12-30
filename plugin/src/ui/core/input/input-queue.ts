// Input waiting to reach the Space (ui-plan section 5). One `viewer.input` is in flight at a time
// and events gather meanwhile. Button and key events are never merged, dropped or reordered.

import type { Failure, InputEvent, Result } from '../../../protocol.ts'
import { PACING, TokenBucket } from '../pacing.ts'
import { errorText } from '../result.ts'
import { createHeld } from './held.ts'
import { batchLength, merge, misses, thin, type Queued } from './queued.ts'

const DRAIN_MS = 2000
const RETRY_MS = 1000 // used when a rate_limited error names no wait

export function createInputQueue({
  send,
  now,
  setTimer,
  onError
}: {
  send: (events: InputEvent[]) => Promise<Result>
  now: () => number
  setTimer: (run: () => void, ms: number) => () => void
  /** `movesOnly` when pointer movement is all that was lost with it. */
  onError: (failure: Failure, movesOnly: boolean) => void
}) {
  const bucket = new TokenBucket(now)
  const queue: Queued[] = []
  const held = createHeld({ setTimer, add, pump })
  let inFlight = false
  /** A refused batch waiting to be sent again as it was. */
  let resend: InputEvent[] | null = null
  let sentAt = -Infinity
  /** Nothing goes before this: a send was refused for the rate limit. Neither `pause` nor `clear` ends it. */
  let heldUntil = -Infinity
  let generation = 0
  /** Counts `clear`: the lease or viewer of what left before one has gone, and its news with it. */
  let cleared = 0
  let cancelTimer: (() => void) | null = null
  const drains = new Set<() => void>()

  function forget(): void {
    queue.length = 0
    held.forget()
    resend = null
  }

  /**
   * A batch that failed may still have reached the Space, or its ups may be lost. Drops what waits
   * and owes the Space a release of all it may have down, sent at once. When the releases fail too
   * they go again each second, up to 5 more times. After that they wait for the next send that gets
   * through, the next press, blur or hand back.
   */
  function recover(releasesFailed: boolean): void {
    held.dropping(queue)
    queue.length = 0
    held.recover(releasesFailed)
  }

  function add(event: InputEvent): void {
    held.track(event)
    merge(queue, event, event.kind === 'move' && held.dragging())
  }

  /** How long the next send must wait. Only pure movement is made to wait for spare tokens. */
  function waitMs(): number {
    const urgent = queue.some((item) => item.event.kind !== 'move') || resend?.some((e) => e.kind !== 'move')
    if (urgent) return bucket.msUntil(1)
    return Math.max(bucket.msUntil(PACING.movesOnlyTokens), sentAt + PACING.movesOnlyGapMs - now())
  }

  function pump(): void {
    cancelTimer?.()
    cancelTimer = null
    if (inFlight) return
    if (!resend && queue.length === 0) {
      for (const resolve of drains) resolve()
      drains.clear()
      return
    }
    const wait = Math.max(waitMs(), heldUntil - now())
    if (wait > 0) {
      cancelTimer = setTimer(pump, wait)
      return
    }
    bucket.take()
    sentAt = now()
    const events = resend ?? thin(queue.splice(0, batchLength(queue)))
    resend = null
    void deliver(events)
  }

  async function deliver(events: InputEvent[]): Promise<void> {
    const mine = generation
    const since = cleared
    inFlight = true
    held.sending(events)
    let failure: Failure | null = null
    try {
      const result = await send(events)
      if (!result.ok) failure = result.error
    } catch (error) {
      const { code, retryAfterMs } = error as { code?: string; retryAfterMs?: number }
      const limited = code === 'rate_limited'
      if (limited) heldUntil = now() + (retryAfterMs ?? RETRY_MS)
      // Behind a `pause` nothing is sent again, so what is refused for the rate limit is lost too.
      if (limited && mine === generation) resend = events
      else failure = { code: 'backend_failed', message: errorText('backend_failed') }
    }
    inFlight = false
    // The queue has moved on, so what became of an older batch changes nothing in it. A press or a
    // scroll that failed behind a `pause` is still a loss. It is said in the words `pause` uses for
    // what waited, so that the two are heard once.
    if (mine !== generation) {
      const gone = failure?.code === 'stale_lease' || failure?.code === 'viewer_gone'
      if (failure && !gone && since === cleared && events.some(misses))
        onError({ code: 'backend_failed', message: errorText('backend_failed') }, false)
      return pump()
    }
    if (failure) {
      // Moves are no loss; anything else the person did, sent or still waiting, is.
      const payment = (event: InputEvent) => event.kind === 'move' || held.paid(event)
      const releasesOnly = events.some((e) => held.paid(e)) && events.every(payment)
      // Movement lost while releases are owed changes nothing: the tries go on as they were.
      const onlyMoves = held.owes() && events.every((e) => e.kind === 'move')
      // What waits behind those moves is still queued, unless the failure ends the lease or viewer.
      const kept = onlyMoves && failure.code !== 'stale_lease' && failure.code !== 'viewer_gone'
      const nothingLost = kept || ((releasesOnly || onlyMoves) && queue.every((item) => payment(item.event)))
      // What is held is let go as well, which cuts a drag short: then more than movement is lost.
      const movesOnly = !held.spaceHolds() && [...events, ...queue.map((item) => item.event)].every((event) => event.kind === 'move')
      if (failure.code === 'stale_lease' || failure.code === 'viewer_gone') forget()
      else if (!onlyMoves) recover(releasesOnly)
      // A stale lease means someone else has control now: the next Snapshot says so.
      if (failure.code !== 'stale_lease' && !nothingLost) onError(failure, movesOnly)
    } else if (!resend) held.arrived(events)
    pump()
  }

  return {
    push(event: InputEvent): void {
      held.pushed(event)
      add(event)
      pump()
    },

    /** Queues an up for everything held, newest first. For blur and before handing back. */
    releaseAll(): void {
      held.releaseAll()
      pump()
    },

    /** Drops the queue and forgets what is held: the lease or the viewer moved on. */
    clear(): void {
      generation++
      cleared++
      forget()
      pump()
    },

    /**
     * Nothing more may go for now, though the Space may still hold keys. Drops what waits, stops
     * trying again, and owes a release of all it may have down: `releaseAll` sends those, with their
     * tries to spend afresh. Answers true when a press or a scroll still waiting is dropped with it.
     */
    pause(): boolean {
      const waiting = [...(resend ?? []), ...queue.map((item) => item.event)]
      const dropped = waiting.some(misses)
      generation++ // what is in flight has left: of it, only a loss is still said
      queue.length = 0
      resend = null
      held.pause()
      pump()
      return dropped
    },

    /** Resolves when nothing is queued or in flight; rejects after 2 s. */
    drain(): Promise<void> {
      if (!inFlight && !resend && queue.length === 0) return Promise.resolve()
      return new Promise((resolve, reject) => {
        const done = () => {
          cancel()
          resolve()
        }
        const cancel = setTimer(() => {
          drains.delete(done)
          reject(new Error('input did not drain in time'))
        }, DRAIN_MS)
        drains.add(done)
        pump()
      })
    }
  }
}
