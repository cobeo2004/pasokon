// The elements of one secret field and how its state is written to them. The input is asked nothing
// by a password manager, takes one line, and is replaced to forget what was in it.

import { el, setText } from '../../view/elements/el.ts'
import { pressButton, turnOff } from '../controls/press-button.ts'

const REMOVING = 'Will be removed when you save'

export type Drawn = {
  /** As Show, Hide and what is said name the field. */
  name: string
  status: 'hidden' | 'showing' | 'shown'
  saved: boolean
  removing: boolean
  lost: boolean
  busy: boolean
  /** What is wrong with it, under the field. */
  problem: string
}

type Shape = { id: string; label: string; hint?: string; removable?: boolean }
type Events = {
  /** Show or Hide, and Remove or Undo, were pressed. */
  eye: () => void
  remove: () => void
  /** The person changed what the input holds. */
  edited: () => void
  /** A paste of more than one line was not taken. */
  refused: () => void
}

export function createSecretParts(document: Document, { id, label, hint, removable }: Shape, on: Events) {
  let input = make()
  const eye = pressButton('Show', { target: () => eye.textContent!, run: on.eye })
  const remove = pressButton('Remove', { target: () => remove.textContent!, run: on.remove })
  const row = el('div', { class: 'pk-secret-row' }, input, eye, remove)
  const error = el('p', { class: 'pk-error pk-field-error', id: `${id}-error`, hidden: true })
  const going = el('p', { class: 'pk-muted', id: `${id}-removing`, hidden: true }, REMOVING)
  const help = hint ? el('p', { class: 'pk-muted', id: `${id}-hint` }, hint) : null
  const element = el('div', { class: 'pk-field pk-secret' }, el('label', { class: 'pk-label', htmlFor: id }, label), row, error, going, help)

  function make(): HTMLInputElement {
    const made = el('input', { id, class: 'pk-input', type: 'password', autocomplete: 'new-password', value: '' })
    for (const name of ['autocorrect', 'autocapitalize']) made.setAttribute(name, 'off')
    made.setAttribute('spellcheck', 'false')
    made.addEventListener('input', on.edited)
    made.addEventListener('paste', (event) => pasted(made, event))
    return made
  }

  /** A break at the end is dropped; with one inside, nothing is pasted. */
  function pasted(into: HTMLInputElement, event: ClipboardEvent): void {
    const text = event.clipboardData?.getData('text') ?? ''
    // The browser pastes one line itself, and Undo then works as in any field.
    if (!/[\r\n]/.test(text)) return
    event.preventDefault()
    if (into.readOnly) return
    const line = text.replace(/(\r\n|\r|\n)$/, '')
    if (/[\r\n]/.test(line)) return on.refused()
    into.setRangeText(line, into.selectionStart ?? into.value.length, into.selectionEnd ?? into.value.length, 'end')
    on.edited()
  }

  return {
    element,
    get input(): HTMLInputElement {
      return input
    },
    /** A new input in its place. Undo would give a value that was cleared from the old one back. */
    renew(): void {
      const next = make()
      // Focusing in a window that has lost the focus could take it back from where the person went.
      const held = document.activeElement === input && document.hasFocus()
      input.value = ''
      row.insertBefore(next, input)
      input.remove()
      input = next
      if (held) input.focus()
    },
    draw({ name, status, saved, removing, lost, busy, problem }: Drawn): void {
      const [text, spoken] =
        status === 'shown' ? ['Hide', `Hide ${name}`] : status === 'showing' ? ['Showing…', `Showing ${name}…`] : ['Show', `Show ${name}`]
      setText(eye, text!)
      eye.setAttribute('aria-label', spoken!)
      const something = input.value !== '' || (saved && !removing)
      turnOff(eye, status === 'showing' || (status === 'hidden' && (lost || busy || !something)))
      input.type = status === 'shown' ? 'text' : 'password'
      input.placeholder = saved && !removing ? 'Saved' : ''
      input.readOnly = busy || removing
      remove.hidden = !removable || !saved
      setText(remove, removing ? 'Undo' : 'Remove')
      if (removing) remove.removeAttribute('aria-label')
      else remove.setAttribute('aria-label', `Remove ${name}`)
      turnOff(remove, lost || busy)
      error.hidden = !problem
      setText(error, problem)
      going.hidden = !removing
      const described = [problem ? error.id : null, removing ? going.id : null, help?.id].filter(Boolean).join(' ')
      if (described) input.setAttribute('aria-describedby', described)
      else input.removeAttribute('aria-describedby')
      if (problem) input.setAttribute('aria-invalid', 'true')
      else input.removeAttribute('aria-invalid')
    }
  }
}
