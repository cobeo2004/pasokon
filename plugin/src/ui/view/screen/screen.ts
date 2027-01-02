// The canvas with everything on it (ui-plan sections 4 and 5): what the agent does, the picture
// states and their buttons, and the lines under the picture.

import type { PluginRequestInput } from 'orca'
import type { Failure } from '../../../protocol.ts'
import { answered } from '../../core/result.ts'
import { createConfirm } from '../elements/confirm.ts'
import { el, setChildren, setText } from '../elements/el.ts'
import { onShow } from '../elements/on-show.ts'
import { onPress } from '../elements/press.ts'
import { timerOn } from '../elements/timer.ts'
import type { Surface } from '../surface/surface.ts'
import { confirmText, DESKTOP_HELD_LABEL, DESKTOP_LABEL, DESKTOP_TAKE_LABEL, LEAVE_HINT, pasteNotice, TAKE_HINT } from '../words.ts'
import { createAgentPointer } from './agent-pointer.ts'
import { createScreenInput } from './screen-input.ts'
import { canTake, pictureModel, type Action, type ActionId, type Run } from './screen-model.ts'

export type SpaceRun = PluginRequestInput<'space.run'>['op']
/** Offered each refusal of `space.run`. True means the surface shows it itself. */
export type Refused = (spaceId: string, op: SpaceRun, error: Failure) => boolean

/** A refused connection is busy too briefly to be drawn, so the press is shown for at least this long. */
const PRESS_SEEN_MS = 1000

/** The Command+V notice is shown once for each page. */
let pasteSaid = false

