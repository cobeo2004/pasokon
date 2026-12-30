// Input waiting to reach the Space (ui-plan section 5). One `viewer.input` is in flight at a time
// and events gather meanwhile. Button and key events are never merged, dropped or reordered.

import { LIMITS, type Failure, type InputEvent, type Result } from '../../protocol.ts'
import { PACING, TokenBucket } from './pacing.ts'
import { errorText } from './result.ts'

const DRAG_POINTS = 8
const DRAIN_MS = 2000
const RETRY_MS = 1000 // used when a rate_limited error names no wait

type Point = { x: number; y: number }
type Release = (at: Point) => InputEvent
/** `drag` marks a move made while a button was held; those keep the shape of the path. */
type Queued = { event: InputEvent; drag: boolean }

const sameMods = (a: readonly string[], b: readonly string[]) => a.length === b.length && a.every((m) => b.includes(m))

/** At most 8 of a batch's drag points, evenly spaced, the first and the last among them. */
function thin(batch: Queued[]): InputEvent[] {
  const drags = batch.filter((item) => item.drag)
  if (drags.length <= DRAG_POINTS) return batch.map((item) => item.event)
  const step = (drags.length - 1) / (DRAG_POINTS - 1)
  const kept = new Set(Array.from({ length: DRAG_POINTS }, (_, i) => drags[Math.round(i * step)]))
  return batch.filter((item) => !item.drag || kept.has(item)).map((item) => item.event)
}

export function createInputQueue({
  send,
  now,
  setTimer,
  onError
}: {
  send: (events: InputEvent[]) => Promise<Result>
  now: () => number
  setTimer: (run: () => void, ms: number) => () => void
  onError: (failure: Failure) => void
}) {
  const bucket = new TokenBucket(now)
  const queue: Queued[] = []
  /** What is down, oldest first, with the event that lets each go. */
  const held = new Map<string, Release>()
  let buttons = 0
  let pointer: Point = { x: 0, y: 0 }
  let inFlight = false
  /** A refused batch waiting to be sent again as it was. */
  let resend: { events: InputEvent[]; at: number } | null = null
  let sentAt = -Infinity
  let generation = 0
  let cancelTimer: (() => void) | null = null
  const drains = new Set<() => void>()

  function hold(id: string, release: Release | null): void {
    const wasHeld = held.has(id)
    if (release && !wasHeld) held.set(id, release)
    if (!release && wasHeld) held.delete(id)
    if (id.startsWith('button:') && Boolean(release) !== wasHeld) buttons += release ? 1 : -1
  }

  function forget(): void {
    queue.length = 0
    held.clear()
    buttons = 0
    resend = null
  }

  function track(event: InputEvent): void {
    if (event.kind !== 'key') pointer = { x: event.x, y: event.y }
    if (event.kind === 'button') {
      const { button } = event
      hold(
        `button:${button}`,
        event.down ? ({ x, y }) => ({ kind: 'button', button, down: false, x, y, mods: [] }) : null
      )
    } else if (event.kind === 'key') {
      const { key, code } = event
      hold(`key:${code}`, event.down ? () => ({ kind: 'key', key, code, down: false, repeat: false, mods: [] }) : null)
    }
  }

  function add(event: InputEvent): void {
    track(event)
    const last = queue.at(-1)
    const drag = event.kind === 'move' && buttons > 0
    if (event.kind === 'move' && !drag && last?.event.kind === 'move' && !last.drag) {
      last.event = event
    } else if (event.kind === 'scroll' && last?.event.kind === 'scroll' && sameMods(event.mods, last.event.mods)) {
      last.event = { ...event, dx: last.event.dx + event.dx, dy: last.event.dy + event.dy }
    } else {
      queue.push({ event, drag })
    }
  }

  /** How many queued items make the next batch of at most 64 events. */
  function batchLength(): number {
    let events = 0
    let drags = 0
    let length = 0
    for (const item of queue) {
      const cost = item.drag && drags >= DRAG_POINTS ? 0 : 1
      if (events + cost > LIMITS.maxInputEvents) break
      events += cost
      if (item.drag) drags++
      length++
    }
    return length
  }

  /** How long the next send must wait. Only pure movement is made to wait for spare tokens. */
  function waitMs(): number {
    const urgent = queue.some((item) => item.event.kind !== 'move') || resend?.events.some((e) => e.kind !== 'move')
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
    const wait = Math.max(waitMs(), resend ? resend.at - now() : 0)
    if (wait > 0) {
      cancelTimer = setTimer(pump, wait)
      return
    }
    bucket.take()
    sentAt = now()
    const events = resend ? resend.events : thin(queue.splice(0, batchLength()))
    resend = null
    void deliver(events)
  }

  async function deliver(events: InputEvent[]): Promise<void> {
    const mine = generation
    inFlight = true
    let failure: Failure | null = null
    try {
      const result = await send(events)
      if (!result.ok) failure = result.error
    } catch (error) {
      const { code, retryAfterMs } = error as { code?: string; retryAfterMs?: number }
      if (code !== 'rate_limited') failure = { code: 'backend_failed', message: errorText('backend_failed') }
      else if (mine === generation) resend = { events, at: now() + (retryAfterMs ?? RETRY_MS) }
    }
    inFlight = false
    // After `clear`, what happened to an older batch no longer matters.
    if (failure && mine === generation) {
      forget()
      // A stale lease means someone else has control now: the next Snapshot says so.
      if (failure.code !== 'stale_lease') onError(failure)
    }
    pump()
  }

  return {
    push(event: InputEvent): void {
      add(event)
      pump()
    },

    /** Queues an up for everything held, newest first. For blur and before handing back. */
    releaseAll(): void {
      for (const release of [...held.values()].reverse()) add(release(pointer))
      pump()
    },

    /** Drops the queue and forgets what is held: the lease or the viewer moved on. */
    clear(): void {
      generation++
      forget()
      pump()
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
