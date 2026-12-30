// What the lease strip shows and what is read out, from the Space's lease (ui-plan section 5). Pure.

import type { Space } from '../../../protocol.ts'
import { HAND_BACK, HANDING_BACK, heardText, leaseText, TAKE_CONTROL, TAKING, waitsUntil } from '../words.ts'

export type StripButton = { label: string; disabled: boolean }
export type Strip = {
  tone: 'muted' | 'warning' | 'primary'
  text: string
  reason: string | null
  waits: string | null
  take: StripButton | null
  handBack: StripButton | null
}

/** The strip to show, or null: a Space that is down, with only agents involved, has nothing to hand. */
export function stripModel({
  space,
  busy,
  locale,
  noteOpen = false,
  lost = false,
  ready = true
}: {
  space: Space | null
  busy: 'taking' | 'handing' | null
  locale: string
  /** The note box is open, so its own button is the one that says it is handing back. */
  noteOpen?: boolean
  /** Contact with pasokon is lost: the strip may be out of date, and a press cannot work. */
  lost?: boolean
  /** False while pasokon is not ready: control cannot be taken, though it can be handed back. */
  ready?: boolean
}): Strip | null {
  if (!space || (space.status.kind !== 'running' && space.lease.owner === 'agent')) return null
  const { lease } = space
  const button = (label: string, waiting: string, mine: typeof busy, cannot = false): StripButton => ({
    label: busy === mine ? waiting : label,
    disabled: busy !== null || lost || cannot
  })
  const asking = lease.owner === 'agent_requested_human' ? lease : null
  return {
    tone: lease.owner === 'human' ? 'primary' : asking ? 'warning' : 'muted',
    text: leaseText(lease),
    reason: asking?.reason ?? null,
    waits: asking ? waitsUntil(asking.expiresAt, locale) : null,
    take: lease.owner === 'human' ? null : button(TAKE_CONTROL, TAKING, 'taking', !ready),
    handBack: lease.owner === 'agent' ? null : button(HAND_BACK, noteOpen ? HAND_BACK : HANDING_BACK, 'handing')
  }
}

/**
 * What to read out now: a request at once (`urgent`), a later change of lease politely, and nothing
 * twice for one epoch. `heard` keeps the last epoch of each Space between calls.
 */
export function announcement(heard: Map<string, number>, space: Space | null): { urgent: boolean; text: string } | null {
  if (!space) return null
  const { lease } = space
  const before = heard.get(space.id)
  if (before === lease.epoch) return null
  heard.set(space.id, lease.epoch)
  if (lease.owner === 'agent_requested_human') return { urgent: true, text: `${leaseText(lease)}. ${lease.reason}` }
  return before === undefined ? null : { urgent: false, text: heardText(lease) }
}
