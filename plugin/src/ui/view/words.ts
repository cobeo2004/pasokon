// Every sentence both surfaces share (ui-plan sections 4, 5, 7 and 8). Pure.

import type { Backend, Lease, Space, SpaceOp } from '../../protocol.ts'
import type { WordKey } from '../core/agent/agent-model.ts'
import type { ViewerState } from '../core/viewer/viewer.ts'

type Surface = 'panel' | 'tab'

export const TAKE_CONTROL = 'Take Control'
export const TAKING = 'Taking control…'
export const HAND_BACK = 'Hand Back'
export const HAND_BACK_TO_AGENT = 'Hand Back to Agent'
export const HANDING_BACK = 'Handing back…'
export const CANCEL = 'Cancel'
export const TAKE_HINT = 'Click to take control'
/** The strip says who has control in one line, so the rest of it is said under the picture. */
const AGENTS_WAIT = "Agents can't click or type until you hand back."
export const LEAVE_HINT = `${AGENTS_WAIT} Press Control+Option to leave the desktop.`
export const LOST = 'Lost contact with pasokon. Trying again…'
/** While health is not `ok`: its two words, and where a surface that cannot fix it says to go. */
export const CHECKING = 'Checking…'
export const NOT_READY = "pasokon isn't ready yet"
/** The same, as why an item cannot run. */
export const NOT_READY_WHY = "pasokon isn't ready"
export const FIX_IN_SIDEBAR = 'Open pasokon in the sidebar to fix it.'
export const NOTE_LABEL = 'Note for the agent (optional)'
export const EXTERNAL_CLOSES = 'This also closes the external viewer.'
/** The canvas's name for a screen reader, saying what the keyboard does there. */
export const DESKTOP_LABEL = 'Desktop'
export const DESKTOP_TAKE_LABEL = 'Desktop. Press Enter to take control'
export const DESKTOP_HELD_LABEL = 'Desktop. Press Control+Option to leave'
export const SHOW_HERE = 'Show here'
export const TRY_AGAIN = 'Try again'
export const START = 'Start'
/** What brings back a remote computer that failed. It is a start. */
export const CONNECT_AGAIN = 'Connect again'
export const STOP = 'Stop'
export const RESUME = 'Resume'
export const RESTART = 'Restart'
export const LOGS = 'Logs'
export const SUSPEND = 'Suspend'
export const RESET = 'Reset'
export const LOADING = 'Loading…'
/** As why an item cannot run: the short form of `LOST`. */
export const LOST_CONTACT = 'Lost contact'
/** What was asked of pasokon got no answer. */
export const UNANSWERED = "pasokon didn't answer. Try again."

/** The word beside the agent's pointer. It never says what was typed. */
export const AGENT_WORDS: Record<WordKey, string> = {
  click: 'Click',
  double_click: 'Double-click',
  right_click: 'Right-click',
  drag: 'Drag',
  scroll: 'Scroll',
  type: 'Typing',
  key: 'Key'
}

export const CONNECTING = 'Connecting…'

const BUSY: Record<SpaceOp, string> = {
  creating: 'Creating…',
  starting: 'Starting…',
  restarting: 'Restarting…',
  suspending: 'Suspending…',
  resuming: 'Resuming…',
  stopping: 'Stopping…',
  resetting: 'Resetting…',
  deleting: 'Deleting…'
}

/** pasokon does not start a remote computer, it connects to one, so that is what it says. */
export const busyText = (op: SpaceOp, backend: Backend): string =>
  backend === 'remote' && op === 'starting' ? CONNECTING : BUSY[op]

const KEEPS = 'Apps stay open and it still uses memory.'

/** `minutes` is the idle setting, or null when it cannot be read. */
export function idleText(minutes: number | null): string {
  const after = minutes === null ? 'a while' : `${minutes} ${minutes === 1 ? 'minute' : 'minutes'}`
  return `Paused after ${after} without use. ${KEEPS}`
}

