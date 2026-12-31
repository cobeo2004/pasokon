// The agent's actions that the worker posts, passed on only for the picture this surface is showing.

import type { AgentAction } from '../../../protocol.ts'

type Listener = (actions: AgentAction[]) => void

export function createAgentPosts({ viewerId, document }: { viewerId: () => string | null; document: Pick<Document, 'visibilityState'> }) {
  const listeners = new Set<Listener>()
  return {
    /** A `viewer.agent` post. One for another viewer, or to a hidden page, is dropped for good. */
    receive(post: { viewerId: string; actions: AgentAction[] }): void {
      if (post.viewerId !== viewerId() || document.visibilityState === 'hidden') return
      for (const listener of listeners) listener(post.actions)
    },
    on(listener: Listener): () => void {
      listeners.add(listener)
      return () => void listeners.delete(listener)
    },
    clear: () => listeners.clear()
  }
}
