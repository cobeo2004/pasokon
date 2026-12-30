// Which Space the "needs you" row names (ui-plan section 8, part 1). Pure.

import type { Space } from '../../../protocol.ts'

export type NeedsYou = { spaceId: string; name: string }

/** The Space, other than the shown one, whose agent has waited longest; null when none is waiting. */
export function needsYouModel(spaces: readonly Space[], shownId: string | null): NeedsYou | null {
  const waiting = spaces.flatMap((space) =>
    space.id !== shownId && space.lease.owner === 'agent_requested_human'
      ? [{ spaceId: space.id, name: space.name, since: space.lease.requestedAt }]
      : []
  )
  waiting.sort((a, b) => a.since - b.since || (a.spaceId < b.spaceId ? -1 : 1))
  const first = waiting[0]
  return first ? { spaceId: first.spaceId, name: first.name } : null
}
