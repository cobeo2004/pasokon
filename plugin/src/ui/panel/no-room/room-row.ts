// One computer that could be paused or stopped to make room. Kept by Space id.

import { el, setText } from '../../view/elements/el.ts'
import { pressButton, turnOff } from '../controls/press-button.ts'
import type { RoomRow } from './no-room-model.ts'

export function createRoomRow(id: string, run: (act: RoomRow['act'], button: HTMLButtonElement) => void, rest: () => void) {
  const name = el('span', { class: 'pk-room-name pk-cut' })
  const who = el('span', { class: 'pk-room-who pk-muted' })
  /** What the button does now, and to a computer that whom is using. */
  let key = ''
  let act: RoomRow['act']
  const button: HTMLButtonElement = pressButton('', { target: () => key, run: () => run(act, button) })
  const failure = el('p', { class: 'pk-error pk-refused' })
  const element = el(
    'li',
    { class: 'pk-room-row', 'data-id': id },
    el('div', { class: 'pk-room-line' }, el('div', { class: 'pk-room-words' }, name, who), button),
    failure
  )

  function update(row: RoomRow): void {
    act = row.act
    key = `${row.act} ${row.who ?? ''}`
    setText(name, row.name)
    name.title = row.name
    who.hidden = !row.who
    setText(who, row.who ?? '')
    // A key meant for what it did would now do the other.
    const turned = button.textContent !== row.label && button === button.ownerDocument.activeElement
    setText(button, row.label)
    if (turned) rest()
    // Which computer the button is for, for someone who hears only the button.
    button.setAttribute('aria-label', `${row.label.replace('…', '')} ${row.name}`)
    turnOff(button, row.disabled)
    failure.hidden = !row.failure
    setText(failure, row.failure ?? '')
  }

  return { element, update }
}
