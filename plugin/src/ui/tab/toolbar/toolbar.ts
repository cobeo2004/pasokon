// The tab's top line: the Space's name and status on the left, the menus on the right.

import type { Space } from '../../../protocol.ts'
import { el, setText } from '../../view/elements/el.ts'
import type { createMenu, MenuItem } from '../../view/elements/menu.ts'
import type { Arranged } from './layout.ts'
import { titleModel } from './toolbar-model.ts'

type Menu = ReturnType<typeof createMenu>

/** `more` is the More menu's element, which fills and opens itself. */
export function createToolbar({ clipboard, sendKeys, more }: { clipboard: Menu; sendKeys: Menu; more: HTMLElement }) {
  const name = el('h1', { class: 'pk-tab-name' })
  const status = el('p', { class: 'pk-tab-status' })
  const element = el(
    'header',
    { class: 'pk-tab-bar', hidden: true },
    name,
    status,
    el('div', { class: 'pk-tab-menus' }, clipboard.element, sendKeys.element, more)
  )
  let shownId: string | null = null

  function place(menu: Menu, items: MenuItem[] | null, sameSpace: boolean): void {
    // A menu for another computer, or one whose items have moved into More, does not stay open.
    if (menu.button.getAttribute('aria-expanded') === 'true' && (!items || !sameSpace)) {
      const had = menu.element.contains(element.ownerDocument.activeElement)
      menu.close()
      if (had) (items ? menu.button : (more.children[0] as HTMLElement)).focus()
    }
    menu.element.hidden = !items
    menu.update(items ?? [])
  }

  return {
    element,
    update(space: Space | null, arranged: Arranged): void {
      const sameSpace = (space?.id ?? null) === shownId
      shownId = space?.id ?? null
      element.hidden = !space
      const title = space && titleModel(space)
      setText(name, title?.name ?? '')
      name.title = title?.name ?? ''
      setText(status, title?.status ?? '')
      status.dataset.tone = title?.tone ?? ''
      place(clipboard, space ? arranged.clipboard : null, sameSpace)
      place(sendKeys, space ? arranged.sendKeys : null, sameSpace)
    }
  }
}
