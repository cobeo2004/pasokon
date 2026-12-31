// A button that opens a menu: arrow keys, Home, End, Escape, and a click outside closes it. A
// disabled item stays reachable, so the reason it shows can be read. When the item with the focus
// goes, the focus goes to the menu itself, where a space or Enter does nothing.

import { el, setChildren, setText } from './el.ts'

export type MenuItem = {
  id: string
  label: string
  /** A second line that explains the item. */
  detail?: string | null
  /** Why it cannot be chosen now; absent or null when it can. */
  disabled?: string | null
  /** Runs inside the person's press, so it may open a link or a save dialog. */
  run: () => void
}

/** Where the focus goes for a key in an open menu; null when the key does not move it. */
export function menuMove(key: string, at: number, count: number): number | null {
  if (count === 0) return null
  if (key === 'ArrowDown') return (at + 1) % count
  if (key === 'ArrowUp') return at <= 0 ? count - 1 : at - 1
  if (key === 'Home') return 0
  if (key === 'End') return count - 1
  return null
}

export function createMenu({ label, items = [] }: { label: string; items?: MenuItem[] }) {
  const button = el('button', { type: 'button', class: 'pk-button', 'aria-haspopup': 'menu', 'aria-expanded': 'false' }, label)
  const list = el('div', { class: 'pk-menu-list', role: 'menu', 'aria-label': label, tabIndex: -1, hidden: true })
  const element = el('div', { class: 'pk-menu' }, button, list)
  const doc = element.ownerDocument
  const rows = new Map<string, { node: HTMLButtonElement; label: HTMLElement; note: HTMLElement; item: MenuItem }>()

  function row(item: MenuItem) {
    let found = rows.get(item.id)
    if (!found) {
      const text = el('span')
      const note = el('small')
      const node = el('button', { type: 'button', class: 'pk-menu-item', role: 'menuitem', tabIndex: -1 }, text, note)
      const made = { node, label: text, note, item }
      node.addEventListener('click', () => {
        if (made.item.disabled) return
        close(true)
        made.item.run()
      })
      rows.set(item.id, (found = made))
    }
    found.item = item
    setText(found.label, item.label)
    const note = item.disabled || item.detail || ''
    setText(found.note, note)
    found.note.hidden = note === ''
    found.node.setAttribute('aria-disabled', String(Boolean(item.disabled)))
    return found.node
  }

  const nodes = () => [...list.children] as HTMLElement[]
  const outside = (event: Event) => {
    if (!element.contains(event.target as Node)) close(false)
  }

  function open(key = 'Home'): void {
    list.hidden = false
    button.setAttribute('aria-expanded', 'true')
    doc.addEventListener('pointerdown', outside, true)
    nodes()[menuMove(key, -1, list.children.length) ?? 0]?.focus()
  }

  function close(refocus: boolean): void {
    if (list.hidden) return
    list.hidden = true
    button.setAttribute('aria-expanded', 'false')
    doc.removeEventListener('pointerdown', outside, true)
    if (refocus) button.focus()
  }

  function update(next: MenuItem[]): void {
    const held = nodes().find((node) => node === doc.activeElement)
    setChildren(list, next.map(row))
    for (const [id, { node }] of rows) if (!node.isConnected) rows.delete(id)
    if (!held) return
    // An item that only moved was taken out and put back, which drops its focus. One that has gone
    // does not hand it to a neighbour: a space there would run that one.
    const to = list.contains(held) ? held : list
    if (doc.activeElement !== to) to.focus()
  }

  button.addEventListener('click', () => (list.hidden ? open() : close(true)))
  button.addEventListener('keydown', (event) => {
    if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return
    event.preventDefault()
    open(event.key === 'ArrowUp' ? 'End' : 'Home')
  })
  list.addEventListener('keydown', (event) => {
    if (event.key === 'Tab') return close(true) // and Tab moves on from the button
    const next = menuMove(event.key, nodes().indexOf(doc.activeElement as HTMLElement), list.children.length)
    // On the menu itself, a space would scroll the page.
    if (event.key === ' ' && event.target === list) return event.preventDefault()
    if (next === null && event.key !== 'Escape') return
    event.preventDefault()
    event.stopPropagation()
    if (next === null) close(true)
    else nodes()[next]!.focus()
  })
  update(items)

  return { element, button, update, close: () => close(false) }
}
