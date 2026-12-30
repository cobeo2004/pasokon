// The computers list. Rows are kept by Space id, so a Snapshot changes only what it has to.

import { el, setChildren, setText } from '../../view/elements/el.ts'
import type { ComputerRow, computersModel, GroupId } from './computers-model.ts'

const GROUPS: readonly GroupId[] = ['this', 'other', 'standalone']

export function createComputers(onShow: (spaceId: string) => void) {
  const count = el('span', { class: 'pk-count' })
  const heading = el('h2', { class: 'pk-part-heading', tabIndex: -1 }, 'Computers')
  const groups = new Map(
    GROUPS.map((id) => {
      const title = el('h3')
      const list = el('ul')
      return [id, { title, list, element: el('div', { class: 'pk-group', hidden: true }, title, list) }]
    })
  )
  const element = el(
    'section',
    { class: 'pk-computers', hidden: true },
    el('div', { class: 'pk-computers-head' }, heading, count),
    ...[...groups.values()].map((group) => group.element)
  )
  const rows = new Map<string, ReturnType<typeof makeRow>>()

  function makeRow(id: string) {
    const dot = el('span', { class: 'pk-dot', 'aria-hidden': 'true' })
    const name = el('span', { class: 'pk-computer-name pk-cut' })
    const status = el('span', { class: 'pk-computer-status' })
    const asks = el('span', { class: 'pk-computer-asks' })
    const button = el('button', { type: 'button', class: 'pk-computer', 'data-id': id }, dot, name, status, asks)
    button.addEventListener('click', () => onShow(id))
    return { element: el('li', null, button), button, dot, name, status, asks }
  }

  function row(model: ComputerRow): HTMLLIElement {
    let found = rows.get(model.id)
    if (!found) rows.set(model.id, (found = makeRow(model.id)))
    found.dot.dataset.tone = model.tone
    found.dot.classList.toggle('pk-busy', model.tone === 'busy')
    setText(found.name, model.name)
    found.name.title = model.name
    setText(found.status, model.status)
    found.asks.hidden = !model.needsYou
    setText(found.asks, model.needsYou ? 'Needs you' : '')
    if (model.current) found.button.setAttribute('aria-current', 'true')
    else found.button.removeAttribute('aria-current')
    return found.element
  }

  return {
    element,
    /** Puts the focus on the list's heading. */
    focus(): void {
      heading.focus()
    },
    /** The row of a computer, its button first. */
    rowOf: (spaceId: string): HTMLLIElement | null => rows.get(spaceId)?.element ?? null,
    update(model: ReturnType<typeof computersModel> | null): void {
      element.hidden = !model
      if (!model) return
      const focused = element.ownerDocument.activeElement as HTMLElement | null
      const had = element.contains(focused)
      setText(count, model.running)
      for (const [id, group] of groups) {
        const found = model.groups.find((next) => next.id === id)
        group.element.hidden = !found
        setText(group.title, found?.title ?? '')
        setChildren(group.list, found?.rows.map(row) ?? [])
      }
      const listed = new Set(model.groups.flatMap((group) => group.rows.map((next) => next.id)))
      for (const id of rows.keys()) if (!listed.has(id)) rows.delete(id)
      // A row that changed place was taken out and put back, which drops its focus.
      if (had && focused?.isConnected && element.ownerDocument.activeElement !== focused) {
        focused.focus({ preventScroll: true })
      } else if (had && focused && !focused.isConnected) heading.focus({ preventScroll: true })
    }
  }
}
