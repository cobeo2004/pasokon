// While the picture is live in another view (`displaced`), asks for it again now and then, so that it
// comes back once that view has gone. A try takes nothing over, and shows nothing unless it gets a
// viewer.

import type { ViewerState } from './viewer-client.ts'

/** Between tries, and how long a computer has to be up before one. */
const AGAIN_MS = 5_000

export function createElsewhere({
  now,
  setTimer,
  hidden,
  up,
  ask
}: {
  now: () => number
  setTimer: (run: () => void, ms: number) => () => void
  hidden: () => boolean
  /** Health is ok and the computer watched is running. */
  up: () => boolean
  /** One try. `answered` says that it made nothing; otherwise the next state says how it ended. */
  ask: () => void
}) {
  let waiting = false
  let asking = false
  /** Since when `up` has held without a break; null while it does not. */
  let upSince: number | null = null
  let cancel: (() => void) | undefined

  function seen(): void {
    upSince = up() ? (upSince ?? now()) : null
  }

  /**
   * The view that had the picture gets it back first: after a restart it asks on the first Snapshot
   * that has the computer up, so this one waits longer.
   */
  function mayAsk(): boolean {
    seen()
    return !hidden() && upSince !== null && now() - upSince >= AGAIN_MS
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
