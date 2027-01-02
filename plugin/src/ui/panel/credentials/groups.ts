// The list's three groups and their rows. A row is kept by its credential's id, so that the focus
// stays on it when a new list arrives.

import { el, setChildren, setText } from '../../view/elements/el.ts'
import type { CredentialsModel } from './credentials-model.ts'
import { createRow, type Row } from './row.ts'

export function createGroups(on: { edit: (id: string) => void; remove: (id: string) => void }) {
  const rows = new Map<string, Row>()
  const groups = Array.from({ length: 3 }, () => {
    const title = el('h3', { class: 'pk-credential-group' })
    const list = el('ul', { class: 'pk-list' })
    return { title, list, element: el('div', { hidden: true }, title, list) }
  })
  const element = el('div', { class: 'pk-credential-groups' }, ...groups.map((group) => group.element))

  function row(id: string): Row {
    let found = rows.get(id)
    if (!found) rows.set(id, (found = createRow(id, on)))
    return found
  }

  return {
    element,
    get: (id: string) => rows.get(id),
    update(model: CredentialsModel['groups']): void {
      const kept = new Set<string>()
      groups.forEach((group, i) => {
        const found = model[i]
        group.element.hidden = !found
        setText(group.title, found?.title ?? '')
        setChildren(
          group.list,
          (found?.rows ?? []).map((shown) => {
            kept.add(shown.id)
            const made = row(shown.id)
            made.update(shown)
            return made.element
          })
        )
      })
      for (const id of rows.keys()) if (!kept.has(id)) rows.delete(id)
    }
  }
}
