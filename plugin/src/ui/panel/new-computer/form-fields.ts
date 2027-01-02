// The New computer form's fields. The token is read out of its field once, as it is sent, and is kept
// nowhere else.

import { el, setText } from '../../view/elements/el.ts'
import { type FieldName, type FormErrors, type FormValues, type Where } from './form-model.ts'

const WHERE: readonly [Where, string][] = [
  ['docker', 'Docker on this Mac'],
  ['remote', 'Remote address']
]

const LINUX_ONLY = 'Linux computers only for now.'

/** A field with its label above, then its error and any hint, which the field is described by. */
function field(name: FieldName, label: string, props: Record<string, unknown>, hint?: string) {
  const id = `pk-new-${name}`
  const input = el('input', { id, class: 'pk-input', autocomplete: 'off', ...props })
  input.setAttribute('spellcheck', 'false')
  const error = el('p', { class: 'pk-error pk-field-error', id: `${id}-error`, hidden: true })
  const help = hint ? el('p', { class: 'pk-muted', id: `${id}-hint` }, hint) : null
  const element = el('div', { class: 'pk-field' }, el('label', { class: 'pk-label', htmlFor: id }, label), input, error, help)
  function show(message: string | undefined): void {
    error.hidden = !message
    setText(error, message ?? '')
    const described = [message ? error.id : null, help?.id].filter(Boolean).join(' ')
    if (described) input.setAttribute('aria-describedby', described)
    else input.removeAttribute('aria-describedby')
    if (message) input.setAttribute('aria-invalid', 'true')
    else input.removeAttribute('aria-invalid')
  }
  show(undefined)
  return { element, input, show }
}

export function createFormFields() {
  const fields = {
    name: field('name', 'Name', { type: 'text' }),
    address: field('address', 'Address', { type: 'text', inputMode: 'url' }, LINUX_ONLY),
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
      const token = fields.token.input.value.trim()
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
