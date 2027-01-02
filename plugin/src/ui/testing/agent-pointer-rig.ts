// The agent's pointer layer over a surface a test changes by hand, with a clock it moves and a canvas
// whose box it sizes.

import type { AgentAction, Space } from '../../protocol.ts'
import { createAgentPointer } from '../view/screen/agent-pointer.ts'
import type { Surface } from '../view/surface/surface.ts'
import { fakeClock } from './fake-clock.ts'
import type { FakeElement, fakeDocument } from './fake-dom.ts'
import { space } from './snapshots.ts'

/** A live picture, 640 by 400, in a canvas of 400 by 400 at 10, 20: it is drawn at 10, 95, 400 by 250. */
export function agentPointerRig(document: ReturnType<typeof fakeDocument>, { still = false } = {}) {
  const clock = fakeClock()
  const view = document.defaultView
  let resized = () => {}
  let reshaped = () => {}
  /** What the canvas's MutationObserver was asked to watch. */
  let asked: unknown = null
  let watched = 0
  /** Who listens to the document, for the page being hidden. */
  const listeners = new Set<() => void>()
  Object.assign(document, {
    visibilityState: 'visible',
    addEventListener: (type: string, run: () => void) => void (type === 'visibilitychange' && listeners.add(run)),
    removeEventListener: (type: string, run: () => void) => void (type === 'visibilitychange' && listeners.delete(run))
  })
  Object.assign(view, {
    setTimeout: (run: () => void, ms: number) => clock.setTimer(run, ms),
    clearTimeout: (cancel: () => void) => cancel(),
    matchMedia: () => ({ matches: still }),
    ResizeObserver: class {
      constructor(run: () => void) {
        resized = run
      }
      observe() {
        watched++
      }
      disconnect() {
        watched--
      }
    },
    MutationObserver: class {
      constructor(run: () => void) {
        reshaped = run
      }
      observe(_target: unknown, options: unknown) {
        asked = options
        watched++
      }
      disconnect() {
        watched--
      }
    }
  })
  let box = { left: 10, top: 20, width: 400, height: 400 }
  const canvas = Object.assign(document.createElement('canvas'), { width: 640, height: 400, getBoundingClientRect: () => box })
  const around = document.createElement('div')
  around.getBoundingClientRect = () => ({ left: 10, top: 20, width: 400, height: 400 })
  let changed = () => {}
  let actions: ((list: AgentAction[]) => void) | null = null
  const surface = {
    document: document,
    canvas,
    viewer: { kind: 'live', spaceId: 'app' } as { kind: string; spaceId?: string },
    space: space('app') as Space | null,
    store: { lost: false, snapshot: { health: { state: 'ok' } } },
    busy: null as 'taking' | null,
    onChange: (run: () => void) => ((changed = run), () => void (changed = () => {})),
    onAgent: (run: (list: AgentAction[]) => void) => ((actions = run), () => void (actions = null))
  }
  const pointer = createAgentPointer(surface as unknown as Surface)
  const layer = pointer.element as unknown as FakeElement
  around.append(layer)
  const named = (name: string) => layer.all((node) => node.className.split(' ').includes(name))
  const one = (name: string) => named(name)[0]!
  /** A `line` is an SVG element, whose class is an attribute. */
  const lines = () => layer.all((node) => node.tagName === 'line')
  return {
    clock,
    surface,
    pointer,
    layer,
    named,
    lines,
    watched: () => watched,
    asked: () => asked,
    listening: () => actions !== null,
    listeningForHidden: () => listeners.size,
    post: (...list: AgentAction[]) => actions!(list),
    change: () => changed(),
    resize(next: Partial<typeof box>) {
      box = { ...box, ...next }
      resized()
    },
    /** The page is hidden, or shows again. */
    hide(hidden = true) {
      Object.assign(document, { visibilityState: hidden ? 'hidden' : 'visible' })
      for (const run of listeners) run()
    },
    /** The picture on the canvas takes another shape, in the same box. */
    reshape(next: { width?: number; height?: number }) {
      Object.assign(canvas, next)
      reshaped()
    },
    /** How the pointer is to move: its class. */
    gait: () => one('pk-agent-pointer').className,
    shown: () => !layer.hidden,
    /** Where the pointer's tip is, or null when there is no pointer. */
    tip: () => (one('pk-agent-pointer').hidden ? null : [one('pk-agent-pointer').style.left, one('pk-agent-pointer').style.top]),
    word: () => (one('pk-agent-pill').hidden ? '' : one('pk-agent-pill').textContent),
    pill: () => [one('pk-agent-pill').style.left, one('pk-agent-pill').style.top],
    rings: () => named('pk-agent-ring'),
    leaving: () => layer.className.includes('pk-agent--leaving')
  }
}
