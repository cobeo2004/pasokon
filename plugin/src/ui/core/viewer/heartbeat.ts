// The heartbeat: one beat each period, and the count of those that got no answer.

import { LIMITS } from '../../../protocol.ts'
import type { Request } from '../state/store.ts'
import type { Viewer } from './viewer.ts'

export function createHeartbeat({
  request,
  now,
  setTimer,
  current,
  onRev,
  onUnanswered,
  onGone,
  onTick
}: {
  request: Request
  now: () => number
  setTimer: (run: () => void, ms: number) => () => void
  /** The viewer now held. */
  current: () => Viewer | null
  onRev: (rev: number, sentAt: number) => void
  onUnanswered: () => void
  /** The worker no longer knows the viewer now held. */
  onGone: () => void
  /** Runs with each beat the timer sends. */
  onTick: () => void
}) {
  /** Heartbeats in a row that failed or timed out. */
  let unanswered = 0
  let disposed = false
  let cancelBeat: (() => void) | undefined

  async function beat(needKey = false): Promise<void> {
    const viewerId = current()?.id ?? null
    const lastSeq = viewerId ? current()!.lastSeq : 0
    const sentAt = now()
    try {
      const answer = await request('viewer.heartbeat', { viewerId, lastSeq, needKey })
      if (disposed) return
      unanswered = 0
      onRev(answer.rev, sentAt)
      if (answer.viewer === 'gone' && viewerId && current()?.id === viewerId) onGone()
    } catch (error) {
      // A rate limit says nothing about the worker, so it neither counts nor starts the count again.
      if (disposed || (error as { code?: string }).code === 'rate_limited') return
      if (++unanswered >= 2) onUnanswered()
    }
  }

  function tick(): void {
    void beat()
    onTick()
    cancelBeat = setTimer(tick, LIMITS.heartbeatMs)
  }
  cancelBeat = setTimer(tick, LIMITS.heartbeatMs)

  return {
    beat,
    stop(): void {
      disposed = true
      cancelBeat?.()
    }
  }
}
