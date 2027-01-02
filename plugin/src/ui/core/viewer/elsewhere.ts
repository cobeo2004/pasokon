// While the picture is live in another view (`displaced`), asks for it again now and then, so that it
// comes back once that view has gone. A try takes nothing over, and shows nothing unless it gets a
// viewer.

import type { Snapshot, Space } from '../../../protocol.ts'
import type { ViewerState } from './viewer-client.ts'

/** Between tries, and how long things have to have held still before one: so 5 to 10 s after a change. */
const AGAIN_MS = 5_000
/** The longest that computers busy without a break hold the tries back: one may never finish. */
const HOLD_MS = 60_000

export function createElsewhere({
  now,
  setTimer,
  hidden,
  latest,
  viewed,
  ask
}: {
  now: () => number
  setTimer: (run: () => void, ms: number) => () => void
  hidden: () => boolean
  latest: () => Snapshot | null
  /** The computer watched here. */
  viewed: () => Space | undefined
  /** One try. `answered` says that it made nothing; otherwise the next state says how it ended. */
  ask: () => void
}) {
  let waiting = false
  let asking = false
  /** Since when a try has been in order without a break; null while it is not. */
  let since: number | null = null
  /** Which computers ran, at the last look. */
  let ran = ''
  /** Since when some computer has been busy without a break; null while none is. */
  let busySince: number | null = null
  let cancel: (() => void) | undefined

  /**
   * There is one picture for all computers, and the other view may be on any of them. So a change in
   * which of them run starts the time again, and none passes in the first minute that one is busy.
   * `creating` is left out: nobody can have been watching it, and a first one takes minutes.
   */
  function seen(): void {
    const snapshot = latest()
    const spaces = snapshot?.spaces ?? []
    const runs = spaces.filter((s) => s.status.kind === 'running').map((s) => s.id).sort().join()
    if (runs !== ran) since = null
    ran = runs
    const busy = spaces.some((s) => s.status.kind === 'busy' && s.status.op !== 'creating')
    busySince = busy ? (busySince ?? now()) : null
    const held = busySince !== null && now() - busySince < HOLD_MS
    const inOrder = snapshot?.health.state === 'ok' && viewed()?.status.kind === 'running' && !held
    since = inOrder ? (since ?? now()) : null
  }

  /**
   * The view that had the picture gets it back first: after a restart it asks on the first Snapshot
   * that has the computer up, so this one waits longer.
   */
  function mayAsk(): boolean {
    seen()
    return !hidden() && since !== null && now() - since >= AGAIN_MS
  }

  function later(): void {
    cancel?.()
    cancel = setTimer(due, AGAIN_MS)
  }

  function start(): void {
    cancel?.()
    asking = true
    ask()
  }

  function due(): void {
    if (mayAsk()) start()
    else later()
  }

  return {
    /** A Snapshot has come. */
    seen,
    /** Each new state of the viewer. */
    follow(state: ViewerState): void {
      waiting = state.kind === 'ended' && state.why === 'displaced'
      asking = false
      cancel?.()
      if (!waiting) return
      seen()
      later()
    },
    /** The try made nothing. */
    answered(): void {
      asking = false
      later()
    },
    /** The page shows again. */
    visible(): void {
      if (waiting && !asking && mayAsk()) start()
    }
  }
}
