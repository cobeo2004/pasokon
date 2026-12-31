// What the agent's pointer shows for one action, and when it may show at all. Pure.

import type { AgentAction, AgentActionKind, Snapshot, Space } from '../../../protocol.ts'
import type { ViewerState } from '../viewer/viewer-client.ts'

/** 0 to 1 across the picture. */
export type Point = { x: number; y: number }
/** Which of `view/words.ts`'s words stands beside the pointer. */
export type WordKey = Exclude<AgentActionKind, 'move'>

export type Step = {
  /** Where the pointer is, or for a drag begins; null when no place is known. */
  point: Point | null
  rings: number
  /** A drag with both its ends. */
  line: { from: Point; to: Point } | null
  word: WordKey | null
}

const RINGS: Record<AgentActionKind, number> = {
  move: 0,
  click: 1,
  double_click: 2,
  right_click: 1,
  drag: 0,
  scroll: 0,
  type: 0,
  key: 0
}

function place(x: unknown, y: unknown): Point | null {
  if (typeof x !== 'number' || typeof y !== 'number' || Number.isNaN(x) || Number.isNaN(y)) return null
  const limit = (value: number) => Math.min(1, Math.max(0, value))
  return { x: limit(x), y: limit(y) }
}

/** Null for a kind this page does not know. */
export function stepOf({ kind, x, y, toX, toY }: AgentAction): Step | null {
  if (!Object.hasOwn(RINGS, kind)) return null
  const point = place(x, y)
  const to = kind === 'drag' && point ? place(toX, toY) : null
  return {
    point,
    rings: RINGS[kind],
    line: point && to ? { from: point, to } : null,
    word: kind === 'move' ? null : kind
  }
}

/** Only over a live picture of a running computer that an agent has, and not once a person takes it. */
export function mayShow({
  viewer,
  space,
  health,
  lost,
  busy
}: {
  viewer: ViewerState
  space: Space | null
  health: Snapshot['health']['state'] | null
  lost: boolean
  busy: 'taking' | 'handing' | null
}): boolean {
  return (
    viewer.kind === 'live' &&
    !lost &&
    health === 'ok' &&
    space?.status.kind === 'running' &&
    space.lease.owner === 'agent' &&
    busy !== 'taking'
  )
}
