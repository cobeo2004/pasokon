// The Clipboard items and what each answer is called (ui-plan section 7). Only the size of the text
// ever reaches the page. Pure.

import type { Result, Space } from '../../../protocol.ts'
import { LOST_CONTACT } from '../../view/words.ts'
import { whyNot, type Reach } from './reason.ts'

export type ClipboardOp = 'send' | 'fetch'
export type ClipboardItem = { id: string; op: ClipboardOp; label: string; disabled: string | null }

const WORKING = 'Working…'
const ITEMS: Record<ClipboardOp, { label: string; done: string; empty: string }> = {
  send: {
    label: 'Send my clipboard to this computer',
    done: "Sent. It stays on that computer's clipboard after you hand back.",
    empty: 'Your clipboard has no text'
  },
  fetch: {
    label: "Copy this computer's clipboard to my Mac",
    done: 'Copied',
    empty: "That computer's clipboard has no text"
  }
}

export function clipboardItems(
  space: Space | null,
  { working, ...reach }: Reach & { working: boolean }
): ClipboardItem[] {
  if (!space?.can.clipboard) return []
  const why = whyNot({ ...reach, holds: space.lease.owner === 'human' })
  const disabled = why === LOST_CONTACT || !reach.ready || !working ? why : WORKING
  return (['send', 'fetch'] as const).map((op) => ({ id: `clipboard-${op}`, op, label: ITEMS[op].label, disabled }))
}

export function clipboardOutcome(op: ClipboardOp, result: Result<{ bytes: number }>): { text: string; failed: boolean } {
  if (result.ok) return { text: result.value.bytes === 0 ? ITEMS[op].empty : ITEMS[op].done, failed: false }
  return { text: result.error.code === 'too_large' ? "That's over 1 MB" : result.error.message, failed: true }
}
