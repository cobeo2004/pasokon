// A whole page's browser and worker, for the rigs of both pages: a worker whose Snapshot a test
// changes and whose other requests it answers by hand. There is no picture to draw.

import type { Snapshot } from '../../protocol.ts'
import { done } from '../core/result.ts'
import { fakeClock, settle } from './fake-clock.ts'
import type { fakeDocument } from './fake-dom.ts'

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
    removeEventListener() {},
    MutationObserver: class { observe() {} }
  })
  Object.assign(document, { visibilityState: 'visible', hasFocus: () => true })
  // Nothing here has a size to watch.
  Object.assign(globalThis, { ResizeObserver: class { observe() {} } })
}

export function pageHost(document: ReturnType<typeof fakeDocument>, first: Snapshot) {
  const clock = fakeClock(1000)
  withPicture(document, clock)
  let current = first
  const calls: [string, any][] = []
  const waiting: ((answer: unknown) => void)[] = []
  const posts: Record<string, (payload: unknown) => void> = {}
  /** Tells the page its document changed. Only a tab has one. */
  let changeFile: (content: string) => void = () => {}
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
    document: {
      onDidChange(changed: (next: { content: { kind: 'text'; text: string } }) => void) {
        changeFile = (text) => changed({ content: { kind: 'text', text } })
        return { dispose() {} }
      }
    },
    settings: { get: () => Promise.reject(new Error('not granted')), onDidChange: () => ({ dispose() {} }) }
  }

  return {
    orca: orca as never,
    clock,
    calls,
    body: document.body,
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
    },
    async file(content: string): Promise<void> {
      changeFile(content)
      await settle()
    }
  }
}
