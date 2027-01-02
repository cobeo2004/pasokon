// A field of the credential form that holds no secret: its label, an input or a textarea, what is
// wrong with it and any hint, which the field is described by.

import { el, setText } from '../../view/elements/el.ts'

type Shape = {
  id: string
  label: string
  hint?: string
  /** A textarea of this many rows. */
  rows?: number
  /** Prose, whose spelling is checked. */
  prose?: boolean
}

export function createTextField({ id, label, hint, rows, prose }: Shape) {
  const input = rows ? el('textarea', { id, class: 'pk-input', rows }) : el('input', { id, class: 'pk-input', type: 'text', autocomplete: 'off' })
  if (!prose) {
    input.setAttribute('spellcheck', 'false')
    input.setAttribute('autocapitalize', 'off')
    input.setAttribute('autocorrect', 'off')
  }
  const error = el('p', { class: 'pk-error pk-field-error', id: `${id}-error`, hidden: true })
  const help = hint ? el('p', { class: 'pk-muted', id: `${id}-hint` }, hint) : null
  const element = el('div', { class: 'pk-field' }, el('label', { class: 'pk-label', htmlFor: id }, label), input, error, help)

  function wrong(message: string | undefined): void {
    error.hidden = !message
    setText(error, message ?? '')
    const described = [message ? error.id : null, help?.id].filter(Boolean).join(' ')
    if (described) input.setAttribute('aria-describedby', described)
    else input.removeAttribute('aria-describedby')
    if (message) input.setAttribute('aria-invalid', 'true')
    else input.removeAttribute('aria-invalid')
  }
  wrong(undefined)

  return {
    element,
    input,
    wrong,
    get value(): string {
      return input.value
    },
    set(text: string): void {
      input.value = text
    },
    readOnly(on: boolean): void {
      input.readOnly = on
    }
  }
}