export function createScreen(
  surface: Surface,
  {
    rest,
    onLogs,
    onRefused
  }: {
    /** Puts the focus on the name of the computer on show, as a question withdrawn by itself does. */
    rest: () => void
    onLogs?: (spaceId: string) => void
    onRefused?: Refused
  }
) {
  const canvas = surface.canvas
  const text = el('p', { class: 'pk-overlay-text' })
  const detail = el('p', { class: 'pk-overlay-detail' })
  const actions = el('div', { class: 'pk-actions' })
  const failure = el('p', { class: 'pk-error', role: 'alert' })
  const confirm = createConfirm()
  const overlay = el(
    'div',
    { class: 'pk-overlay' },
    el('div', { class: 'pk-overlay-box' }, text, detail, actions, confirm.element, failure)
  )
  const hint = el('div', { class: 'pk-hint', 'aria-hidden': 'true' }, TAKE_HINT)
  // Under the overlay and the hint, so that both lie over it.
  const pointer = createAgentPointer(surface)
  const view = el('div', { class: 'pk-view' }, canvas, pointer.element, overlay, hint)
  const leave = el('p', { class: 'pk-line pk-leave' }, LEAVE_HINT)
  const notice = el('p', { class: 'pk-line pk-notice', role: 'status' })
  const inputFailure = el('p', { class: 'pk-error pk-input-error', role: 'alert' })
  const element = el(
    'div',
    { class: surface.kind === 'tab' ? 'pk-screen pk-screen--fill' : 'pk-screen' },
    view,
    leave,
    notice,
    inputFailure
  )

  const made = new Map<ActionId, HTMLButtonElement>()
  /** The request in flight, for each Space. */
  const pending = new Map<string, Run>()
  /** Why the last one was refused, and how its Space was then: null while that was still busy. */
  const failed = new Map<string, { was: string | null; message: string }>()
  /** Remote computers whose start was pressed less than that long ago, each with what ends its timer. */
  const justPressed = new Map<string, () => void>()
  const setTimer = timerOn(surface.document.defaultView!)
  let confirming: { spaceId: string; status: string } | null = null
  /** The epoch in which this screen showed the paste notice. */
  let pastedAt: number | null = null
  /** The computer whose picture was drawn last. */
  let drawn: string | null = null

  const statusOf = (spaceId: string) => surface.store.snapshot?.spaces.find((found) => found.id === spaceId)?.status
  /** A Space's status as far as an old refusal cares: its kind, and what it says. Empty once it has gone. */
  function markOf(spaceId: string): string {
    const status = statusOf(spaceId)
    return status?.kind === 'failed' ? `failed ${status.message}` : (status?.kind ?? '')
  }

  async function run(spaceId: string, op: Run): Promise<void> {
    const connecting = op === 'start' && surface.space?.backend === 'remote'
    pending.set(spaceId, op)
    failed.delete(spaceId)
    if (connecting) {
      justPressed.set(spaceId, setTimer(() => (justPressed.delete(spaceId), render()), PRESS_SEEN_MS))
    }
    render()
    const result = await answered(surface.request('space.run', { spaceId, op }))
    pending.delete(spaceId)
    // A remote start refused as busy is already happening, so there is nothing to say.
    if (!result.ok && !(connecting && result.error.code === 'space_busy') && !onRefused?.(spaceId, op, result.error)) {
      const mark = markOf(spaceId)
      // Nor is there once it runs as asked, or while what made it busy can be seen.
      const over = (mark === 'running' && op !== 'stop') || (mark === 'busy' && result.error.code === 'space_busy')
      if (!over) failed.set(spaceId, { was: mark === 'busy' ? null : mark, message: result.error.message })
    }
    render()
  }

  function press(id: ActionId, button: HTMLButtonElement): void {
    const space = surface.space
    if (!space || button.getAttribute('aria-disabled') === 'true') return
    if (id === 'showHere' || id === 'tryAgain') return surface.showHere()
    if (id === 'logs') return onLogs?.(space.id)
    if (id !== 'stop') return void run(space.id, id)
    confirming = { spaceId: space.id, status: space.status.kind }
    confirm.ask(
      {
        ...confirmText('stop', space),
        opener: button,
        onAnswer: (yes) => {
          confirming = null
          if (yes) void run(space.id, 'stop')
          else render()
        }
      },
      rest
    )
    render()
  }

  function button({ id, label, disabled }: Action): HTMLButtonElement {
    let node = made.get(id)
    if (!node) {
      const next = el('button', { type: 'button', class: 'pk-button' })
      onPress(next, () => surface.space?.id ?? null, () => press(id, next))
      made.set(id, (node = next))
    }
    setText(node, label)
    // Not `disabled`, which would take the focus off a button that is busy.
    node.setAttribute('aria-disabled', String(disabled))
    return node
  }

  const health = () => surface.store.snapshot?.health.state ?? null
  const taking = () =>
    canTake({ space: surface.space, viewer: surface.viewer, lost: surface.store.lost, health: health(), busy: surface.busy })

  /**
   * A button over the picture had the focus as a draw began. If it has gone with that draw, the focus
   * goes where the surface rests it, once every part is drawn: never left nowhere, never to the canvas.
   */
  function rescue(button: HTMLElement, spaceId: string | null): void {
    queueMicrotask(() => {
      // Another computer: the page places the focus (elements/computer-change.ts).
      if ((surface.space?.id ?? null) !== spaceId) return
      const at = surface.document.activeElement
      // Still drawn where it was: it keeps the focus. Elsewhere than the body: the person moved it.
      if (at === button ? button.parentElement === actions && onShow(button) : at !== surface.document.body) return
      rest()
    })
  }

  function render(): void {
    // A Snapshot that shows it busy, running or gone says more than the press does.
    for (const [spaceId, cancel] of justPressed) {
      if (statusOf(spaceId)?.kind === 'failed') continue
      cancel()
      justPressed.delete(spaceId)
    }
    // A refusal is forgotten once its Space is not as it was then, on show or not. One that came while
    // it was busy takes what follows as that, unless it runs: then what was asked has happened.
    for (const [spaceId, refusal] of failed) {
      const mark = markOf(spaceId)
      if (refusal.was === null) {
        if (mark === 'busy') continue
        if (mark !== 'running') refusal.was = mark
      }
      if (refusal.was !== mark) failed.delete(spaceId)
    }
    const space = surface.space
    const at = surface.document.activeElement
    const focused = drawn === (space?.id ?? null) ? [...made.values()].find((node) => node === at) : undefined
    // Nor can it be answered while contact is lost or pasokon is not ready: what it asks about may
    // have changed, and the box that says so has no buttons.
    const cut = surface.store.lost || health() !== 'ok'
    if (confirming && (cut || space?.id !== confirming.spaceId || space.status.kind !== confirming.status)) confirm.cancel()
    const model = pictureModel({
      space,
      viewer: surface.viewer,
      lost: surface.store.lost,
      health: surface.settling ? 'checking' : health(),
      kind: surface.kind,
      idleMinutes: surface.idleMinutes,
      pending: space ? (pending.get(space.id) ?? (justPressed.has(space.id) ? 'start' : null)) : null,
      hasLogs: onLogs !== undefined
    })
    overlay.hidden = model.text === null
    setText(text, model.text ?? '')
    text.classList.toggle('pk-busy', space?.status.kind === 'busy' || surface.viewer.kind === 'connecting')
    detail.hidden = !model.detail
    setText(detail, model.detail ?? '')
    setChildren(actions, model.actions.map(button))
    actions.hidden = confirm.open || model.actions.length === 0
    const last = space && failed.get(space.id)
    const why = last && last.was !== null ? last.message : ''
    failure.hidden = !why
    setText(failure, why)

    const takeable = taking()
    const held = surface.controlling
    view.classList.toggle('pk-view--dim', model.text !== null)
    view.classList.toggle('pk-view--takeable', takeable)
    canvas.setAttribute('aria-label', held ? DESKTOP_HELD_LABEL : takeable ? DESKTOP_TAKE_LABEL : DESKTOP_LABEL)
    if (!held) input.forget()
    leave.hidden = !held
    const noticed = pastedAt !== null && space?.lease.epoch === pastedAt
    notice.hidden = !noticed
    setText(notice, noticed ? pasteNotice(surface.kind) : '')
    inputFailure.hidden = surface.inputError === null
    setText(inputFailure, surface.inputError ?? '')
    drawn = space?.id ?? null
    if (focused) rescue(focused, drawn)
  }

  const input = createScreenInput(surface, {
    taking,
    onPaste() {
      if (pasteSaid) return
      pasteSaid = true
      pastedAt = surface.space?.lease.epoch ?? null
      render()
    }
  })

  const unsubscribe = surface.onChange(render)
  render()

  return {
    element,
    /** The picture's own question, for a page that has to wait behind it: `hidden` says whether it is asked. */
    question: confirm.element,
    dispose(): void {
      unsubscribe()
      input.dispose()
      pointer.dispose()
      for (const cancel of justPressed.values()) cancel()
      confirm.cancel()
    }
  }
}
