// The agent's actions that the worker posts, passed on only for the picture this surface is showing.

import { LIMITS, type AgentAction } from '../../../protocol.ts'

type Listener = (actions: AgentAction[]) => void

export function createAgentPosts({
  viewerId,
  document,
  used
}: {
  viewerId: () => string | null
  document: Pick<Document, 'visibilityState'>
  /** The agent did something on the picture shown. */
  used: () => void
}) {
  const listeners = new Set<Listener>()
  return {
    /** A `viewer.agent` post. One for another viewer, or to a hidden page, is dropped for good. */
    receive(post: { viewerId: string; actions: AgentAction[] }): void {
      if (post.viewerId !== viewerId() || document.visibilityState === 'hidden') return
      const actions = post.actions.slice(-LIMITS.maxAgentActions)
      if (actions.length > 0) used() // an empty list only hides the pointer
      for (const listener of listeners) listener(actions)
    },
    on(listener: Listener): () => void {
      listeners.add(listener)
      return () => void listeners.delete(listener)
    },
    clear: () => listeners.clear()
  }
}
