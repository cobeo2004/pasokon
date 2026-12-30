// The "no room" list: why a start was refused, what can be stopped to make room, and how to try again
// (plan section 8). Pure.

import type { ErrorCode, Failure, Snapshot, Space } from '../../../protocol.ts'
import { leaseText, RESUME, START } from '../../view/words.ts'

/** What was asked for. */
export type Asked =
  | { kind: 'run'; spaceId: string; op: 'start' | 'resume' }
  | { kind: 'start-one'; workspace: { id: string; name: string }; again: () => Promise<boolean> }
  | { kind: 'form' }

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

/** True when what was refused no longer needs room made for it. */
export function overtaken(refusal: Refusal, { spaces }: Snapshot): boolean {
  if (refusal.kind === 'form') return false
  if (refusal.kind === 'start-one') return spaces.some((space) => space.workspace?.id === refusal.workspace.id)
  const found = spaces.find((space) => space.id === refusal.spaceId)
  return !found || found.status.kind === 'running'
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
      label: act === 'suspend' ? 'Suspend' : 'Stop…',
      disabled: lost || pending.has(space.id),
      failure: failures.get(space.id) ?? null
    }
  }

  const repeatLabel = () => {
    if (refusal.kind === 'form') return null
    if (refusal.kind === 'start-one') return `${START} ${refusal.workspace.name}`
    const name = spaces.find((space) => space.id === refusal.spaceId)?.name ?? ''
    return `${refusal.op === 'start' ? START : RESUME} ${name}`
  }
  const label = repeatLabel()
  const full = limit && running.count >= running.max

  return {
    heading: !limit
      ? refusal.error.message
      : running.max === 1
        ? '1 computer is already running.'
        : `${running.max} computers are already running.`,
    lead: limit ? null : 'Stopping one frees its memory. Its files are kept, but open apps close.',
    rows: spaces
      .filter(frees)
      .sort((a, b) => a.name.localeCompare(b.name) || (a.id < b.id ? -1 : 1))
      .map(row),
    tail: limit ? 'You can raise the limit in Settings → Plugins.' : null,
    repeat:
      label === null
        ? null
        : { label, disabled: lost || repeating || full || health.state !== 'ok', refused: repeatRefused },
    note: refusal.kind === 'form' ? 'Then press Create again.' : null,
    close: { disabled: lost }
  }
}
