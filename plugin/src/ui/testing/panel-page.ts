// The whole sidebar panel on a page, for tests of how `panel.ts` joins its parts: a worker whose
// Snapshot a test changes and whose other requests it answers by hand. There is no picture to draw.

import type { Snapshot } from '../../protocol.ts'
import { done } from '../core/result.ts'
import { startPanel } from '../panel/panel.ts'
import { fakeClock, settle } from './fake-clock.ts'
import type { FakeElement, fakeDocument } from './fake-dom.ts'
import { buttons, press, seen, withClass } from './fake-surface.ts'

/** What a canvas is asked for, and a page's view, over what the fake DOM has. */
function withPicture(document: ReturnType<typeof fakeDocument>, clock: ReturnType<typeof fakeClock>): void {
  const create = document.createElement
  document.createElement = (tag) => {
    const node = create(tag)
    node.style = {}
    if (tag === 'canvas') {
      Object.assign(node, { width: 0, height: 0, getContext: () => ({ drawImage() {} }), setPointerCapture() {} })
    }
    return node
  }
  Object.assign(document.defaultView, {
    performance: { now: clock.now },
    setTimeout: (run: () => void, ms: number) => clock.setTimer(run, ms),
    clearTimeout: (cancel: () => void) => void (typeof cancel === 'function' && cancel()),
    requestAnimationFrame: (run: () => void) => run(),
    addEventListener() {},
    removeEventListener() {}
  })
  Object.assign(document, { visibilityState: 'visible' })
  // Nothing here has a size to watch.
  Object.assign(globalThis, { ResizeObserver: class { observe() {} } })
}

export async function panelPage(document: ReturnType<typeof fakeDocument>, first: Snapshot) {
  const clock = fakeClock(1000)
  withPicture(document, clock)
  let current = first
  const calls: [string, any][] = []
  const waiting: ((answer: unknown) => void)[] = []
  const posts: Record<string, (payload: unknown) => void> = {}
  const orca = {
    locale: 'en-AU',
    plugin: {
      request(name: string, input: unknown) {
        if (name === 'state.get') return Promise.resolve(current)
        if (name === 'viewer.heartbeat') return Promise.resolve({ rev: current.rev, viewer: 'live' })
        if (name.startsWith('viewer.')) return Promise.resolve(done({ viewerId: 'v1' }))
        calls.push([name, input])
        return new Promise((resolve) => waiting.push(resolve))
      },
      on(event: string, handler: (payload: unknown) => void) {
        posts[event] = handler
        return { dispose: () => delete posts[event] }
      }
    },
    settings: { get: () => Promise.reject(new Error('not granted')), onDidChange: () => ({ dispose() {} }) }
  }
  startPanel({ orca: orca as never, document: document as never })
  await settle()

  const body = document.body
  return {
    clock,
    calls,
    body,
    button: (label: string, under: FakeElement = body) => buttons(under, label)[0]!,
    part: (name: string) => withClass(body, name)[0]!,
    field: (id: string) => body.all((node) => node.id === id)[0]!,
    /** The name over the shown computer. */
    shown: () => body.all((node) => node.className.includes('pk-heading') && seen(node))[0]?.textContent ?? null,
    /** Picks a computer in the list, as a person does. */
    pick(id: string): void {
      press(body.all((node) => node.getAttribute('data-id') === id && node.className === 'pk-computer')[0]!)
    },
    /** Answers the oldest request still waiting, or the one that many after it. */
    async answer(value: unknown, after = 0): Promise<void> {
      waiting.splice(after, 1)[0]!(value)
      await settle()
    },
    /** The worker posts its next Snapshot. */
    async next(over: Partial<Snapshot>): Promise<void> {
      current = { ...current, ...over, rev: current.rev + 1 }
      posts['state.changed']!(current)
      await settle()
    }
  }
}
