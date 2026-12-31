// The only place that calls orca.panels.post, with Orca's 200-in-10-s budget.

import type { OrcaWorkerApi } from 'orca/worker'
import type { AgentAction, Frame, Snapshot, ViewerEnd } from '../protocol.ts'
import type { Clock } from './deps.ts'

const WINDOW_MS = 10_000
const MAX_FRAMES = 150
const MAX_ALL = 190
const MAX_STATE_NOW = 20
const MAX_AGENTS = 20

export type ViewerEnded = { viewerId: string; why: ViewerEnd; message: string }
export type AgentEvent = { viewerId: string; actions: AgentAction[] }

export type Posts = {
  state(snapshot: Snapshot): void
  ended(event: ViewerEnded, panel: string): void
  /** Posts a frame when the budget allows and returns whether it went out. */
  frame(frame: Frame, panel: string): boolean
  /** Posts an agent pointer list when the budget allows and returns whether it went out. */
  agent(event: AgentEvent, panel: string): boolean
  /** True while fewer than 20 state posts lie in the window. */
  mayPostNow(): boolean
}

export function createPosts({ orca, clock }: { orca: OrcaWorkerApi; clock: Clock }): Posts {
  const frames: number[] = []
  const others: number[] = []
  const states: number[] = []
  const agents: number[] = []

  const prune = (list: number[], now: number): void => {
    const before = now - WINDOW_MS
    let drop = 0
    while (drop < list.length && list[drop]! <= before) drop++
    if (drop > 0) list.splice(0, drop)
  }
  const pruneAll = (now: number): void => {
    prune(frames, now)
    prune(others, now)
    prune(states, now)
    prune(agents, now)
  }
  const push = (list: number[], now: number): void => {
    list.push(now)
  }

  return {
    state(snapshot) {
      const now = clock.now()
      pruneAll(now)
      push(others, now)
      push(states, now)
      orca.panels.post('state.changed', snapshot)
    },
    ended(event, panel) {
      const now = clock.now()
      pruneAll(now)
      push(others, now)
      orca.panels.post('viewer.ended', event, { panel })
    },
    frame(frame, panel) {
      const now = clock.now()
      pruneAll(now)
      if (
        frames.length >= MAX_FRAMES ||
        frames.length + others.length + agents.length >= MAX_ALL
      ) {
        return false
      }
      push(frames, now)
      orca.panels.post('viewer.frame', frame, { panel })
      return true
    },
    agent(event, panel) {
      const now = clock.now()
      pruneAll(now)
      if (frames.length + others.length + agents.length >= MAX_ALL) return false
      if (event.actions.length > 0 && agents.length >= MAX_AGENTS) return false
      push(agents, now)
      orca.panels.post('viewer.agent', event, { panel })
      return true
    },
    mayPostNow() {
      const now = clock.now()
      pruneAll(now)
      return states.length < MAX_STATE_NOW
    }
  }
}
