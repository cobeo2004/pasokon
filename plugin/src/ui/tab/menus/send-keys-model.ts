// The Send keys items for one computer (ui-plan section 5). Pure.

import type { InputEvent, Space } from '../../../protocol.ts'
import { sendKeysFor } from '../../core/input/send-keys.ts'
import { whyNot } from './reason.ts'

export type SendKeyItem = { id: string; label: string; disabled: string | null; events: InputEvent[] }

export function sendKeyItems(space: Space | null, flags: { controlling: boolean; lost: boolean }): SendKeyItem[] {
  if (!space) return []
  const disabled = whyNot(flags)
  return sendKeysFor(space.guest).map(({ label, events }) => ({ id: `send-keys-${label}`, label, disabled, events }))
}
