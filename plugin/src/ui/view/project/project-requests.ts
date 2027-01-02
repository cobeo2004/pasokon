// One page's project requests, `project.run` and `project.port`: what is on its way for each
// computer, what was refused, and what is to be said. Each surface has its own, and says it in its
// own way.

import type { Result, Snapshot, Space } from '../../../protocol.ts'
import { answered } from '../../core/result.ts'
import { timerOn } from '../elements/timer.ts'
import type { Surface } from '../surface/surface.ts'
import { personRequest } from './person-request.ts'
import type { ProjectButton, ProjectOp } from './project-model.ts'
import { createProjectNews, type Told } from './project-news.ts'

/** How long an accepted request stays pending with no Snapshot after it. */
export const PENDING_MS = 2000

export type PortOp = 'allow' | 'stop'

type Sent<Op> = {
  op: Op
  /** The Snapshot there was as it was accepted: the next one ends it. Absent until then. */
  after?: Snapshot | null
  stop?: () => void
}

/**
 * One kind of request, one at a time for a computer: on its way until the first Snapshot after it was
 * accepted, or PENDING_MS after, or a refusal.
 */
function createOnItsWay<Op extends string>(surface: Surface, changed: () => void) {
  const setTimer = timerOn(surface.document.defaultView!)
  const sent = new Map<string, Sent<Op>>()

  function end(spaceId: string): void {
    sent.get(spaceId)?.stop?.()
    sent.delete(spaceId)
  }

  return {
    op: (spaceId: string): Op | null => sent.get(spaceId)?.op ?? null,
    /** Ends what was accepted before the Snapshot there is now. */
    see(): void {
      for (const [spaceId, held] of sent) {
        if (held.after !== undefined && held.after !== surface.store.snapshot) end(spaceId)
      }
    },
    /** Sends one, and answers why it was refused, or null. */
    async send<T>(spaceId: string, op: Op, ask: () => Promise<Result<T>>, onAnswer?: (ok: boolean) => void) {
      const mine: Sent<Op> = { op }
      sent.set(spaceId, mine)
      changed()
      const result = await answered(ask())
      onAnswer?.(result.ok)
      if (!result.ok) {
        end(spaceId)
        return result.error.message
      }
      mine.after = surface.store.snapshot
      mine.stop = setTimer(() => {
        end(spaceId)
        changed()
      }, PENDING_MS)
      return null
    }
  }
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
  const news = createProjectNews()
  const runs = createOnItsWay<ProjectOp>(surface, changed)
  const ports = createOnItsWay<PortOp>(surface, changed)
  let refused: Partial<Record<'run' | 'port', { spaceId: string; message: string }>> = {}
  /** The port last asked for, whatever became of it. */
  let asked: number | null | undefined
  /** The computer on show, as last seen. */
  let shown: string | null = null

  /** Takes in the answer. Of a computer that is no longer on show nothing is kept or said. */
  function answer(kind: 'run' | 'port', spaceId: string, message: string | null, said = false): void {
    if (message !== null && shown === spaceId) {
      refused[kind] = { spaceId, message }
      if (!said) tell(spaceId, { text: message, failed: true })
    }
    changed()
  }

  const refusalOf = (kind: 'run' | 'port', spaceId: string): string | null =>
    refused[kind]?.spaceId === spaceId ? refused[kind].message : null

  return {
    async run(space: Space, { op, workspaceId }: ProjectButton): Promise<void> {
      const spaceId = space.id
      if (runs.op(spaceId)) return
      refused = {}
      const cancelling = op === 'cancel' && space.project?.job
      if (cancelling) news.cancelSent(spaceId, cancelling.startedAt)
      let held: Told | null = null
      const why = await runs.send(
        spaceId,
        op,
        () => personRequest(surface.request, 'project.run', { spaceId, op, workspaceId }),
        (ok) => {
          held = cancelling ? news.cancelAnswered(spaceId, ok) : null
          if (held) tell(spaceId, held)
        }
      )
      // What the job achieved is the news then, not that it could not be cancelled.
      answer('run', spaceId, why, held !== null)
    },
    /** Lets the computer open this port on the Mac, or none with null. */
    async port(space: Space, port: number | null): Promise<void> {
      const spaceId = space.id
      if (ports.op(spaceId)) return
      refused = {}
      asked = port
      const why = await ports.send(spaceId, port === null ? 'stop' : 'allow', () =>
        personRequest(surface.request, 'project.port', { spaceId, port })
      )
      answer('port', spaceId, why)
    },
    /** Call as each draw begins, with the computer on show or null for none. */
    see(space: Space | null): void {
      runs.see()
      ports.see()
      const id = space?.id ?? null
      if (id !== shown) refused = {}
      // It came about all the same, as after an answer that took too long.
      if (space?.project && space.project.port === asked) delete refused.port
      shown = id
      const told = news.watch(space, surface.locale, Date.now())
      if (told) tell(space!.id, told)
    },
    pending: runs.op,
    pendingPort: ports.op,
    refusal: (spaceId: string): string | null => refusalOf('run', spaceId),
    portRefusal: (spaceId: string): string | null => refusalOf('port', spaceId),
    /** The person has pressed something since. */
    forgetRefusal(): void {
      refused = {}
    }
  }
}
