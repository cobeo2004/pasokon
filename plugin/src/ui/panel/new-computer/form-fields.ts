// The New computer form's fields. The token is read out of its field once, as it is sent, and is kept
// nowhere else.

import { el, setText } from '../../view/elements/el.ts'
import { NAME_LIMIT, type FieldName, type FormErrors, type FormValues, type Where } from './form-model.ts'

const WHERE: readonly [Where, string][] = [
  ['docker', 'Docker on this Mac'],
  ['remote', 'Remote address']
]

/** A field with its label above and its error under it, which the field is described by. */
function field(name: FieldName, label: string, props: Record<string, unknown>) {
  const id = `pk-new-${name}`
  const input = el('input', { id, class: 'pk-input', autocomplete: 'off', ...props })
  input.setAttribute('spellcheck', 'false')
  const error = el('p', { class: 'pk-error pk-field-error', id: `${id}-error`, hidden: true })
  const element = el('div', { class: 'pk-field' }, el('label', { class: 'pk-label', htmlFor: id }, label), input, error)
  return {
    element,
    input,
    show(message: string | undefined): void {
      error.hidden = !message
      setText(error, message ?? '')
      if (message) {
        input.setAttribute('aria-describedby', error.id)
        input.setAttribute('aria-invalid', 'true')
      } else {
        input.removeAttribute('aria-describedby')
        input.removeAttribute('aria-invalid')
      }
    }
  }
}

export function createFormFields() {
  const fields = {
    name: field('name', 'Name', { type: 'text', maxLength: NAME_LIMIT }),
    address: field('address', 'Address', { type: 'text', inputMode: 'url' }),
    token: field('token', 'Token', { type: 'password' })
  }
  const remote = el('div', { class: 'pk-remote', hidden: true }, fields.address.element, fields.token.element)
  const radios = WHERE.map(([value, label]) => {
    const radio = el('input', { type: 'radio', name: 'pk-where', id: `pk-where-${value}`, value })
    radio.addEventListener('change', () => choose(value))
    return { value, radio, row: el('label', { class: 'pk-radio' }, radio, label) }
  })
  let where: Where = 'docker'

  function choose(next: Where): void {
    where = next
    remote.hidden = next !== 'remote'
    // A token typed for a remote computer is not kept once Docker is chosen.
    if (next === 'docker') fields.token.input.value = ''
    for (const { value, radio } of radios) radio.checked = value === next
  }

  function showErrors(errors: FormErrors): void {
    for (const name of ['name', 'address', 'token'] as const) fields[name].show(errors[name])
  }

  const element = el(
    'div',
    { class: 'pk-fields' },
    fields.name.element,
    el('fieldset', { class: 'pk-where' }, el('legend', null, 'Where'), ...radios.map((found) => found.row)),
    remote
  )
  choose('docker')

  return {
    element,
    showErrors,
    values: (): FormValues => ({
      name: fields.name.input.value,
      where,
      address: fields.address.input.value,
      hasToken: fields.token.input.value.trim() !== ''
    }),
    takeToken(): string {
      const token = fields.token.input.value
      fields.token.input.value = ''
      return token
    },
    focus(name: FieldName): void {
      fields[name].input.focus()
    },
    reset(): void {
      for (const { input } of Object.values(fields)) input.value = ''
      showErrors({})
      choose('docker')
    }
  }
}
