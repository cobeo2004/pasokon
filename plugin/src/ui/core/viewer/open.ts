// One try at `viewer.open`: what its answer, a refusal or a failure leads to.

import type { ErrorCode, FrameCodec, Profile } from '../../../protocol.ts'
import type { Request } from '../state/store.ts'
import { createFrameGate } from './frame-gate.ts'
import type { Ended, Viewer } from './viewer.ts'

/** Answers to `viewer.open` that only a change to the Space can mend. */
const NOT_UP: readonly ErrorCode[] = ['space_not_running', 'space_busy', 'not_ready']
const RETRY_MS = 1_000 // used when a rate_limited error names no wait

export function createOpenTry({
  request,
  now,
  codecs,
  current,
  spaceId,
  rev,
  wanted,
  close,
  drop,
  setState,
  failure,
  ended,
  refused,
  rerun,
  retryIn,
  again,
  stillAsked,
  quiet,
  watch,
  sync
}: {
  request: Request
  now: () => number
  codecs: () => Promise<FrameCodec[]>
  /** The viewer now held: a try for any other has been replaced. */
  current: () => Viewer | null
  spaceId: () => string
  /** The rev of the Snapshot held. */
  rev: () => number | undefined
  wanted: () => Profile
  /** Closes a viewer on the worker. */
  close: (viewerId: string) => void
  drop: (tell: boolean) => void
  setState: (
    state:
      | { kind: 'ended'; spaceId: string; why: 'displaced'; message: string }
      | { kind: 'failed'; spaceId: string; message: string; stays?: true }
  ) => void
  failure: (message: string | null, takeOver: boolean) => void
  ended: (event: Ended) => void
  /** Waits for news since `rev`. */
  refused: (rev: number | undefined) => void
  rerun: () => void
  retryIn: (run: () => void, ms: number) => void
  /** Opens again after a rate limit. */
  again: (takeOver: boolean, stalled: boolean) => void
  /** True while a person's press still holds the take-over it asked for. */
  stillAsked: (takeOver: boolean) => boolean
  /** For a try that shows nothing: it got a viewer, or it made nothing. */
  quiet: { came: () => void; none: () => void }
  /** Starts the silence watch. */
  watch: () => void
  /** Asks for the wanted profile if it is another. */
  sync: () => void
}) {
  return async function tryOpen(mine: Viewer, takeOver: boolean, stalled: boolean, quietly = false): Promise<void> {
    try {
      const offered = await codecs()
      if (current() !== mine) return
      mine.video = offered.includes('h264')
      mine.profile = mine.accepted = wanted()
      // A Snapshot that lands while this is in flight is news about a refusal.
      const sentRev = rev()
      const input = { spaceId: spaceId(), profile: mine.profile, codecs: offered, takeOver }
      // The page key may be waited for: by then this try may be replaced, or its press too old.
      const still = () => current() === mine && (!takeOver || stillAsked(takeOver))
      const answer = await request('viewer.open', input, { still })
      // Closed or replaced while it was opening.
      if (current() !== mine) return answer.ok ? close(answer.value.viewerId) : undefined
      if (!answer.ok) {
        // The page has tried twice already. No try of ours follows: a person presses again.
        if (answer.error.code === 'not_from_page') {
          drop(false)
          return setState({ kind: 'failed', spaceId: spaceId(), message: answer.error.message, stays: true })
        }
        if (quietly) return quiet.none()
        if (answer.error.code === 'viewer_elsewhere') {
          // Not a failure: another view has the picture. Only a person takes it from there; elsewhere.ts
          // asks whether it is free again.
          drop(false)
          return setState({ kind: 'ended', spaceId: spaceId(), why: 'displaced', message: answer.error.message })
        }
        // Replaced, so another surface may have the picture by now: that retry does not take over.
        const asAsked = takeOver && answer.error.code !== 'viewer_gone'
        if (!NOT_UP.includes(answer.error.code)) return failure(answer.error.message, asAsked)
        drop(false)
        refused(sentRev)
        setState({ kind: 'failed', spaceId: spaceId(), message: answer.error.message })
        return rerun()
      }
      const { viewerId } = answer.value
      mine.id = viewerId
      mine.gate = createFrameGate({ viewerId, now })
      mine.heardAt = now()
      if (quietly) quiet.came()
      const over = mine.early.find((event) => event.viewerId === viewerId)
      if (over) return ended(over)
      watch()
      sync()
    } catch (error) {
      if (current() !== mine) return
      // With no id nothing came of it: nothing is counted and nothing is said.
      if (quietly && mine.id === null) return quiet.none()
      const { code, retryAfterMs } = error as { code?: string; retryAfterMs?: number }
      if (code !== 'rate_limited') return failure(null, takeOver && mine.id === null)
      retryIn(() => again(takeOver, stalled), retryAfterMs ?? RETRY_MS)
    }
  }
}
