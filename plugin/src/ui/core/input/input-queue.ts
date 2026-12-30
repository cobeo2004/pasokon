// Input waiting to reach the Space (ui-plan section 5). One `viewer.input` is in flight at a time
// and events gather meanwhile. Button and key events are never merged, dropped or reordered.

import { LIMITS, type Failure, type InputEvent, type Result } from '../../../protocol.ts'
import { PACING, TokenBucket } from '../pacing.ts'
import { errorText } from '../result.ts'

const DRAG_POINTS = 8
const DRAIN_MS = 2000
const RETRY_MS = 1000 // used when a rate_limited error names no wait
const RELEASE_AGAIN_MS = 1000
/** How often the releases are sent again after the first go fails. */
const RELEASE_TRIES = 5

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

/** What a press or release does to what is down: its name, and for a press the up that lets it go. */
function change(event: InputEvent): { id: string; release: Release | null } | null {
  if (event.kind === 'button') {
    const { button } = event
    const release: Release = ({ x, y }) => ({ kind: 'button', button, down: false, x, y, mods: [] })
    return { id: `button:${button}`, release: event.down ? release : null }
  }
  if (event.kind !== 'key') return null
  const { key, code } = event
  const release: Release = () => ({ kind: 'key', key, code, down: false, repeat: false, mods: [] })
  return { id: `key:${code}`, release: event.down ? release : null }
}

/** A press or a scroll: its loss is said, where movement and releases are made good. */
const misses = (event: InputEvent) => event.kind === 'scroll' || Boolean(change(event)?.release)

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
  let inFlight = false
  /** A refused batch waiting to be sent again as it was. */
  let resend: { events: InputEvent[]; at: number } | null = null
  let sentAt = -Infinity
  let generation = 0
  /** Counts `clear`: the lease or viewer of what left before one has gone, and its news with it. */
  let cleared = 0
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
    onSpace.clear()
    owed.clear()
    stopWaiting()
    lapsed = false
    buttons = 0
    resend = null
  }

  function track(event: InputEvent): void {
    if (event.kind !== 'key') pointer = { x: event.x, y: event.y }
    const changed = change(event)
    if (changed) hold(changed.id, changed.release)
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

  /**
   * A batch that failed may still have reached the Space, or its ups may be lost. Drops what waits
   * and owes the Space a release of all it may have down, sent at once. When the releases fail too
   * they go again each second, up to 5 more times. After that they wait for the next send that gets
   * through, the next press, blur or hand back.
   */
  function recover(releasesFailed: boolean): void {
    // What the person did behind the failed batch is dropped with it, so an up in there is owed too.
    for (const { event } of queue) {
      const changed = change(event)
      if (changed?.release) owed.delete(changed.id)
      else if (changed && onSpace.has(changed.id)) owed.add(changed.id)
    }
    queue.length = 0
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
    const since = cleared
    inFlight = true
    for (const event of events) {
      const changed = change(event)
      if (changed?.release) onSpace.set(changed.id, changed.release)
    }
    let failure: Failure | null = null
    try {
      const result = await send(events)
      if (!result.ok) failure = result.error
    } catch (error) {
      const { code, retryAfterMs } = error as { code?: string; retryAfterMs?: number }
      // Behind a `pause` nothing is sent again, so what is refused for the rate limit is lost too.
      if (code === 'rate_limited' && mine === generation) resend = { events, at: now() + (retryAfterMs ?? RETRY_MS) }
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
      const payment = (event: InputEvent) => event.kind === 'move' || payments.has(event)
      const releasesOnly = events.some((e) => payments.has(e)) && events.every(payment)
      // Movement lost while releases are owed changes nothing: the tries go on as they were.
      const onlyMoves = owed.size > 0 && events.every((e) => e.kind === 'move')
      // What waits behind those moves is still queued, unless the failure ends the lease or viewer.
      const kept = onlyMoves && failure.code !== 'stale_lease' && failure.code !== 'viewer_gone'
      const nothingLost = kept || ((releasesOnly || onlyMoves) && queue.every((item) => payment(item.event)))
      // What is held is let go as well, which cuts a drag short: then more than movement is lost.
      const movesOnly = onSpace.size === 0 && [...events, ...queue.map((item) => item.event)].every((event) => event.kind === 'move')
      if (failure.code === 'stale_lease' || failure.code === 'viewer_gone') forget()
      else if (!onlyMoves) recover(releasesOnly)
      // A stale lease means someone else has control now: the next Snapshot says so.
      if (failure.code !== 'stale_lease' && !nothingLost) onError(failure, movesOnly)
    } else if (!resend) {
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
    }
    pump()
  }

  return {
    push(event: InputEvent): void {
      // Pressed or released by the person again: that key or button is theirs, and no longer owed.
      const changed = change(event)
      if (changed) owed.delete(changed.id)
      if ((changed?.release || event.kind === 'scroll') && lapsed) {
        // A press or a scroll must not land while an old Shift or Control is still down there.
        stopWaiting()
        pay()
      }
      add(event)
      pump()
    },

    /** Queues an up for everything held, newest first. For blur and before handing back. */
    releaseAll(): void {
      stopWaiting() // what is owed is held too, so it goes out here
      lapsed = false
      for (const [id, release] of [...held].reverse()) letGo(id, release)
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
      const waiting = [...(resend?.events ?? []), ...queue.map((item) => item.event)]
      const dropped = waiting.some(misses)
      generation++ // what is in flight has left: of it, only a loss is still said
      queue.length = 0
      resend = null
      stopWaiting()
      lapsed = false
      tries = 0
      held.clear()
      buttons = 0
      for (const [id, release] of onSpace) {
        hold(id, release)
        owed.add(id)
      }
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
