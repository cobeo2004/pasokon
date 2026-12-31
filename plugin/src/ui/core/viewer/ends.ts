// What the end of a viewer leads to: a failure to count, a wait to reopen, or a state that stays.

import type { createReopen } from './reopen.ts'
import type { ViewerState } from './viewer-client.ts'
import type { Ended, Viewer } from './viewer.ts'

export function createEnds({
  current,
  drop,
  spaceId,
  setState,
  failure,
  reopen
}: {
  /** The viewer now held. */
  current: () => Viewer | null
  drop: (tell: boolean) => void
  spaceId: () => string
  setState: (state: ViewerState) => void
  failure: (message: string) => void
  reopen: ReturnType<typeof createReopen>
}) {
  return {
    /** A `viewer.ended` post. */
    ended(event: Ended): void {
      const mine = current()
      if (!mine) return
      if (mine.id === null) return void mine.early.push(event)
      if (mine.id !== event.viewerId) return
      drop(false)
      if (event.why === 'stream_failed') return failure(event.message)
      setState({ kind: 'ended', spaceId: spaceId(), why: event.why, message: event.message })
      if (event.why === 'timed_out') reopen.timedOut()
      if (event.why === 'space_stopped' || event.why === 'sidecar_lost') reopen.untilNews()
      // `displaced` is asked for again by elsewhere.ts, taking nothing over.
    },

    /** The worker no longer knows the viewer and never said why: it may have restarted. */
    gone(): void {
      drop(false)
      if (reopen.goneLately()) return setState({ kind: 'failed', spaceId: spaceId(), message: null })
      setState({ kind: 'ended', spaceId: spaceId(), why: 'timed_out', message: '' })
      reopen.gone()
    }
  }
}
