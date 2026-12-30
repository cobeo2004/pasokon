// The canvas with everything on it (ui-plan sections 4 and 5): the picture states and their
// buttons, and the lines under the picture.

import { errorText } from '../../core/result.ts'
import { createConfirm } from '../elements/confirm.ts'
import { el, setChildren, setText } from '../elements/el.ts'
import type { Surface } from '../surface.ts'
import { confirmText, DESKTOP_HELD_LABEL, DESKTOP_LABEL, DESKTOP_TAKE_LABEL, LEAVE_HINT, pasteNotice, TAKE_HINT } from '../words.ts'
import { createScreenInput } from './screen-input.ts'
import { canTake, pictureModel, type Action, type ActionId, type Run } from './screen-model.ts'

/** The Command+V notice is shown once for each page. */
let pasteSaid = false

export function createScreen(surface: Surface, { onLogs }: { onLogs?: (spaceId: string) => void } = {}) {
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
  const view = el('div', { class: 'pk-view' }, canvas, overlay, hint)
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
  let pending: { spaceId: string; run: Run } | null = null
  let failed: { spaceId: string; status: string; message: string } | null = null
  let confirming: { spaceId: string; status: string } | null = null
  /** The epoch in which this screen showed the paste notice. */
  let pastedAt: number | null = null

  async function run(spaceId: string, op: Run): Promise<void> {
    const status = surface.space?.status.kind ?? ''
    pending = { spaceId, run: op }
    failed = null
    render()
    const result = await surface.request('space.run', { spaceId, op }).catch(() => null)
    pending = null
    if (!result?.ok) failed = { spaceId, status, message: result?.error.message ?? errorText('backend_failed') }
    render()
  }

  function press(id: ActionId, button: HTMLButtonElement): void {
    const space = surface.space
    if (!space || button.getAttribute('aria-disabled') === 'true') return
    if (id === 'showHere' || id === 'tryAgain') return surface.showHere()
    if (id === 'logs') return onLogs?.(space.id)
    if (id !== 'stop') return void run(space.id, id)
    confirming = { spaceId: space.id, status: space.status.kind }
    confirm.ask({
      ...confirmText('stop', space),
      opener: button,
      onAnswer: (yes) => {
        confirming = null
        if (yes) void run(space.id, 'stop')
        else render()
      }
    })
    render()
  }

  function button({ id, label, disabled }: Action): HTMLButtonElement {
    let node = made.get(id)
    if (!node) {
      const next = el('button', { type: 'button', class: 'pk-button' })
      next.addEventListener('click', () => press(id, next))
      made.set(id, (node = next))
    }
    setText(node, label)
    // Not `disabled`, which would take the focus off a button that is busy.
    node.setAttribute('aria-disabled', String(disabled))
    return node
  }

  const taking = () => canTake({ space: surface.space, viewer: surface.viewer, lost: surface.store.lost, busy: surface.busy })

  function render(): void {
    const space = surface.space
    if (confirming && (space?.id !== confirming.spaceId || space.status.kind !== confirming.status)) confirm.cancel()
    const model = pictureModel({
      space,
      viewer: surface.viewer,
      lost: surface.store.lost,
      kind: surface.kind,
      idleMinutes: surface.idleMinutes,
      pending: pending && pending.spaceId === space?.id ? pending.run : null,
      hasLogs: onLogs !== undefined
    })
    overlay.hidden = model.text === null
    setText(text, model.text ?? '')
    text.classList.toggle('pk-busy', space?.status.kind === 'busy' || surface.viewer.kind === 'connecting')
    detail.hidden = !model.detail
    setText(detail, model.detail ?? '')
    setChildren(actions, model.actions.map(button))
    actions.hidden = confirm.open || model.actions.length === 0
    const stillFailed = failed && failed.spaceId === space?.id && failed.status === space.status.kind
    failure.hidden = !stillFailed
    setText(failure, stillFailed ? failed!.message : '')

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
    dispose(): void {
      unsubscribe()
      input.dispose()
      confirm.cancel()
    }
  }
}
