// What lies over the picture, when a press takes control, and what a wheel turn sends. Pure.

import type { Snapshot, Space, SpaceStatus } from '../../../protocol.ts'
import type { ViewerState } from '../../core/viewer/viewer-client.ts'
import {
  busyText,
  CHECKING,
  FIX_IN_SIDEBAR,
  LOGS,
  LOST,
  NOT_READY,
  RESTART,
  RESUME,
  SHOW_HERE,
  START,
  statusText,
  STOP,
  TRY_AGAIN,
  viewerText
} from '../words.ts'

export type Run = 'resume' | 'stop' | 'start' | 'restart'
export type ActionId = Run | 'showHere' | 'tryAgain' | 'logs'
export type Action = { id: ActionId; label: string; disabled: boolean }
/** Whether pasokon can run computers at all, or null before the first Snapshot. */
export type Health = Snapshot['health']['state'] | null

const LABELS: Record<ActionId, string> = {
  showHere: SHOW_HERE,
  tryAgain: TRY_AGAIN,
  resume: RESUME,
  stop: STOP,
  start: START,
  restart: RESTART,
  logs: LOGS
}
const PENDING: Record<Run, string> = {
  resume: busyText('resuming'),
  stop: busyText('stopping'),
  start: busyText('starting'),
  restart: busyText('restarting')
}
/** What lies over the picture. `text` is null when there is a live picture and nothing to say. */
export function pictureModel({
  space,
  viewer,
  lost,
  health,
  kind,
  idleMinutes,
  pending,
  hasLogs
}: {
  space: Space | null
  viewer: ViewerState
  lost: boolean
  health: Health
  kind: 'panel' | 'tab'
  idleMinutes: number | null
  /** The button whose request has not been answered. */
  pending: Run | null
  hasLogs: boolean
}): { text: string | null; detail: string | null; actions: Action[] } {
  const say = (text: string | null, ids: ActionId[] = [], detail: string | null = null) => ({
    text,
    detail,
    actions: ids.map((id) => ({ id, label: id === pending ? PENDING[pending] : LABELS[id], disabled: pending !== null }))
  })
  if (lost) return say(LOST)
  if (!space) return say(null)
  if (health === 'blocked') return say(NOT_READY, [], FIX_IN_SIDEBAR)
  if (health === 'checking') return say(CHECKING)
  const status = statusText(space.status, idleMinutes)
  if (status !== null) return say(status, statusActions(space.status, hasLogs))
  const text = viewerText(viewer, kind)
  if (viewer.kind === 'failed') return say(text, ['tryAgain'], viewer.message)
  if (viewer.kind === 'ended' && viewer.why === 'displaced') return say(text, ['showHere'])
  return say(text)
}

function statusActions(status: SpaceStatus, hasLogs: boolean): ActionId[] {
  if (status.kind === 'suspended') return ['resume', 'stop']
  if (status.kind === 'stopped') return ['start']
  if (status.kind === 'failed') return hasLogs ? ['restart', 'logs'] : ['restart']
  return []
}

/** True when a click or Enter on the canvas takes control: only of a live picture someone else holds. */
export function canTake({
  space,
  viewer,
  lost,
  health,
  busy
}: {
  space: Space | null
  viewer: ViewerState
  lost: boolean
  health: Health
  busy: 'taking' | 'handing' | null
}): boolean {
  return !lost && health === 'ok' && busy === null && viewer.kind === 'live' && space?.status.kind === 'running' && space.lease.owner !== 'human'
}

/** A wheel's movement in CSS pixels, down and right positive, as `WheelEvent` has it. */
export function scrollDelta({ deltaX, deltaY, deltaMode }: { deltaX: number; deltaY: number; deltaMode: number }) {
  const unit = deltaMode === 1 ? 16 : deltaMode === 2 ? 800 : 1
  return { dx: deltaX * unit, dy: deltaY * unit }
}
