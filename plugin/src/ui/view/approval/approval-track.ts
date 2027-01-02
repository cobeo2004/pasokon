// Which approval is on show, as Snapshots and answers come, and why one went by itself. Pure.

import type { Approval, Snapshot } from '../../../protocol.ts'
import { ENDED, ENDED_TAKEN, ENDED_TIME } from './approval-words.ts'

/** How long the card's place says why one ended. */
const ENDED_MS = 4_000

export type Track = {
  /** Those we have an answer for: not shown again, whatever a Snapshot still says. */
  answered: ReadonlySet<string>
  /** The one on show. */
  on: Approval | null
  ended: { line: string; until: number } | null
  /** Whether contact was lost at the last look. */
  lost: boolean
}

export const newTrack = (): Track => ({ answered: new Set(), on: null, ended: null, lost: false })

/** Those that wait for us: the one asked first leads, and of two asked at once the lower id. */
export function waiting(snapshot: Snapshot | null, answered: ReadonlySet<string>): Approval[] {
  return (snapshot?.vault?.approvals ?? [])
    .filter((approval) => !answered.has(approval.id))
    .sort((a, b) => a.askedAt - b.askedAt || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0))
}

function endOf(approval: Approval, snapshot: Snapshot | null, now: number): NonNullable<Track['ended']> {
  const taken = snapshot?.spaces.find((space) => space.id === approval.spaceId)?.lease.owner === 'human'
  const line = taken ? ENDED_TAKEN : now >= approval.expiresAt ? ENDED_TIME : ENDED
  return { line, until: now + ENDED_MS }
}

export function look(
  was: Track,
  { snapshot, now, lost, answering }: {
    snapshot: Snapshot | null
    now: number
    lost: boolean
    /** The id of the one whose answer is on its way. */
    answering: string | null
  }
): Track {
  const queue = waiting(snapshot, was.answered)
  const held = was.on
  let ended = was.ended && now < was.ended.until ? was.ended : null
  // Until our answer is in, it may be what took this one away, so it stays and nothing is said.
  if (held && held.id === answering && !was.answered.has(held.id)) return { ...was, ended, lost }
  const gone = held && !was.answered.has(held.id) && !queue.some((approval) => approval.id === held.id)
  // After a pause in contact nothing is said of what went meanwhile.
  if (gone && !lost && !was.lost) ended = endOf(held, snapshot, now)
  return { answered: was.answered, on: queue[0] ?? null, ended, lost }
}

/** Our answer was taken. */
export const answered = (was: Track, id: string): Track => ({ ...was, answered: new Set([...was.answered, id]) })

/** The answer to `approval` was that it had ended already. */
export function over(was: Track, approval: Approval, snapshot: Snapshot | null, now: number): Track {
  const on = was.on?.id === approval.id ? null : was.on
  return { ...answered(was, approval.id), on, ended: endOf(approval, snapshot, now) }
}
