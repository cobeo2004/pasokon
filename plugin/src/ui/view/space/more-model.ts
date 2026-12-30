// The More menu's items: which there are, and why one cannot run now (ui-plan section 8). Pure.

import type { Space, SpaceStatus } from '../../../protocol.ts'
import { busyText, LOGS, NOT_READY_WHY, RESTART, RESUME, STOP } from '../words.ts'

export type MoreId = 'external' | 'logs' | 'restart' | 'suspend' | 'resume' | 'stop' | 'reset' | 'delete'
export type MoreItem = { id: MoreId; label: string; detail: string | null; disabled: string | null }

/** How far the external viewer's address has got. */
export type External = { kind: 'preparing' } | { kind: 'ready' } | { kind: 'failed'; message: string }

const NOT_RUNNING = 'It is not running'
const PREPARING = 'Preparing…'
const LOST_CONTACT = 'Lost contact'
const EXTERNAL_DETAIL = 'Closes when you hand back. Open it again to watch.'

/** The statuses each can run in, as the buttons over the picture have it. A busy Space runs none. */
const RUNS_IN: Record<Exclude<MoreId, 'logs'>, readonly SpaceStatus['kind'][]> = {
  external: ['running'],
  restart: ['running', 'failed'],
  suspend: ['running'],
  resume: ['suspended'],
  stop: ['running', 'suspended'],
  reset: ['running', 'suspended', 'stopped', 'failed'],
  delete: ['running', 'suspended', 'stopped', 'failed']
}

/**
 * `remove: false` leaves Delete out, for a surface that offers it somewhere else. `onLogs` is given by
 * a surface that can show the logs; without it there is no such item. While contact with pasokon is
 * `lost`, or pasokon is not `ready`, a press cannot work, so no item can run.
 */
export function moreItems(
  space: Space,
  external: External,
  {
    remove = true,
    lost = false,
    ready = true,
    onLogs
  }: { remove?: boolean; lost?: boolean; ready?: boolean; onLogs?: (spaceId: string) => void } = {}
): MoreItem[] {
  const { status, can } = space
  const refusal = (id: Exclude<MoreId, 'logs'>) =>
    status.kind === 'busy' ? busyText(status.op) : RUNS_IN[id].includes(status.kind) ? null : NOT_RUNNING
  const item = (id: Exclude<MoreId, 'logs'>, label: string): MoreItem => ({ id, label, detail: null, disabled: refusal(id) })

  const items: MoreItem[] = []
  if (can.externalViewer) {
    const waiting = external.kind === 'ready' ? null : external.kind === 'failed' ? external.message : PREPARING
    items.push({
      ...item('external', 'Open External Viewer'),
      detail: EXTERNAL_DETAIL,
      disabled: refusal('external') ?? waiting
    })
  }
  // Logs are not read from the desktop, so they can be asked for in every status.
  if (onLogs) items.push({ id: 'logs', label: LOGS, detail: null, disabled: null })
  items.push(item('restart', RESTART))
  // A paused Space keeps Resume whatever `can.suspend` says: it has to be able to come back.
  if (status.kind === 'suspended') items.push(item('resume', RESUME))
  else if (can.suspend) items.push(item('suspend', 'Suspend'))
  items.push(item('stop', `${STOP}…`))
  if (can.reset) items.push(item('reset', 'Reset…'))
  if (remove) items.push(item('delete', space.backend === 'remote' ? 'Remove…' : 'Delete…'))
  const none = lost ? LOST_CONTACT : ready ? null : NOT_READY_WHY
  return none ? items.map((found) => ({ ...found, disabled: none })) : items
}
