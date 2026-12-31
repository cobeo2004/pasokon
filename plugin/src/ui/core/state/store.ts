import type { PluginRequestInput, PluginRequestOutput, PluginRequests } from 'orca'
import type { Snapshot } from '../../../protocol.ts'

export type Request = <K extends keyof PluginRequests>(
  name: K,
  input?: PluginRequestInput<K>
) => Promise<PluginRequestOutput<K>>

/** `focusedId` is the focused workspace when the answer was given; `picked`: the person chose. */
export type Selection = { shownId: string | null; focusedId: string | null; picked: boolean }
export const NO_SELECTION: Selection = { shownId: null, focusedId: null, picked: false }

/** The person chose this Space; it stays until the focused workspace changes. */
export function pickSpace(snapshot: Snapshot, spaceId: string): Selection {
  return { shownId: spaceId, focusedId: snapshot.focused?.id ?? null, picked: true }
}

/**
 * Which Space the panel shows (ui-plan section 3), first match wins: the person's pick, the Space
 * being controlled, the focused workspace's, the one on show already, one that needs a person, a
 * running one. Pass each answer back in with the next Snapshot.
 */
export function selectSpace({ spaces, focused }: Snapshot, selection: Selection): Selection {
  const focusedId = focused?.id ?? null
  const same = selection.focusedId === focusedId
  const on = spaces.find((s) => s.id === selection.shownId)
  if (on && selection.picked && same) return { shownId: on.id, focusedId, picked: true }

  const next =
    // While the person controls the shown Space it never changes by itself.
    (on?.lease.owner === 'human' ? on : undefined) ??
    spaces.find((s) => focusedId !== null && s.workspace?.id === focusedId) ??
    // Nor does it leave for another while it pauses or stops: only the person, or their workspace.
    (same ? on : undefined) ??
    spaces.find((s) => s.lease.owner === 'agent_requested_human') ??
    spaces.find((s) => s.status.kind === 'running')
  return { shownId: next?.id ?? null, focusedId, picked: false }
}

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
