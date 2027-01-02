// A whole page's browser and worker, for the rigs of both pages: a worker whose Snapshot a test
// changes and whose other requests it answers by hand. A picture is drawn only when a test posts one.

import type { Snapshot } from '../../protocol.ts'
import { done } from '../core/result.ts'
import { fakeClock, settle } from './fake-clock.ts'
import type { fakeDocument } from './fake-dom.ts'

/** What a test has the page's browser do otherwise: parts of its view, and the canvas's 2D context. */
export type Browser = { view?: object; context?: () => unknown }

/** The key a page's store holds in these tests. */
export const PAGE_KEY = 'test-page-key'

/** What a canvas is asked for, and a page's view, over what the fake DOM has. */
function withPicture(
  document: ReturnType<typeof fakeDocument>,
  clock: ReturnType<typeof fakeClock>,
  { view, context = () => ({ drawImage() {} }) }: Browser
): void {
  const create = document.createElement
  document.createElement = (tag) => {
    const node = create(tag)
    node.style = {}
    if (tag === 'canvas') {
      Object.assign(node, { width: 0, height: 0, getContext: context, setPointerCapture() {} })
    }
    return node
  }
  Object.assign(document.defaultView, {
    performance: { now: clock.now },
    setTimeout: (run: () => void, ms: number) => clock.setTimer(run, ms),
    clearTimeout: (cancel: () => void) => void (typeof cancel === 'function' && cancel()),
    requestAnimationFrame: (run: () => void) => run(),
    createImageBitmap: async () => ({ width: 640, height: 400, close() {} }),
    MutationObserver: class { observe() {} disconnect() {} },
    ...view
  })
  Object.assign(document, { visibilityState: 'visible', hasFocus: () => true })
  // Nothing here has a size to watch.
  Object.assign(globalThis, { ResizeObserver: class { observe() {} } })
}

export function pageHost(document: ReturnType<typeof fakeDocument>, first: Snapshot, browser: Browser = {}) {
  const clock = fakeClock(1000)
  withPicture(document, clock, browser)
  let current = first
  /** What else `orca.secrets` holds. */
  const secrets = new Map<string, string>()
  const calls: [string, any][] = []
  /** The requests that came with the store's key. */
  const keyed: string[] = []
  const waiting: ((answer: unknown) => void)[] = []
  const posts: Record<string, (payload: unknown) => void> = {}
  /** While true every request fails, heartbeats included. */
  let offline = false
  /** Tells the page its document changed. Only a tab has one. */
  let changeFile: (content: string) => void = () => {}
  const orca = {
    locale: 'en-AU',
    plugin: {
      request(name: string, input: unknown) {
        if (offline) return Promise.reject(Object.assign(new Error('gone'), { code: 'action_failed' }))
        if (name === 'state.get') return Promise.resolve(current)
        if (name === 'viewer.heartbeat') return Promise.resolve({ rev: current.rev, viewer: 'live' })
        if (name.startsWith('viewer.')) return Promise.resolve(done({ viewerId: 'v1' }))
        // The right key is noted apart and left out of the input, so no failed assertion prints it.
        const { pageKey, ...said } = (input ?? {}) as { pageKey?: unknown }
        if (pageKey === PAGE_KEY) keyed.push(name)
        calls.push([name, pageKey === PAGE_KEY ? said : input])
        return new Promise((resolve) => waiting.push(resolve))
      },
      on(event: string, handler: (payload: unknown) => void) {
        posts[event] = handler
        return { dispose: () => delete posts[event] }
      }
    },
    // The page key, whatever else a test puts in the store.
    secrets: {
      get: (key: string) => Promise.resolve(key === 'pageKey' ? PAGE_KEY : (secrets.get(key) ?? null)),
      set: async (key: string, text: string) => void secrets.set(key, text),
      delete: async (key: string) => void secrets.delete(key)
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
    keyed,
    secrets,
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
    },
    /** The worker posts something other than a Snapshot. */
    async post(event: string, payload: unknown): Promise<void> {
      posts[event]?.(payload)
      await settle()
    },
    offline(on: boolean): void {
      offline = on
    }
  }
}
