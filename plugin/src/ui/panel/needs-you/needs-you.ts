// The row above everything: another Space's agent is waiting for the person.

import { el, setText } from '../../view/elements/el.ts'
import type { NeedsYou } from './needs-you-model.ts'

export function createNeedsYou(onShow: (spaceId: string) => void) {
  const name = el('span', { class: 'pk-needs-name pk-cut' })
  const show = el('button', { type: 'button', class: 'pk-button' }, 'Show')
  const element = el(
    'div',
    { class: 'pk-needs', hidden: true },
    el('p', { class: 'pk-needs-text' }, name, el('span', { class: 'pk-needs-rest' }, ' needs you')),
    show
  )
  let spaceId: string | null = null

  show.addEventListener('click', () => {
    if (spaceId !== null) onShow(spaceId)
  })

  return {
    element,
    update(model: NeedsYou | null): void {
      spaceId = model?.spaceId ?? null
      element.hidden = !model
      setText(name, model?.name ?? '')
      name.title = model?.name ?? ''
    }
  }
}
