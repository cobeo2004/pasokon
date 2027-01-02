// The "no room" list: why a start was refused, what can be stopped to make room, and how to try again
// (plan section 8). Pure.

import type { ErrorCode, Failure, Result, Snapshot, Space } from '../../../protocol.ts'
import { byNameThenId } from '../../core/state/space-order.ts'
import type { SpaceRun } from '../../view/screen/screen.ts'
import { CONNECT_AGAIN, leaseText, RESET, RESTART, RESUME, START, STOP, SUSPEND } from '../../view/words.ts'

/** What can be asked of a computer and refused for room. */
export type RoomOp = Extract<SpaceRun, 'start' | 'resume' | 'restart' | 'reset'>

/** What the button that tries again reads. Reset asks its question first, so it ends in …. */
const AGAIN: Record<RoomOp, (name: string) => string> = {
  start: (name) => `${START} ${name}`,
  resume: (name) => `${RESUME} ${name}`,
  restart: (name) => `${RESTART} ${name}`,
  reset: (name) => `${RESET} ${name}…`
}

export const isRoomOp = (op: SpaceRun): op is RoomOp => Object.hasOwn(AGAIN, op)

/** What was asked for. */
export type Asked =
  | { kind: 'run'; spaceId: string; op: RoomOp }
  | { kind: 'start-one'; workspace: { id: string; name: string }; again: () => Promise<Result<unknown>> }
  | { kind: 'form' }

/**
 * What to offer where `asked` was refused: what brings the computer up as it is now. Reset erases it,
 * which nothing else stands for, so it stays Reset.
 */
export function offeredOp(
  asked: RoomOp,
  status: Space['status']['kind'] | undefined,
  backend: Space['backend'] | undefined
): RoomOp {
  if (asked === 'reset') return asked
  // A remote computer is only ever connected to, which a start asks for.
  if (backend === 'remote') return 'start'
  if (status === 'stopped') return 'start'
  if (status === 'suspended') return 'resume'
  return status === 'failed' ? 'restart' : asked
}

export type Refusal = Asked & { error: Failure }

export type RoomRow = {
  id: string
  name: string
  /** Who is using it, or null when nobody is. */
  who: string | null
  act: 'suspend' | 'stop'
  label: string
  disabled: boolean
  failure: string | null
}

export type NoRoomModel = {
  heading: string
  /** Over the rows. */
  lead: string | null
  rows: RoomRow[]
  /** Under the rows. */
  tail: string | null
  repeat: { label: string; disabled: boolean; refused: string | null } | null
  note: string | null
  close: { disabled: boolean }
}

export const isRoomError = (code: ErrorCode): boolean => code === 'space_limit_reached' || code === 'not_enough_memory'

/**
 * True when what was refused no longer needs room made for it. Restart and Reset can be refused to a
 * computer that runs, so running settles those only once it has been seen not to: `down`.
 */
export function overtaken(refusal: Refusal, { spaces }: Snapshot, down = false): boolean {
  if (refusal.kind === 'form') return false
  if (refusal.kind === 'start-one') return spaces.some((space) => space.workspace?.id === refusal.workspace.id)
  const found = spaces.find((space) => space.id === refusal.spaceId)
  if (!found) return true
  return found.status.kind === 'running' && (refusal.op === 'start' || refusal.op === 'resume' || down)
}

export function noRoomModel({
  refusal,
  snapshot,
  lost,
  pending,
  failures,
  repeating,
  repeatRefused
}: {
  refusal: Refusal
  snapshot: Snapshot
  lost: boolean
  /** Rows whose request has not been answered. */
  pending: ReadonlySet<string>
  failures: ReadonlyMap<string, string>
  repeating: boolean
  repeatRefused: string | null
}): NoRoomModel {
  const { spaces, running, health } = snapshot
  const limit = refusal.error.code === 'space_limit_reached'
  const refused = refusal.kind === 'run' ? refusal.spaceId : null
  // A remote computer never counts. Pausing one frees a place, but only stopping one frees memory.
  const frees = (space: Space) =>
    space.backend !== 'remote' &&
    space.id !== refused &&
    (space.status.kind === 'running' || (!limit && space.status.kind === 'suspended'))

  const row = (space: Space): RoomRow => {
    const act = limit && space.can.suspend ? 'suspend' : 'stop'
    const nobody = space.lease.owner === 'agent' && !space.lease.agent
    return {
      id: space.id,
      name: space.name,
      who: nobody ? null : leaseText(space.lease),
      act,
      label: act === 'suspend' ? SUSPEND : `${STOP}…`,
      disabled: lost || pending.has(space.id),
      failure: failures.get(space.id) ?? null
    }
  }

  const own = spaces.find((space) => space.id === refused)
  const repeatLabel = () => {
    if (refusal.kind === 'form') return null
    if (refusal.kind === 'start-one') return `${START} ${refusal.workspace.name}`
    const op = offeredOp(refusal.op, own?.status.kind, own?.backend)
    return op === 'start' && own?.backend === 'remote' ? CONNECT_AGAIN : AGAIN[op](own?.name ?? '')
  }
  const label = repeatLabel()
  // Nothing is asked of a computer that is busy or gone, nor Reset of one that cannot be reset.
  const askable = refusal.kind !== 'run' || (own !== undefined && own.status.kind !== 'busy' && (refusal.op !== 'reset' || own.can.reset))
  // One that is being restarted may already hold a place, which it does not have to wait for.
  const held = own?.status.kind === 'running' || own?.status.kind === 'busy' ? 1 : 0
  const full = limit && running.count - held >= running.max

  return {
    heading: !limit
      ? refusal.error.message
      : running.max === 1
        ? '1 computer is already running.'
        : `${running.max} computers are already running.`,
    lead: limit ? null : 'Stopping one frees its memory. Its files are kept, but open apps close.',
    rows: spaces
      .filter(frees)
      .sort(byNameThenId)
      .map(row),
    tail: limit ? 'You can raise the limit in Settings → Plugins.' : null,
    repeat:
      label === null
        ? null
        : { label, disabled: lost || repeating || !askable || full || health.state !== 'ok', refused: repeatRefused },
    note: refusal.kind === 'form' ? 'Then press Create again.' : null,
    close: { disabled: lost }
  }
}
