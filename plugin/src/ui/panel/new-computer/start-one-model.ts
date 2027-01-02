// Start one, under "… has no computer yet." (plan section 8). Pure.

import type { Snapshot, Space } from '../../../protocol.ts'
import { busyText } from '../../view/words.ts'

export type StartOne = {
  /** The workspace it is for. */
  workspace: { id: string; name: string }
  label: string
  disabled: boolean
  refused: string | null
}

export function startOneModel({
  snapshot,
  lost,
  space,
  pending,
  refused,
  settling = false
}: {
  snapshot: Snapshot | null
  lost: boolean
  /** The Space on show. */
  space: Space | null
  /** Workspaces whose computer is being asked for. */
  pending: ReadonlySet<string>
  refused: ReadonlyMap<string, string>
  /** pasokon has only just stopped being ready: the button stays, and is off. */
  settling?: boolean
}): StartOne | null {
  const focused = snapshot?.focused
  // A workspace has at most one computer.
  const ready = snapshot?.health.state === 'ok'
  if (!snapshot || (!ready && !settling) || space || !focused?.local) return null
  if (snapshot.spaces.some((found) => found.workspace?.id === focused.id)) return null
  const busy = pending.has(focused.id)
  return {
    workspace: { id: focused.id, name: focused.name },
    label: busy ? busyText('creating', 'docker') : 'Start one',
    disabled: lost || busy || !ready,
    refused: refused.get(focused.id) ?? null
  }
}
