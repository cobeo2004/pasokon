// The canvas with everything on it (ui-plan sections 4 and 5): the picture states and their
// buttons, taking control by a press, and keys and the pointer while in control.

import type { Space, SpaceStatus } from '../../../protocol.ts'
import { drawnRect, inside, toPoint } from '../../core/input/geometry.ts'
import { errorText } from '../../core/result.ts'
import type { ViewerState } from '../../core/viewer/viewer-client.ts'
import { createConfirm } from '../elements/confirm.ts'
import { el, setChildren, setText } from '../elements/el.ts'
import type { Surface } from '../surface.ts'
import {
  busyText,
  confirmText,
  DESKTOP_HELD_LABEL,
  DESKTOP_LABEL,
  DESKTOP_TAKE_LABEL,
  LEAVE_HINT,
  LOGS,
  LOST,
  pasteNotice,
  RESTART,
  RESUME,
  SHOW_HERE,
  START,
  statusText,
  STOP,
  TAKE_HINT,
  TRY_AGAIN,
  viewerText
} from '../words.ts'

type Run = 'resume' | 'stop' | 'start' | 'restart'
export type ActionId = Run | 'showHere' | 'tryAgain' | 'logs'
export type Action = { id: ActionId; label: string; disabled: boolean }

const LABELS: Record<ActionId, string> = {
  showHere: SHOW_HERE,
  tryAgain: TRY_AGAIN,
  resume: RESUME,
  stop: STOP,
  start: START,
  restart: RESTART,
  logs: LOGS
}
const PENDING: Record<Run, string> = {
  resume: busyText('resuming'),
  stop: busyText('stopping'),
  start: busyText('starting'),
  restart: busyText('restarting')
}
const BUTTONS = [
  ['left', 1],
  ['right', 2],
  ['middle', 4]
] as const

/** What lies over the picture. `text` is null when there is a live picture and nothing to say. */
export function pictureModel({
  space,
  viewer,
  lost,
  kind,
  idleMinutes,
  pending,
  hasLogs
}: {
  space: Space | null
  viewer: ViewerState
  lost: boolean
  kind: 'panel' | 'tab'
  idleMinutes: number | null
  /** The button whose request has not been answered. */
  pending: Run | null
  hasLogs: boolean
}): { text: string | null; detail: string | null; actions: Action[] } {
  const say = (text: string | null, ids: ActionId[] = [], detail: string | null = null) => ({
    text,
    detail,
    actions: ids.map((id) => ({ id, label: id === pending ? PENDING[pending] : LABELS[id], disabled: pending !== null }))
  })
  if (lost) return say(LOST)
  if (!space) return say(null)
  const status = statusText(space.status, idleMinutes)
  if (status !== null) return say(status, statusActions(space.status, hasLogs))
  const text = viewerText(viewer, kind)
  if (viewer.kind === 'failed') return say(text, ['tryAgain'], viewer.message)
  if (viewer.kind === 'ended' && viewer.why === 'displaced') return say(text, ['showHere'])
  return say(text)
}

function statusActions(status: SpaceStatus, hasLogs: boolean): ActionId[] {
  if (status.kind === 'suspended') return ['resume', 'stop']
  if (status.kind === 'stopped') return ['start']
  if (status.kind === 'failed') return hasLogs ? ['restart', 'logs'] : ['restart']
  return []
}

/** True when a click or Enter on the canvas takes control: only of a live picture someone else holds. */
export function canTake({
  space,
  viewer,
  lost,
  busy
}: {
  space: Space | null
  viewer: ViewerState
  lost: boolean
  busy: 'taking' | 'handing' | null
}): boolean {
  return !lost && busy === null && viewer.kind === 'live' && space?.status.kind === 'running' && space.lease.owner !== 'human'
}

