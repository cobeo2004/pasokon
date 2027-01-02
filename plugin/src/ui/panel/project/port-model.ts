// The port a computer may open on this Mac: what the field may hold, its sentences and its one
// button. Pure.

import type { Space } from '../../../protocol.ts'
import type { PortOp } from '../../view/project/project-requests.ts'

export const PORT_LABEL = 'Port on this Mac'
export const PORT_WRONG = 'Enter a number from 1024 to 49151.'
export const ALLOW = 'Allow'
export const STOP_ALLOWING = 'Stop allowing'

/** A whole number from 1024 to 49151, or null. */
export function portOf(text: string): number | null {
  const typed = text.trim()
  const port = /^\d+$/.test(typed) ? Number(typed) : NaN
  return port >= 1024 && port <= 49151 ? port : null
}

/** What allowing the field's port would do. */
export function portHint(text: string): string {
  const port = portOf(text)
  return `Lets this computer open ${port === null ? 'one port' : `localhost:${port}`} on your Mac. Nothing else on your Mac.`
}

export type PortModel = {
  /** What is said while a port is allowed; null while none is, and the field shows. */
  on: string | null
  /** The label of the one button on show. */
  label: string
  off: boolean
  /** What the field holds until the person types. */
  preview: string
}

/** Null for a computer that has no port to open: not Docker, or nothing known of its project. */
export function portModel({
  space,
  lost,
  ready,
  pending
}: {
  space: Space
  lost: boolean
  ready: boolean
  pending: PortOp | null
}): PortModel | null {
  const { backend, project } = space
  if (backend !== 'docker' || !project) return null
  const { port, manifest } = project
  const label =
    port === null ? (pending === 'allow' ? 'Allowing…' : ALLOW) : pending === 'stop' ? 'Stopping…' : STOP_ALLOWING
  return {
    on: port === null ? null : `This computer can open localhost:${port} on your Mac.`,
    label,
    // It stays on while the person has control.
    off: pending !== null || lost || !ready,
    preview: manifest?.kind === 'ok' && manifest.previewPort !== null ? String(manifest.previewPort) : ''
  }
}
