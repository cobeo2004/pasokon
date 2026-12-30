// One left-over computer and what can be done with it. Kept by runtime id.

import { el, setText } from '../../view/elements/el.ts'
import { pressButton, turnOff } from '../controls/press-button.ts'
import type { OrphanRow } from './left-over-model.ts'

let made = 0

export function createOrphanRow(press: {
  reattach: () => void
  stop: (button: HTMLButtonElement) => void
  remove: (button: HTMLButtonElement) => void
}) {
  const id = `pk-orphan-${++made}`
  const label = el('p', { class: 'pk-orphan-label', id })
  const facts = el('p', { class: 'pk-orphan-facts pk-muted' })
  /** What the row's buttons stand for now. */
  let key = ''
  const target = () => key
  const reattach = pressButton('Re-attach', { target, run: press.reattach })
  const stop: HTMLButtonElement = pressButton('Stop', { target, run: () => press.stop(stop) })
  const remove: HTMLButtonElement = pressButton('Delete…', { target, run: () => press.remove(remove) })
  // Which computer a button is for, for someone who hears only the button.
  for (const button of [reattach, stop, remove]) button.setAttribute('aria-describedby', id)
  const refused = el('p', { class: 'pk-error pk-refused' })
  const element = el(
    'li',
    { class: 'pk-orphan' },
    label,
    facts,
    el('div', { class: 'pk-actions' }, reattach, stop, remove),
    refused
  )

  function update(row: OrphanRow): void {
    key = `${row.label}\n${row.facts}`
    setText(label, row.label)
    setText(facts, row.facts)
    stop.hidden = !row.stop
    turnOff(reattach, row.disabled)
    turnOff(stop, row.stop?.disabled ?? true)
    turnOff(remove, row.disabled)
    refused.hidden = !row.refused
    setText(refused, row.refused ?? '')
  }

  return { element, update }
}
