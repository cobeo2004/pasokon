import type { PluginRequestInput, PluginRequestOutput, PluginRequests } from 'orca'
import type { Snapshot } from '../../../protocol.ts'

/** What a caller gives: the page key is added on the way out, and no caller has it. */
type Unkeyed<I> = I extends unknown ? ('pageKey' extends keyof I ? Omit<I, 'pageKey'> : I) : never

export type Request = <K extends keyof PluginRequests>(
  name: K,
  input?: Unkeyed<PluginRequestInput<K>>,
  /** For a request that waits for the page key: nothing is sent once `still` says no. */
  options?: { still: () => boolean }
) => Promise<PluginRequestOutput<K>>

const RETRY_MS = [1000, 2000, 4000, 8000]

/**
 * The newest Snapshot. Posts can be dropped, so `noteRev` refetches when a heartbeat is ahead. The
 * worker's `rev` starts from its clock, so it can only go back when that clock was set back: a
 * heartbeat sent after the stored Snapshot arrived, answering a lower `rev`, forces a refresh whose
 * answer is taken as the new baseline.
 */
export function createStore({
  request,
  now,
  setTimer,
  onChange = () => {}
}: {
  request: Request
  now: () => number
  setTimer: (run: () => void, ms: number) => () => void
  onChange?: () => void
}) {
  let snapshot: Snapshot | null = null
  let arrivedAt = 0
  let lost = false
  let failures = 0
  let loading: Promise<void> | null = null
  let cancelRetry: (() => void) | null = null
  let stopped = false
  /** A forced refresh is asked for, and starts with the next load. */
  let forceWanted = false
  /** From the start of a forced refresh until one succeeds. */
  let forcing = false
  /** The newest Snapshot posted while forcing: compared with the answer, not the old baseline. */
  let posted: Snapshot | null = null

  function take(next: Snapshot): void {
    snapshot = next
    arrivedAt = now()
    onChange()
  }

  /** A Snapshot the worker posted. */
  function apply(next: Snapshot): void {
    if (stopped) return
    if (forcing) {
      if (!posted || next.rev >= posted.rev) posted = next
    } else if (!snapshot || next.rev >= snapshot.rev) take(next)
  }

  function refresh(): Promise<void> {
    if (stopped) return Promise.resolve()
    if (loading) return loading
    cancelRetry?.()
    cancelRetry = null
    if (forceWanted) {
      forceWanted = false
      forcing = true
    }
    const forced = forcing
    loading = request('state.get').then(
      (answer) => {
        loading = null
        if (stopped) return
        const wasLost = lost
        lost = false
        failures = 0
        if (forced) {
          const newest = posted && posted.rev > answer.rev ? posted : answer
          forcing = false
          posted = null
          take(newest)
        } else if (!snapshot || answer.rev >= snapshot.rev) take(answer)
        else if (wasLost) onChange()
        if (forceWanted) return refresh()
      },
      (error: { code?: string; retryAfterMs?: number }) => {
        loading = null
        if (stopped) return
        if (error?.code === 'rate_limited') {
          // Says nothing about the worker, so it neither shows lost contact nor clears it.
          cancelRetry = setTimer(() => void refresh(), error.retryAfterMs ?? RETRY_MS[0]!)
          return
        }
        lost = true
        const wait = RETRY_MS[Math.min(failures, RETRY_MS.length - 1)]!
        failures++
        cancelRetry = setTimer(() => void refresh(), wait)
        onChange()
      }
    )
    return loading
  }

  return {
    get snapshot() {
      return snapshot
    },
    /** True from a failed `state.get` until one succeeds; `snapshot` is then the last one seen. */
    get lost() {
      return lost
    },
    apply,
    refresh,
    /** The `rev` a heartbeat answered, and when that heartbeat was sent. */
    noteRev(rev: number, sentAt: number): void {
      if (!snapshot || rev > snapshot.rev) void refresh()
      else if (rev < snapshot.rev && sentAt > arrivedAt && !forcing) {
        forceWanted = true
        void refresh()
      }
    },
    stop(): void {
      stopped = true
      cancelRetry?.()
    }
  }
}
