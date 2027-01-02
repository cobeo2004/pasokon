// One page's project requests: what is on its way for each computer, what was refused, and what is
// to be said. Each surface has its own, and says it in its own way.

import type { Snapshot, Space } from '../../../protocol.ts'
import { answered } from '../../core/result.ts'
import { timerOn } from '../elements/timer.ts'
import type { Surface } from '../surface/surface.ts'
import { personRequest } from './person-request.ts'
import type { ProjectButton, ProjectOp } from './project-model.ts'
import { createProjectNews, type Told } from './project-news.ts'

/** How long an accepted request stays pending with no Snapshot after it. */
export const PENDING_MS = 2000

type Pending = {
  op: ProjectOp
  /** The Snapshot there was as it was accepted: the next one ends it. Absent until then. */
  after?: Snapshot | null
  stop?: () => void
}

export function createProjectRequests(
  surface: Surface,
  {
    changed,
    tell
  }: {
    /** What is pending or refused is otherwise, so it has to be drawn again. */
    changed: () => void
    tell: (spaceId: string, told: Told) => void
  }
) {
  const setTimer = timerOn(surface.document.defaultView!)
  const news = createProjectNews()
  const pending = new Map<string, Pending>()
  let refused: { spaceId: string; message: string } | null = null
  /** The computer on show, as last seen. */
  let shown: string | null = null

  function end(spaceId: string): void {
    pending.get(spaceId)?.stop?.()
    pending.delete(spaceId)
  }

  async function run(space: Space, { op, workspaceId }: ProjectButton): Promise<void> {
    const spaceId = space.id
    if (pending.has(spaceId)) return
    const mine: Pending = { op }
    pending.set(spaceId, mine)
    refused = null
    const cancelling = op === 'cancel' && space.project?.job
    if (cancelling) news.cancelSent(spaceId, cancelling.startedAt)
    changed()
    const result = await answered(personRequest(surface.request, 'project.run', { spaceId, op, workspaceId }))
    const held = cancelling ? news.cancelAnswered(spaceId, result.ok) : null
    if (held) tell(spaceId, held)
    if (result.ok) {
      mine.after = surface.store.snapshot
      mine.stop = setTimer(() => {
        end(spaceId)
        changed()
      }, PENDING_MS)
    } else {
      end(spaceId)
      // Of a computer that is no longer on show nothing is kept or said.
      if (shown === spaceId) {
        refused = { spaceId, message: result.error.message }
        tell(spaceId, { text: result.error.message, failed: true })
      }
    }
    changed()
  }

  return {
    run,
    /** Call as each draw begins, with the computer on show or null for none. */
    see(space: Space | null): void {
      for (const [spaceId, held] of pending) {
        if (held.after !== undefined && held.after !== surface.store.snapshot) end(spaceId)
      }
      const id = space?.id ?? null
      if (id !== shown) refused = null
      shown = id
      const told = news.watch(space, surface.locale, Date.now())
      if (told) tell(space!.id, told)
    },
    pending: (spaceId: string): ProjectOp | null => pending.get(spaceId)?.op ?? null,
    refusal: (spaceId: string): string | null => (refused?.spaceId === spaceId ? refused.message : null),
    /** The person has pressed something since. */
    forgetRefusal(): void {
      refused = null
    }
  }
}
