// Which Space a surface shows, and whether the person chose it. Pure.

import type { Snapshot } from '../../../protocol.ts'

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
