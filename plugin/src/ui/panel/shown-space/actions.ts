// Under the shown Space's picture: Open Full Tab, the More menu, its questions and what failed.

import type { Space } from '../../../protocol.ts'
import { el } from '../../view/elements/el.ts'
import { createSpaceMenu } from '../../view/space/space-menu.ts'
import type { Surface } from '../../view/surface.ts'

export function createActions(surface: Surface) {
  const openTab = el('button', { type: 'button', class: 'pk-button pk-open-tab' }, 'Open Full Tab')
  const more = createSpaceMenu(surface, { remove: true })
  const element = el(
    'div',
    { class: 'pk-actions-box' },
    el('div', { class: 'pk-bar' }, openTab, more.menu),
    more.question,
    more.failure
  )

  /** The Space on show, or null while none is. */
  let space: Space | null = null

  openTab.addEventListener('click', () => {
    if (space && !surface.store.lost) void more.press(space.id, surface.request('tab.open', { spaceId: space.id }))
  })

  return {
    element,
    update(next: Space | null): void {
      space = next
      openTab.setAttribute('aria-disabled', String(surface.store.lost))
      more.update(next)
    }
  }
}