/** A wheel's movement in CSS pixels, down and right positive, as `WheelEvent` has it. */
export function scrollDelta({ deltaX, deltaY, deltaMode }: { deltaX: number; deltaY: number; deltaMode: number }) {
  const unit = deltaMode === 1 ? 16 : deltaMode === 2 ? 800 : 1
  return { dx: deltaX * unit, dy: deltaY * unit }
}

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
  const down = new Set<(typeof BUTTONS)[number][0]>()
  let pending: { spaceId: string; run: Run } | null = null
  let failed: { spaceId: string; status: string; message: string } | null = null
  let confirming: { spaceId: string; status: string } | null = null
  /** The epoch in which this screen showed the paste notice. */
  let pastedAt: number | null = null
  /** The Enter that took control, until it is let go: it is not for the Space. */
  let takingKey: string | null = null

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
    if (!held) down.clear() // the queue has forgotten them
    leave.hidden = !held
    const noticed = pastedAt !== null && space?.lease.epoch === pastedAt
    notice.hidden = !noticed
    setText(notice, noticed ? pasteNotice(surface.kind) : '')
    inputFailure.hidden = surface.inputError === null
    setText(inputFailure, surface.inputError ?? '')
  }

  const rect = () => drawnRect(canvas.getBoundingClientRect(), canvas)
  const over = (event: MouseEvent) => inside(event.clientX, event.clientY, rect())
  const at = (event: MouseEvent) => toPoint(event.clientX, event.clientY, rect())

  function sendButton(event: PointerEvent, name: (typeof BUTTONS)[number][0], pressed: boolean): void {
    if (pressed) down.add(name)
    else down.delete(name)
    surface.pointer({ kind: 'button', button: name, down: pressed, ...at(event), mods: surface.mods(event) })
  }

  /** Sends what changed among the buttons. Further ones are pressed and let go inside pointer moves. */
  function syncButtons(event: PointerEvent, mayPress: boolean): void {
    for (const [name, bit] of BUTTONS) {
      const pressed = (event.buttons & bit) !== 0
      if (pressed !== down.has(name) && (mayPress || !pressed)) sendButton(event, name, pressed)
    }
  }

  const releaseButtons = (event: PointerEvent) => {
    for (const name of [...down]) sendButton(event, name, false)
  }

  const events = new AbortController()
  const on = <K extends keyof HTMLElementEventMap>(
    type: K,
    handler: (event: HTMLElementEventMap[K]) => void,
    options: AddEventListenerOptions = {}
  ) => canvas.addEventListener(type, handler, { ...options, signal: events.signal })

  on('click', (event) => {
    if (!surface.controlling && taking() && over(event)) void surface.takeControl()
  })
  on('pointerdown', (event) => {
    if (!surface.controlling || (down.size === 0 && !over(event))) return
    event.preventDefault() // no text selection or autoscroll; this also stops the focus, so:
    canvas.focus({ preventScroll: true })
    canvas.setPointerCapture(event.pointerId)
    syncButtons(event, true)
  })
  on('pointermove', (event) => {
    if (!surface.controlling || (down.size === 0 && !over(event))) return
    surface.pointer({ kind: 'move', ...at(event), mods: surface.mods(event) })
    if (down.size > 0) syncButtons(event, true)
  })
  on('pointerup', (event) => {
    if (down.size > 0) syncButtons(event, false)
  })
  on('pointercancel', releaseButtons)
  on('lostpointercapture', releaseButtons)
  on(
    'wheel',
    (event) => {
      if (!surface.controlling || !over(event)) return
      event.preventDefault()
      surface.pointer({ kind: 'scroll', ...at(event), ...scrollDelta(event), mods: surface.mods(event) })
    },
    { passive: false }
  )
  on('contextmenu', (event) => {
    if (surface.controlling) event.preventDefault()
  })
  on('keydown', (event) => {
    if (event.code === takingKey) return event.preventDefault()
    if (surface.controlling) {
      event.preventDefault()
      if (event.metaKey && event.code === 'KeyV' && !pasteSaid) {
        pasteSaid = true
        pastedAt = surface.space?.lease.epoch ?? null
        render()
      }
      return surface.keyDown(event)
    }
    if (event.key !== 'Enter' || event.repeat || !taking()) return
    event.preventDefault()
    takingKey = event.code
    void surface.takeControl()
  })
  on('keyup', (event) => {
    if (event.code === takingKey) {
      takingKey = null
      return event.preventDefault()
    }
    if (!surface.controlling) return
    event.preventDefault()
    if (surface.keyUp(event).leave) canvas.blur()
  })
  on('blur', () => {
    takingKey = null
    down.clear()
    surface.releaseAll()
  })

  const unsubscribe = surface.onChange(render)
  render()

  return {
    element,
    dispose(): void {
      unsubscribe()
      events.abort()
      confirm.cancel()
    }
  }
}
