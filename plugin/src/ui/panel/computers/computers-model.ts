// The computers list: its groups, their order and each row (ui-plan section 8, part 4). Pure.

import type { Snapshot, Space, SpaceStatus } from '../../../protocol.ts'
import { byNameThenId } from '../../core/state/space-order.ts'
import { statusWord } from '../../view/space/status-words.ts'

export type GroupId = 'this' | 'other' | 'standalone'

export type ComputerRow = {
  id: string
  name: string
  /** What the status dot is coloured by. */
  tone: SpaceStatus['kind']
  status: string
  needsYou: boolean
  /** The Space on show above the list. */
  current: boolean
}

export type ComputerGroup = { id: GroupId; title: string; rows: ComputerRow[] }

const TITLES: Record<GroupId, string> = {
  this: 'This workspace',
  other: 'Other workspaces',
  standalone: 'Standalone'
}
const ORDER: readonly GroupId[] = ['this', 'other', 'standalone']

/** `shown` is the Space on show, which may hold a newer lease than the Snapshot's. */
export function computersModel(snapshot: Snapshot, shown: Space | null): { running: string; groups: ComputerGroup[] } {
  const { focused, running } = snapshot
  const groupOf = ({ workspace }: Space): GroupId =>
    !workspace ? 'standalone' : workspace.id === focused?.id ? 'this' : 'other'
  const sorted = snapshot.spaces
    .map((space) => (space.id === shown?.id ? shown : space))
    .sort(byNameThenId)
  const row = (space: Space): ComputerRow => ({
    id: space.id,
    name: space.name,
    tone: space.status.kind,
    status: statusWord(space.status, space.backend),
    needsYou: space.lease.owner === 'agent_requested_human',
    current: space.id === shown?.id
  })
  return {
    running: `${running.count} of ${running.max} running`,
    groups: ORDER.map((id) => ({ id, title: TITLES[id], rows: sorted.filter((s) => groupOf(s) === id).map(row) })).filter(
      (group) => group.rows.length > 0
    )
  }
}
