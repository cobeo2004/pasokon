// The tab's top: the Space's name and status, and the four menus.

import type { Space } from '../../../protocol.ts'
import { el, setText } from '../../view/elements/el.ts'
import type { createMenu, MenuItem } from '../../view/elements/menu.ts'
import { titleModel } from './toolbar-model.ts'

type Menu = ReturnType<typeof createMenu>

/** `more` is the More menu's element, which fills and opens itself. */
export function createToolbar({
  project,
  clipboard,
  sendKeys,
  more
}: {
  project: Menu
  clipboard: Menu
  sendKeys: Menu
  more: HTMLElement
}) {
  const name = el('h1', { class: 'pk-tab-name', tabIndex: -1 })
  const status = el('p', { class: 'pk-tab-status' })
  const element = el(
    'header',
    { class: 'pk-tab-bar', hidden: true },
    el('div', { class: 'pk-tab-title' }, name, status),
    el('div', { class: 'pk-tab-menus' }, project.element, clipboard.element, sendKeys.element, more)
  )
  let shownId: string | null = null

  /** A menu with no items has no button. */
  function place(menu: Menu, items: MenuItem[], sameSpace: boolean): void {
    // Nor does a menu opened for another computer stay open.
    if (!items.length || !sameSpace) {
      const had = menu.element.contains(element.ownerDocument.activeElement)
      menu.close()
      // Never on to another menu's button. For another computer the page places it.
      if (had && sameSpace) name.focus()
    }
    menu.element.hidden = !items.length
    menu.update(items)
  }

  return {
    element,
    name,
    update(space: Space | null, items: { project: MenuItem[]; clipboard: MenuItem[]; sendKeys: MenuItem[] }): void {
      const sameSpace = (space?.id ?? null) === shownId
      shownId = space?.id ?? null
      element.hidden = !space
      const title = space && titleModel(space)
      setText(name, title?.name ?? '')
      name.title = title?.name ?? ''
      setText(status, title?.status ?? '')
      status.dataset.tone = title?.tone ?? ''
      place(project, items.project, sameSpace)
      place(clipboard, items.clipboard, sameSpace)
      place(sendKeys, items.sendKeys, sameSpace)
    }
  }
}
