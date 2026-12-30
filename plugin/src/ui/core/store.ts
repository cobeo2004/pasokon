import type { PluginRequestInput, PluginRequestOutput, PluginRequests } from 'orca'
import type { Snapshot } from '../../protocol.ts'

export type Request = <K extends keyof PluginRequests>(
  name: K,
  input?: PluginRequestInput<K>
) => Promise<PluginRequestOutput<K>>

export type Selection = { shownId: string | null; picked: { spaceId: string; focusedId: string | null } | null }
export const NO_SELECTION: Selection = { shownId: null, picked: null }

/** The person chose this Space; it stays until the focused workspace changes. */
export function pickSpace(snapshot: Snapshot, spaceId: string): Selection {
  return { shownId: spaceId, picked: { spaceId, focusedId: snapshot.focused?.id ?? null } }
}

/**
 * Which Space the panel shows (ui-plan section 3), first match wins: the person's pick, the Space
 * being controlled, the focused workspace's, one that needs a person, a running one. Pass each
 * answer back in with the next Snapshot.
 */
export function selectSpace({ spaces, focused }: Snapshot, selection: Selection): Selection {
  const focusedId = focused?.id ?? null
  const { picked } = selection
  if (picked && picked.focusedId === focusedId && spaces.some((s) => s.id === picked.spaceId))
    return { shownId: picked.spaceId, picked }

  // While the person controls the shown Space it never changes by itself.
  const held = spaces.find((s) => s.id === selection.shownId && s.lease.owner === 'human')
  const next =
    held ??
    spaces.find((s) => focusedId !== null && s.workspace?.id === focusedId) ??
    spaces.find((s) => s.lease.owner === 'agent_requested_human') ??
    spaces.find((s) => s.status.kind === 'running')
  return { shownId: next?.id ?? null, picked: null }
}

const RETRY_MS = [1000, 2000, 4000, 8000]

/** The newest Snapshot. Posts can be dropped, so `noteRev` refetches when a heartbeat is ahead. */
export function createStore({
  request,
  setTimer,
  onChange = () => {}
}: {
  request: Request
  setTimer: (run: () => void, ms: number) => () => void
  onChange?: () => void
}) {
  let snapshot: Snapshot | null = null
  let lost = false
  let failures = 0
  let loading: Promise<void> | null = null
  let cancelRetry: (() => void) | null = null
  let stopped = false

  function apply(next: Snapshot): void {
    if (stopped || (snapshot && next.rev < snapshot.rev)) return
    snapshot = next
    onChange()
  }

  function refresh(): Promise<void> {
    if (stopped) return Promise.resolve()
    if (loading) return loading
    cancelRetry?.()
    cancelRetry = null
    loading = request('state.get').then(
      (next) => {
        loading = null
        if (stopped) return
        const wasLost = lost
        lost = false
        failures = 0
        const older = snapshot !== null && next.rev < snapshot.rev
        if (!older) apply(next)
        else if (wasLost) onChange()
      },
      () => {
        loading = null
        if (stopped) return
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
    noteRev(rev: number): void {
      if (!snapshot || rev > snapshot.rev) void refresh()
    },
    stop(): void {
      stopped = true
      cancelRetry?.()
    }
  }
}