/** What a Space that is not running says over its picture; null when it is running. */
export function statusText(
  { status, backend }: Pick<Space, 'status' | 'backend'>,
  idleMinutes: number | null
): string | null {
  switch (status.kind) {
    case 'running':
      return null
    case 'suspended':
      return status.why === 'idle' ? idleText(idleMinutes) : `Paused. ${KEEPS}`
    case 'stopped':
      return 'This computer is off. Its files are kept.'
    case 'busy':
      return busyText(status.op, backend)
    case 'failed':
      return status.message
  }
}

const TO_THE_DESKTOP = 'Connecting to the desktop…'

/** What the picture of a running Space says while the viewer is not showing it; null when it is. */
export function viewerText(viewer: ViewerState, surface: Surface): string | null {
  switch (viewer.kind) {
    case 'live':
      return null
    case 'closed':
      return TO_THE_DESKTOP
    case 'connecting':
      return viewer.stalled ? 'The picture has stopped. Reconnecting…' : TO_THE_DESKTOP
    case 'failed':
      return "Can't show the desktop right now."
    case 'ended':
      if (viewer.why === 'displaced') return surface === 'panel' ? 'Live in the full tab' : 'Live in another view'
      if (viewer.why === 'timed_out' || viewer.why === 'stream_failed') return TO_THE_DESKTOP
      return viewer.message
  }
}

export function leaseText(lease: Lease): string {
  if (lease.owner === 'agent') {
    return lease.agent ? `${lease.agent.label} is in control` : 'No agent active'
  }
  if (lease.owner === 'agent_requested_human') return `${lease.agent.label} needs you`
  if (!lease.request) return "You're in control"
  const { agentLabel, reason, waiting } = lease.request
  return waiting ? `You're in control. ${agentLabel} asked: ${reason}` : `You're in control. ${agentLabel} stopped waiting`
}

/** What a screen reader is told when the lease changes: the strip, with what the line below adds. */
export function heardText(lease: Lease): string {
  return lease.owner === 'human' && !lease.request ? `${leaseText(lease)}. ${AGENTS_WAIT}` : leaseText(lease)
}

/** A time as `locale` writes it. Throws for one no date can hold. */
export function timeText(time: number, locale: string, style: Intl.DateTimeFormatOptions): string {
  let format: Intl.DateTimeFormat
  try {
    format = new Intl.DateTimeFormat(locale, style)
  } catch {
    format = new Intl.DateTimeFormat(undefined, style) // a tag this browser does not know
  }
  return format.format(time)
}

export function waitsUntil(expiresAt: number, locale: string): string {
  return `Waits until ${timeText(expiresAt, locale, { hour: 'numeric', minute: '2-digit' })}`
}

/** What takes a computer away. A remote one is only taken out of pasokon. */
export const removeLabel = (backend: Space['backend']): 'Delete…' | 'Remove…' => (backend === 'remote' ? 'Remove…' : 'Delete…')

/** Command+V pastes the computer's own clipboard, so this says how to paste the Mac's. */
export function pasteNotice(surface: Surface): string {
  const how = surface === 'tab' ? 'use Send my clipboard' : 'open the full tab and use Send my clipboard'
  return `That pasted this computer's clipboard. To paste from your Mac, ${how}.`
}

export function confirmText(
  what: 'stop' | 'reset' | 'delete' | 'deleteOrphan',
  space?: Pick<Space, 'name' | 'backend'>
): { question: string; yes: string } {
  const name = space?.name ?? 'this computer'
  switch (what) {
    case 'stop':
      return { question: `Stop ${name}? Its files are kept, but open apps close and unsaved work is lost.`, yes: STOP }
    case 'reset':
      return { question: `Reset ${name}? Everything on it is erased and it starts fresh.`, yes: RESET }
    case 'delete':
      return space?.backend === 'remote'
        ? { question: 'This removes it from pasokon. The remote computer keeps running.', yes: 'Remove' }
        : { question: `Delete ${name}? Its files are gone for good.`, yes: 'Delete' }
    case 'deleteOrphan':
      return { question: 'Delete this leftover computer? Its files are gone for good.', yes: 'Delete' }
  }
}
