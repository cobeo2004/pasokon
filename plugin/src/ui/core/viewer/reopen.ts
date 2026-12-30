// What waits for a reopen, and when it runs: once visible, or once a Snapshot is news.

import type { Snapshot, Space } from '../../../protocol.ts'

const GONE_AGAIN_MS = 30_000
const REFUSED_AGAIN_MS = 2_000

export function createReopen({
  now,
  latest,
  viewed,
  hidden,
  open,
  cancelRetry,
  retryIn
}: {
  now: () => number
  /** The Snapshot held. */
  latest: () => Snapshot | null
  /** The Space watched, as that Snapshot has it. */
  viewed: () => Space | undefined
  hidden: () => boolean
  /** Opens again, taking nothing over. */
  open: () => void
  cancelRetry: () => void
  retryIn: (run: () => void, ms: number) => void
}) {
  let goneReopenAt = -Infinity
  /** A reopen that waits: to be visible, or for a Snapshot other than `rev` with the Space running. */
  let waitingFor: 'visible' | 'gone' | { rev: number | undefined; refused?: boolean } | null = null
  let refusedReopenAt = -Infinity

  /** Reopens if the Snapshot held is news and says the Space can be watched. */
  function rerun(): void {
    const snapshot = latest()
    if (typeof waitingFor !== 'object' || waitingFor === null || !snapshot) return
    const up = snapshot.health.state === 'ok' && viewed()?.status.kind === 'running'
    if (!up || snapshot.rev === waitingFor.rev) return
    if (waitingFor.refused) {
      // A rev that rises fast must not turn into a loop of opens.
      const wait = refusedReopenAt + REFUSED_AGAIN_MS - now()
      cancelRetry()
      if (wait > 0) {
        retryIn(rerun, wait)
        return
      }
      refusedReopenAt = now()
    }
    open()
  }

  function reopenAfterGone(): void {
    goneReopenAt = now()
    open()
  }

  return {
    rerun,
    /** Nothing waits any more. */
    forget(): void {
      waitingFor = null
    },
    waiting: () => waitingFor !== null,
    /** The open was refused: waits for news since `rev`. */
    refused(rev: number | undefined): void {
      waitingFor = { rev, refused: true }
    },
    /** The Space stopped or the sidecar was lost: waits for news. */
    untilNews(): void {
      waitingFor = { rev: latest()?.rev }
    },
    timedOut(): void {
      if (!hidden()) open()
      else waitingFor = 'visible'
    },
    /** True when a `gone` reopened so lately that the next one does not. */
    goneLately: () => now() - goneReopenAt < GONE_AGAIN_MS,
    /** The next `gone` reopens, however lately one did. */
    forgetGone(): void {
      goneReopenAt = -Infinity
    },
    gone(): void {
      if (!hidden()) reopenAfterGone()
      else waitingFor = 'gone'
    },
    /** The surface shows again. */
    visible(): void {
      if (waitingFor === 'gone') reopenAfterGone()
      else if (waitingFor === 'visible') open()
    }
  }
}
