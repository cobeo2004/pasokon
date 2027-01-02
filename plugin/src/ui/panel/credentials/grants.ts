// The approvals for this session that are in force, and Revoke all. No question is asked first:
// revoking takes a leave away and gives none.

import { fail } from '../../core/result.ts'
import { el, setText } from '../../view/elements/el.ts'
import { timerOn } from '../../view/elements/timer.ts'
import type { Surface } from '../../view/surface/surface.ts'
import { UNANSWERED } from '../../view/words.ts'
import { pressButton, turnOff } from '../controls/press-button.ts'
import * as words from './words.ts'

/** A zero that is first seen this long after the answer is taken for another's doing. */
const LATE_MS = 10_000

export function createGrants(
  surface: Surface,
  { say, rest, changed }: {
    say: (text: string) => void
    /** Gives the view's heading a focus that nothing has. */
    rest: () => void
    /** The view is to draw again. */
    changed: () => void
  }
) {
  const text = el('p', { class: 'pk-muted pk-grants-text' })
  const revoke = pressButton(words.REVOKE_ALL, { target: () => 'revoke', run: () => void send() })
  const error = el('p', { class: 'pk-error pk-grants-error', hidden: true })
  const element = el('div', { class: 'pk-grants', hidden: true }, text, el('div', { class: 'pk-actions' }, revoke), error)
  const setTimer = timerOn(surface.document.defaultView!)
  let pending = false
  let why = ''
  /** From an answer that was taken until none are seen in force: ends its timer. */
  let awaited: (() => void) | null = null

  const inForce = () => surface.store.snapshot?.vault?.grants ?? 0

  /** Says it once the Snapshot agrees: the answer and the Snapshot come in either order. */
  function confirmGone(): void {
    if (!awaited || inForce() > 0) return
    awaited()
    awaited = null
    say(words.REVOKED)
    rest()
  }

  async function send(): Promise<void> {
    if (pending || surface.store.lost) return
    pending = true
    why = ''
    changed()
    const result = await surface.request('credential.revoke').catch(() => fail('backend_failed', UNANSWERED))
    pending = false
    if (result.ok) {
      awaited?.()
      awaited = setTimer(() => (awaited = null), LATE_MS)
    } else {
      why = result.error.message
      say(why)
    }
    changed()
    confirmGone()
  }

  return {
    element,
    update(): void {
      const count = inForce()
      element.hidden = count === 0
      setText(text, words.grantsText(count))
      setText(revoke, pending ? words.REVOKING : words.REVOKE_ALL)
      turnOff(revoke, pending || surface.store.lost)
      error.hidden = !why
      setText(error, why)
      confirmGone()
    },
    /** The view closed. */
    reset(): void {
      why = ''
    }
  }
}
