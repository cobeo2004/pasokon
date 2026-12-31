// What stands where the shown Space goes: its heading, or why there is none (ui-plan section 8,
// part 3 and the empty states). Pure.

import type { Snapshot, Space } from '../../../protocol.ts'
import { CHECKING, LOST, NOT_READY } from '../../view/words.ts'
import { backendWord, statusWord } from '../../view/space/status-words.ts'

export type ShownModel =
  | { kind: 'space'; name: string; meta: string }
  | { kind: 'text'; text: string }
  | {
      /** Setup stands where the Space would. */
      kind: 'setup'
      /** The Space's name, when its lease strip stays above setup so it can be handed back. */
      holding: string | null
    }

const LOADING = 'Loading…'
const NOT_LOCAL = 'Computers work only with workspaces on this Mac.'
const NO_WORKSPACE = 'Open a workspace, or make a standalone computer.'

function emptyText({ focused }: Snapshot): string {
  if (!focused) return NO_WORKSPACE
  return focused.local ? `${focused.name} has no computer yet.` : NOT_LOCAL
}

export function shownModel({
  snapshot,
  lost,
  space,
  settling = false
}: {
  snapshot: Snapshot | null
  lost: boolean
  space: Space | null
  /** pasokon has only just stopped being ready, and Setup does not stand here yet. */
  settling?: boolean
}): ShownModel {
  const say = (text: string): ShownModel => ({ kind: 'text', text })
  if (!snapshot) return say(lost ? LOST : LOADING)
  if (snapshot.health.state !== 'ok' && !settling) {
    return { kind: 'setup', holding: space && space.lease.owner !== 'agent' ? space.name : null }
  }
  // Why there is none comes from a Snapshot that may no longer be true.
  if (!space) return say(lost ? LOST : emptyText(snapshot))
  return { kind: 'space', name: space.name, meta: `${backendWord(space.backend)} · ${statusWord(space.status)}` }
}
