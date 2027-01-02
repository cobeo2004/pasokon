// One saved credential in the list: its name, what it is for, and Edit and Delete.

import { el, setText } from '../../view/elements/el.ts'
import { pressButton, turnOff } from '../controls/press-button.ts'
import type { CredentialRow } from './credentials-model.ts'

export function createRow(id: string, on: { edit: (id: string) => void; remove: (id: string) => void }) {
  const name = el('p', { class: 'pk-credential-name' })
  const facts = el('div', { class: 'pk-credential-facts' })
  const refused = el('p', { class: 'pk-error pk-refused', hidden: true })
  const edit = pressButton('Edit', { target: () => id, run: () => on.edit(id) })
  const remove = pressButton('Delete…', { target: () => id, run: () => on.remove(id) })
  const element = el('li', { class: 'pk-credential' }, name, facts, el('div', { class: 'pk-actions' }, edit, remove), refused)

  return {
    element,
    edit,
    remove,
    update(model: CredentialRow): void {
      setText(name, model.name)
      while (facts.children.length < model.facts.length) facts.append(el('p', { class: 'pk-muted' }))
      model.facts.forEach((line, i) => setText(facts.children[i]!, line))
      edit.setAttribute('aria-label', model.edit.label)
      turnOff(edit, model.edit.disabled)
      remove.setAttribute('aria-label', model.remove.label)
      turnOff(remove, model.remove.disabled)
      refused.hidden = !model.refused
      setText(refused, model.refused ?? '')
    }
  }
}

export type Row = ReturnType<typeof createRow>
