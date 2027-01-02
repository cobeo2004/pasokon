// New computer: a button that opens its form in place, and makes a standalone computer.

import type { Failure } from '../../../protocol.ts'
import { answered } from '../../core/result.ts'
import { el, setText } from '../../view/elements/el.ts'
import { onShow } from '../../view/elements/on-show.ts'
import type { Surface } from '../../view/surface/surface.ts'
import { CANCEL, CONNECTING } from '../../view/words.ts'
import { pressButton, turnOff } from '../controls/press-button.ts'
import { createFormFields } from './form-fields.ts'
import { firstBad, formErrors, type Where } from './form-model.ts'

const TOKEN_AGAIN = 'Enter the token again.'
/** A remote computer is connected to and checked before it is added. */
const TAKES = 'This can take up to a minute.'
const SAID_CONNECTING = `${CONNECTING} ${TAKES}`

export function createNewComputer(
  surface: Surface,
  {
    onStarted,
    onAsk,
    onLeft,
    onClosed,
    onRefused,
    say,
    unsay,
    beside,
    onToggle
  }: {
    onStarted: (spaceId: string) => void
    /** Called as it is sent; what it answers is told the computer that came. */
    onAsk?: () => (spaceId: string) => void
    /** The form was cancelled. */
    onLeft?: () => void
    /** It closed, and the button that opens it is not there to take the focus back. */
    onClosed?: () => void
    /** True when the refusal is also listed somewhere that is heard by itself. */
    onRefused: (error: Failure) => boolean
    say: (text: string) => void
    /** Takes `text` out of the live region, if it is still what that holds. */
    unsay: (text: string) => void
    /** A button that stands beside New computer, which says for itself whether it is on show. */
    beside?: HTMLElement
    /** The form opened or closed. */
    onToggle?: () => void
  }
) {
  const fields = createFormFields()
  const open = pressButton('New computer', { target: () => 'new', run: show })
  const create = pressButton('Create', { class: 'pk-button pk-button--primary', target: () => 'create', run: () => void submit() })
  const cancel = pressButton(CANCEL, { target: () => 'cancel', run: leave })
  const refused = el('p', { class: 'pk-error pk-refused', hidden: true })
  const wait = el('p', { class: 'pk-muted pk-wait', hidden: true }, TAKES)
  const form = el(
    'form',
    { class: 'pk-form', 'aria-label': 'New computer', hidden: true, noValidate: true },
    el('p', { class: 'pk-muted' }, 'Not tied to a workspace.'),
    fields.element,
    refused,
    wait,
    el('div', { class: 'pk-actions' }, create, cancel)
  )
  const element = el('section', { class: 'pk-part pk-new', hidden: true }, open, beside, form)

  let showing = false
  /** Another view stands here, so none of this is on show. */
  let away = false
  /** What is being made, as the radio said at the press; null while nothing is waiting. */
  let pending: Where | null = null
  let why = ''
  /** Counts submits and closes, so the answer to a form that was left does nothing. */
  let sent = 0

  const ready = () => !surface.store.lost && surface.store.snapshot?.health.state === 'ok'

  function show(): void {
    showing = true
    onToggle?.()
    update()
    fields.focus('name')
  }

  function close(): void {
    // It was said to be connecting, which the live region must not go on saying.
    if (pending === 'remote') unsay(SAID_CONNECTING)
    sent++
    showing = false
    pending = null
    why = ''
    fields.reset()
    update()
    onToggle?.()
  }

  /** Puts the focus the closed form had on the button that opens it, hidden while nothing can be made. */
  function giveBack(): void {
    if (onShow(open)) open.focus()
    else onClosed?.()
  }

  function leave(): void {
    if (surface.store.lost) return
    close()
    giveBack()
    onLeft?.()
  }

  async function submit(): Promise<void> {
    if (pending || !ready()) return
    const values = fields.values()
    const errors = formErrors(values)
    fields.showErrors(errors)
    const bad = firstBad(errors)
    if (bad) return fields.focus(bad)
    const mine = ++sent
    const remote = values.where === 'remote'
    pending = values.where
    why = ''
    const came = onAsk?.()
    // The token is taken from its field in the request itself, so nothing here holds it.
    const answer = surface.request('space.create', {
      name: values.name.trim(),
      workspaceId: null,
      source: remote ? { kind: 'remote', url: values.address.trim(), token: fields.takeToken() } : { kind: 'docker' }
    })
    update()
    if (remote) say(SAID_CONNECTING)
    const result = await answered(answer)
    if (mine !== sent) return
    if (result.ok) {
      const active = surface.document.activeElement
      const here = active === surface.document.body || element.contains(active)
      close()
      if (here) giveBack()
      onStarted(result.value.spaceId)
      return came?.(result.value.spaceId)
    }
    pending = null
    // Not asked for once there is no field for it, or one has been typed since.
    const { where, hasToken } = fields.values()
    why = remote && where === 'remote' && !hasToken ? `${result.error.message} ${TOKEN_AGAIN}` : result.error.message
    update()
    if (!onRefused(result.error)) say(why)
  }

  form.addEventListener('submit', (event) => event.preventDefault())
  form.addEventListener('keydown', (event) => {
    if (event.key === 'Escape' && !event.isComposing) {
      event.preventDefault()
      event.stopPropagation()
      return leave()
    }
    // A button's own Enter is its press.
    if (event.key !== 'Enter' || event.isComposing || (event.target as HTMLElement).tagName.toLowerCase() === 'button') return
    event.preventDefault()
    if (!event.repeat) void submit()
  })

  /** `viewOpen`: another view stands here; as before when not given. */
  function update(viewOpen = away): void {
    away = viewOpen
    const { snapshot, lost } = surface.store
    // A Snapshot never closes an open form, even while nothing can be made.
    const offered = snapshot?.health.state === 'ok' || surface.settling
    element.hidden = away || (!showing && !offered && (!beside || beside.hidden))
    open.hidden = showing || !offered
    form.hidden = !showing
    turnOff(open, lost)
    turnOff(create, pending !== null || !ready())
    turnOff(cancel, lost)
    setText(create, pending === 'remote' ? CONNECTING : pending ? 'Creating…' : 'Create')
    wait.hidden = pending !== 'remote'
    refused.hidden = !why
    setText(refused, why)
  }

  return {
    element,
    update,
    get showing(): boolean {
      return showing
    }
  }
}
