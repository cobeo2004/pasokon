// Agent pointer posts: the first at once, joined lists every 500 ms, empty lists at once.

import type { AgentAction } from '../../protocol.ts'
import { LIMITS } from '../../protocol.ts'
import type { Clock } from '../deps.ts'
import type { Posts } from '../posts.ts'

export const POST_GAP_MS = 500

export type AgentSender = {
  push(actions: AgentAction[]): void
  stop(): void
}

function join(pending: AgentAction[], incoming: AgentAction[]): AgentAction[] {
  for (const action of incoming) {
    const last = pending.at(-1)
    if (action.kind === 'move' && last?.kind === 'move') pending[pending.length - 1] = action
    else pending.push(action)
  }
  if (pending.length > LIMITS.maxAgentActions) {
    pending.splice(0, pending.length - LIMITS.maxAgentActions)
  }
  return pending
}

export function createAgentSender(options: {
  viewerId: string
  panel: string
  posts: Posts
  clock: Clock
}): AgentSender {
  const { viewerId, panel, posts, clock } = options
  let pending: AgentAction[] = []
  let timer: (() => void) | null = null
  let lastPostAt: number | null = null
  let lastEmpty = false
  let stopped = false

  function cancelTimer(): void {
    timer?.()
    timer = null
  }

  function post(actions: AgentAction[]): boolean {
    const sent = posts.agent({ viewerId, actions }, panel)
    if (sent) lastPostAt = clock.now()
    return sent
  }

  function flush(): void {
    timer = null
    if (stopped || pending.length === 0) return
    const actions = pending
    pending = []
    lastEmpty = false
    post(actions)
  }

  function pushEmpty(): void {
    cancelTimer()
    pending = []
    if (lastEmpty) return
    if (post([])) lastEmpty = true
  }

  function push(actions: AgentAction[]): void {
    if (stopped) return
    if (actions.length === 0) {
      pushEmpty()
      return
    }
    lastEmpty = false
    join(pending, actions)
    if (lastPostAt === null || clock.now() - lastPostAt >= POST_GAP_MS) {
      cancelTimer()
      flush()
      return
    }
    if (timer) return
    const wait = Math.max(0, lastPostAt + POST_GAP_MS - clock.now())
    timer = clock.setTimer(flush, wait)
  }

  return {
    push,
    stop() {
      if (stopped) return
      stopped = true
      cancelTimer()
      pending = []
    }
  }
}
