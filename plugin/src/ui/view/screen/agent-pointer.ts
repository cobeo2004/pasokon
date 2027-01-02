// What the agent does, drawn over the picture: a pointer, rings, a drag's line and one word. It is a
// picture only: it takes no click, focus or key.

import { mayShow, type Point, type Step } from '../../core/agent/agent-model.ts'
import { pillPlace } from '../../core/agent/pill-place.ts'
import { createPlayback } from '../../core/agent/playback.ts'
import { drawnRect, type Size } from '../../core/input/geometry.ts'
import { el, setText } from '../elements/el.ts'
import type { Surface } from '../surface/surface.ts'
import { AGENT_WORDS } from '../words.ts'

/** These match agent-pointer.css. */
const RING_MS = 450
const RING_APART_MS = 120
const DRAG_MS = 400
const LINE_FADE_MS = 600
const LEAVE_MS = 400
/** How long after the last action it starts to fade. */
const STAYS_MS = 3000
/** The arrow's tip is at 0, 0, so the element is placed by its tip. */
const ARROW = 'M0 0V15.5L4 11.8L7 18.5L10 17.2L7 10.8H12.5Z'

function svg(tag: string, attributes: Record<string, string>, ...children: Element[]): Element {
  const node = document.createElementNS('http://www.w3.org/2000/svg', tag)
  for (const [name, value] of Object.entries(attributes)) node.setAttribute(name, value)
  node.append(...children)
  return node
}

const percent = (fraction: number) => `${fraction * 100}%`

function put(node: HTMLElement, at: Point): void {
  node.style.left = percent(at.x)
  node.style.top = percent(at.y)
}

