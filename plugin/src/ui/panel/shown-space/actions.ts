// Under the shown Space's picture: Open Full Tab, the More menu, its questions and what failed.

import type { Space } from '../../../protocol.ts'
import { el } from '../../view/elements/el.ts'
import { onPress } from '../../view/elements/press.ts'
import type { Refused } from '../../view/screen/screen.ts'
import { createSpaceMenu } from '../../view/space/space-menu.ts'
import type { Surface } from '../../view/surface/surface.ts'

export function createActions(
  surface: Surface,
  { rest, onRefused, onLogs }: { rest: () => void; onRefused: Refused; onLogs: (spaceId: string) => void }
) {
  const openTab = el('button', { type: 'button', class: 'pk-button pk-open-tab' }, 'Open Full Tab')
  const more = createSpaceMenu(surface, { remove: true, rest, onRefused, onLogs })
  const element = el(
    'div',
    { class: 'pk-actions-box' },
    el('div', { class: 'pk-bar' }, openTab, more.menu),
    more.question,
    more.failure
  )

  /** The Space on show, or null while none is. */
  let space: Space | null = null

  onPress(
    openTab,
    () => space?.id ?? null,
    (spaceId) => {
      if (!surface.store.lost) void more.press(spaceId, surface.request('tab.open', { spaceId }))
    }
  )

  return {
    element,
    update(next: Space | null): void {
      space = next
      openTab.setAttribute('aria-disabled', String(surface.store.lost))
      more.update(next)
    }
  }
}
