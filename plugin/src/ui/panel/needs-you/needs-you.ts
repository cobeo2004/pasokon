// The row above everything: another Space's agent is waiting for the person.

import { el, setText } from '../../view/elements/el.ts'
import { onPress } from '../../view/elements/press.ts'
import { trimToFit } from './trim-to-fit.ts'
import { needsYouNews, type NeedsYou } from './needs-you-model.ts'

export function createNeedsYou(onShow: (spaceId: string) => void) {
  const name = el('span', { class: 'pk-needs-name pk-cut' })
  const show = el('button', { type: 'button', class: 'pk-button' }, 'Show')
  const element = el(
    'div',
    { class: 'pk-needs', hidden: true },
    el('p', { class: 'pk-needs-text' }, name, el('span', { class: 'pk-needs-rest' }, ' needs you')),
    show
  )
  // Apart from the row: a live region that appears with its text is not announced.
  const live = el('div', { class: 'pk-sr', 'aria-live': 'polite' })
  let spaceId: string | null = null
  // The room for the name is the row's, which changes with the panel's width.
  new ResizeObserver(() => trimToFit(name)).observe(element)

  onPress(show, () => spaceId, onShow)

  return {
    element,
    live,
    update(model: NeedsYou | null): void {
      const news = needsYouNews(spaceId, model)
      // A new node each time, so the same words are read out again.
      if (news) live.replaceChildren(element.ownerDocument.createTextNode(news))
      else if (!model) live.replaceChildren()
      spaceId = model?.spaceId ?? null
      element.hidden = !model
      setText(name, model?.name ?? '')
      if (name.title !== (model?.name ?? '')) {
        name.title = model?.name ?? ''
        trimToFit(name)
      }
    }
  }
}
