// The canvas's pointer and keyboard: taking control by a press, and everything sent while in control.

import { drawnRect, inside, toPoint } from '../../core/input/geometry.ts'
import type { Surface } from '../surface.ts'
import { scrollDelta } from './screen-model.ts'

const BUTTONS = [
  ['left', 1],
  ['right', 2],
  ['middle', 4]
] as const

export function createScreenInput(
  surface: Surface,
  {
    taking,
    onPaste
  }: {
    /** True when a press on the canvas takes control. */
    taking: () => boolean
    /** Command+V went to the Space. */
    onPaste: () => void
  }
) {
  const canvas = surface.canvas
  const down = new Set<(typeof BUTTONS)[number][0]>()
  /** The Enter that took control, until it is let go: it is not for the Space. */
  let takingKey: string | null = null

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
      if (event.metaKey && event.code === 'KeyV') onPaste()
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

  return {
    /** The queue has forgotten the buttons held. */
    forget(): void {
      down.clear()
    },
    dispose(): void {
      events.abort()
    }
  }
}