export function createAgentPointer(surface: Surface) {
  const view = surface.document.defaultView!
  const setTimer = (run: () => void, ms: number) => {
    const timer = view.setTimeout(run, ms)
    return () => view.clearTimeout(timer)
  }
  /** Motion is left to the stylesheet; only how long a still mark stays is decided here. */
  const still = () => view.matchMedia('(prefers-reduced-motion: reduce)').matches

  const lines = svg('svg', { class: 'pk-agent-lines' })
  const arrow = svg('svg', { width: '20', height: '20', viewBox: '0 0 20 20' }, svg('path', { d: ARROW }))
  const pointer = el('div', { class: 'pk-agent-pointer', hidden: true }, arrow as unknown as Node)
  const pill = el('div', { class: 'pk-agent-pill', hidden: true })
  const layer = el('div', { class: 'pk-agent', 'aria-hidden': 'true', hidden: true }, lines as unknown as Node, pointer, pill)

  /** The rings and lines on show, each with the cancelling of its own end. */
  const marks = new Map<Element, () => void>()
  let cancelFade: (() => void) | null = null
  /** The point the word is beside. */
  let beside: Point | null = null
  /** The computer whose actions are shown. */
  let spaceId: string | null = null

  function mark(parent: Element, node: Element, ms: number): void {
    parent.append(node)
    marks.set(
      node,
      setTimer(() => {
        marks.delete(node)
        node.remove()
      }, ms)
    )
  }

  function unmark(): void {
    for (const [node, cancel] of marks) {
      cancel()
      node.remove()
    }
    marks.clear()
  }

  /** Lays the layer exactly over the drawn picture, and answers its size. */
  function fit(): Size {
    const picture = drawnRect(surface.canvas.getBoundingClientRect(), surface.canvas)
    const around = layer.parentElement!.getBoundingClientRect()
    layer.style.left = `${picture.left - around.left}px`
    layer.style.top = `${picture.top - around.top}px`
    layer.style.width = `${picture.width}px`
    layer.style.height = `${picture.height}px`
    return picture
  }

  /** The layer must be on show, or the word has no size. */
  function placeWord(picture: Size): void {
    if (pill.hidden) return
    const point = beside && { x: beside.x * picture.width, y: beside.y * picture.height }
    const { left, top } = pillPlace(point, picture, { width: pill.offsetWidth, height: pill.offsetHeight })
    pill.style.left = `${left}px`
    pill.style.top = `${top}px`
  }

  /** Gone at once, with nothing left to run. */
  function hide(): void {
    cancelFade?.()
    cancelFade = null
    unmark()
    layer.classList.toggle('pk-agent--leaving', false)
    layer.hidden = pointer.hidden = pill.hidden = true
  }

  function fadeLater(): void {
    cancelFade?.()
    layer.classList.toggle('pk-agent--leaving', false)
    cancelFade = setTimer(() => {
      layer.classList.toggle('pk-agent--leaving', true)
      cancelFade = setTimer(hide, LEAVE_MS)
    }, STAYS_MS)
  }

  function show({ point, line, rings, word }: Step): void {
    const picture = fit()
    fadeLater()
    if (!point) unmark()
    // Placed before it is shown, so that it does not glide from where it last was.
    if (point) {
      // A drag jumps to where it begins.
      pointer.className = line ? 'pk-agent-pointer pk-agent-pointer--jump' : 'pk-agent-pointer'
      put(pointer, point)
    }
    pointer.hidden = !point
    layer.hidden = false
    beside = line?.from ?? point
    pill.className = 'pk-agent-pill'
    pill.hidden = !word
    setText(pill, word ? AGENT_WORDS[word] : '')
    placeWord(picture)
    if (line) {
      void pointer.offsetWidth // the browser takes the start as where the move begins
      pointer.className = 'pk-agent-pointer pk-agent-pointer--drag'
      put(pointer, line.to)
      // The word goes along, so that it stays beside the pointer.
      pill.className = 'pk-agent-pill pk-agent-pill--drag'
      beside = line.to
      placeWord(picture)
      const ends = { x1: percent(line.from.x), y1: percent(line.from.y), x2: percent(line.to.x), y2: percent(line.to.y) }
      const drawn = svg('line', { class: 'pk-agent-line', ...ends, pathLength: '1' })
      mark(lines, drawn, still() ? LINE_FADE_MS : DRAG_MS + LINE_FADE_MS)
    }
    for (let i = 0; point && i < rings; i++) {
      const ring = el('div', { class: i ? 'pk-agent-ring pk-agent-ring--again' : 'pk-agent-ring' })
      put(ring, point)
      mark(layer, ring, still() ? RING_MS : RING_MS + i * RING_APART_MS)
    }
  }

  const playback = createPlayback({ setTimer, show, clear: hide })

  function stop(): void {
    playback.stop()
    hide()
  }

  const allowed = () =>
    mayShow({
      viewer: surface.viewer,
      space: surface.space,
      health: surface.store.snapshot?.health.state ?? null,
      lost: surface.store.lost,
      busy: surface.busy
    })

  const unsubscribe = [
    surface.onAgent((actions) => {
      if (!allowed()) return
      spaceId = surface.space!.id
      playback.play(actions)
    }),
    surface.onChange(() => {
      if (!allowed() || surface.space!.id !== spaceId) stop()
    })
  ]
  /** The picture has moved or changed shape: the pointer and its word go to their places at once. */
  function refit(): void {
    if (layer.hidden) return
    pointer.className = 'pk-agent-pointer pk-agent-pointer--jump' // or a drag leaves it behind its word
    pill.className = 'pk-agent-pill'
    placeWord(fit())
  }
  const sized = new view.ResizeObserver(refit)
  sized.observe(surface.canvas)
  // A picture of another shape in the same box: only the canvas's own size says so.
  const shaped = new view.MutationObserver(refit)
  shaped.observe(surface.canvas, { attributes: true, attributeFilter: ['width', 'height'] })

  /** A hidden page shows nothing of it, and nothing comes back until the next action. */
  function onVisibility(): void {
    if (surface.document.visibilityState === 'hidden') stop()
  }
  surface.document.addEventListener('visibilitychange', onVisibility)

  return {
    element: layer,
    dispose(): void {
      for (const off of unsubscribe) off()
      surface.document.removeEventListener('visibilitychange', onVisibility)
      sized.disconnect()
      shaped.disconnect()
      stop()
    }
  }
}
