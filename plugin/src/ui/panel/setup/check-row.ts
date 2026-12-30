// One health check: its status in words, what is wrong and the way to fix it. Kept by check id, so a
// Snapshot writes only what has changed.

import type { CheckId } from '../../../protocol.ts'
import { el, setText } from '../../view/elements/el.ts'
import { pressButton, turnOff } from '../controls/press-button.ts'
import type { SetupRow } from './setup-model.ts'

export function createCheckRow(id: CheckId, { copy, run }: { copy: () => void; run: () => void }) {
  const titleId = `pk-check-${id}`
  const word = el('span', { class: 'pk-check-word' })
  const title = el('span', { class: 'pk-check-title', id: titleId })
  const detail = el('p', { class: 'pk-check-detail' })
  const command = el('code', { class: 'pk-command' })
  /** What the button on this row does now. */
  let key = ''
  const copyButton = pressButton('Copy', { target: () => key, run: copy })
  const actionButton = pressButton('', { target: () => key, run })
  // Which row a button belongs to, for someone who hears only the button.
  for (const button of [copyButton, actionButton]) button.setAttribute('aria-describedby', titleId)
  const commandBox = el('div', { class: 'pk-fix' }, command, copyButton)
  const bar = el('progress', { max: 1, 'aria-labelledby': titleId })
  const percent = el('span', { class: 'pk-percent' })
  const progress = el('div', { class: 'pk-progress' }, bar, percent)
  const refused = el('p', { class: 'pk-error pk-refused' })
  const element = el(
    'li',
    { class: 'pk-check', 'data-id': id },
    el('p', { class: 'pk-check-line' }, word, title),
    detail,
    commandBox,
    actionButton,
    progress,
    refused
  )

  function update(row: SetupRow): void {
    element.classList.toggle('pk-check--muted', row.muted)
    setText(word, row.word)
    setText(title, row.title)
    detail.hidden = !row.detail
    setText(detail, row.detail ?? '')
    const { fix } = row
    commandBox.hidden = fix?.kind !== 'command'
    actionButton.hidden = fix?.kind !== 'action'
    if (fix?.kind === 'command') {
      key = `command ${fix.command}`
      setText(command, fix.command)
      setText(copyButton, fix.label)
      turnOff(copyButton, fix.disabled)
    } else if (fix) {
      key = `action ${fix.label}`
      setText(actionButton, fix.label)
      turnOff(actionButton, fix.disabled)
    }
    progress.hidden = !row.progress
    const done = row.progress?.percent ?? null
    // A bar without a value moves to and fro.
    if (done === null) bar.removeAttribute('value')
    else if (bar.getAttribute('value') !== String(done / 100)) bar.setAttribute('value', String(done / 100))
    percent.hidden = done === null
    setText(percent, done === null ? '' : `${done}%`)
    refused.hidden = !row.refused
    setText(refused, row.refused ?? '')
  }

  return { element, update }
}
