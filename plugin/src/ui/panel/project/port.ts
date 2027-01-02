// The port under the Project section: let this computer open one port on this Mac, or stop it. What
// is typed is the person's until another computer comes on show.

import { el, setText } from '../../view/elements/el.ts'
import { pressButton, turnOff } from '../controls/press-button.ts'
import { ALLOW, PORT_LABEL, PORT_WRONG, portHint, portOf, STOP_ALLOWING, type PortModel } from './port-model.ts'

export function createPort({
  send,
  forget
}: {
  send: (port: number | null) => void
  /** Takes an old refusal away and draws again. */
  forget: () => void
}) {
  const field = el('input', { id: 'pk-port', class: 'pk-input', type: 'text', inputMode: 'numeric', autocomplete: 'off', value: '' })
  field.setAttribute('spellcheck', 'false')
  const line = el('p', { class: 'pk-port-line' })
  const error = el('p', { class: 'pk-error pk-port-error', id: 'pk-port-error' })
  const hint = el('p', { class: 'pk-muted pk-port-hint', id: 'pk-port-hint' })

  let computer: string | null = null
  let model: PortModel | null = null
  let typed = false
  /** What is in the field cannot be a port, as Allow found. */
  let wrong = false
  /** Whether the person last asked here for a port to be allowed, until it shows. */
  let wanted: boolean | null = null

  // With the port it showed: a Snapshot can bring another one while the button is held down.
  const allow = pressButton(ALLOW, { target: () => `${computer}:port:allow:${field.value}`, run: submit })
  const stop = pressButton(STOP_ALLOWING, {
    target: () => `${computer}:port:stop:${model?.on}`,
    run: () => {
      wanted = false
      send(null)
    }
  })
  const row = el('div', { class: 'pk-port-row' }, field, allow)
  const label = el('label', { class: 'pk-label', htmlFor: field.id }, PORT_LABEL)
  const element = el('div', { class: 'pk-port', hidden: true }, label, line, row, stop, error, hint)

  function submit(): void {
    if (!model || model.off || model.on) return
    const port = portOf(field.value)
    wrong = port === null
    if (port === null) {
      forget()
      return field.focus()
    }
    wanted = true
    send(port)
  }

  field.addEventListener('input', () => {
    typed = true
    setText(hint, portHint(field.value))
  })
  field.addEventListener('keydown', (event) => {
    if (event.key !== 'Enter' || event.isComposing) return
    event.preventDefault()
    if (!event.repeat) submit()
  })

  function draw(shown: PortModel, refusal: string | null): void {
    const on = shown.on !== null
    line.hidden = !on
    setText(line, shown.on ?? '')
    row.hidden = on
    stop.hidden = !on
    const button = on ? stop : allow
    setText(button, shown.label)
    turnOff(button, shown.off)
    if (!typed) field.value = shown.preview
    if (on) wrong = false
    const why = wrong ? PORT_WRONG : refusal
    error.hidden = !why
    setText(error, why ?? '')
    hint.hidden = on
    setText(hint, portHint(field.value))
    field.setAttribute('aria-describedby', why ? `${error.id} ${hint.id}` : hint.id)
    if (wrong) field.setAttribute('aria-invalid', 'true')
    else field.removeAttribute('aria-invalid')
  }

  return {
    element,
    /** The computer on show, or null, with what its port shows, or null where it has none. */
    update(id: string | null, next: PortModel | null, refusal: string | null): void {
      if (id !== computer) {
        computer = id
        typed = wrong = false
        wanted = null
      }
      model = next
      const had = element.contains(element.ownerDocument.activeElement)
      element.hidden = !model
      if (!model) return
      draw(model, refusal)
      if (refusal) wanted = null
      if (wanted !== (model.on !== null)) return
      wanted = null
      // To what undoes it, and only from here: the focus is not fetched from elsewhere.
      if (had) (model.on ? stop : field).focus({ preventScroll: true })
    }
  }
}
