// What a whole surface runs against in a test: the canvas and window it touches, and a worker with one
// Space, which a test can cut off, rate limit, make fail or set busy. Its Space holds what reaches it,
// and lets go when the lease or the viewer moves on, as the backend does. It asks its page key of the
// requests only a person may make.

import type { InputEvent, Snapshot, Space } from '../../protocol.ts'
import { done, errorText, fail } from '../core/result.ts'
import type { KeyedRequest } from '../view/surface/page-key.ts'
import type { fakeClock } from './fake-clock.ts'
import { settle } from './fake-clock.ts'
import { frame } from './frames.ts'
import { agentLease, humanLease, snapshot, space } from './snapshots.ts'

// The type holds the list to the requests whose input has `pageKey`.
const KEYED: Record<KeyedRequest, true> = {
  'lease.take': true,
  'lease.handBack': true,
  'viewer.open': true,
  'external.prepare': true,
  'clipboard.send': true,
  'clipboard.fetch': true,
  'space.run': true,
  'orphan.run': true,
  'space.create': true,
  'space.logs': true,
  'project.output': true,
  'project.run': true,
  'project.port': true,
  'credential.list': true,
  'credential.save': true,
  'credential.delete': true,
  'credential.answer': true,
  'credential.leftOver': true
}

export function fakeHost(
  clock: ReturnType<typeof fakeClock>,
  /** A whole number below its argument, from the test's seed. */
  chance: (below: number) => number
) {
  let app: Space = space('app')
  let rev = 1
  let seq = 0
  let viewer: string | null = null
  let viewers = 0
  let handing = false
  const until = { offline: 0, limited: 0, failing: 0, busy: 0 }
  let offlineCode = 'timeout'
  const onSpace = new Set<string>()
  let health: Snapshot['health']['state'] = 'ok'
  /** The key in the store and the one asked for. Null on a Mac that cannot encrypt. */
  let key: string | null = 'host-key-1'
  let keys = 1
  const current = () => snapshot(rev, { spaces: [app], health: { state: health, checks: [] } })
  const posts: Record<string, (payload: any) => void> = {}
  let hear: (name: string, input: any) => void = () => {}

  const later = <T>(ms: number, run: () => T) => new Promise<T>((resolve) => clock.setTimer(() => resolve(run()), ms))
  const refuse = (code: string, retryAfterMs: number) =>
    Promise.reject(Object.assign(new Error(code), { code, retryAfterMs }))
  const stale = () => fail('stale_lease', 'The lease moved on.')

  function change(over: Partial<Space>): void {
    if (over.lease && over.lease.epoch !== app.lease.epoch) onSpace.clear()
    app = { ...app, ...over }
    rev++
    posts['state.changed']?.(current())
  }

  function apply(events: InputEvent[]): void {
    for (const event of events) {
      if (event.kind !== 'key' && event.kind !== 'button') continue
      const id = event.kind === 'key' ? event.code : event.button
      if (event.down) onSpace.add(id)
      else onSpace.delete(id)
    }
  }

  function input({ viewerId, epoch, events }: { viewerId: string; epoch: number; events: InputEvent[] }) {
    if (clock.now() < until.limited) return refuse('rate_limited', chance(1500))
    const latency = chance(4) === 0 ? chance(3000) : chance(120)
    if (clock.now() < until.failing) {
      if (chance(2) === 0) apply(events) // a failed send may still have got there
      return later(latency, () => fail('backend_failed', 'The link dropped.'))
    }
    const old = app.lease.owner !== 'human' || app.lease.epoch !== epoch || viewerId !== viewer
    if (!old) apply(events)
    return later(latency, () => (old ? stale() : done(null)))
  }

  function handBack({ epoch }: { epoch: number }) {
    handing = true
    return later(chance(2500), () => {
      handing = false
      if (app.lease.owner === 'agent' || app.lease.epoch !== epoch) return stale()
      if (chance(3) === 0) return fail('backend_failed', 'The computer did not answer.')
      change({ lease: agentLease(app.lease.epoch + 1) })
      return done({ lease: app.lease })
    })
  }

  function request(name: string, asked: any): Promise<unknown> {
    hear(name, asked)
    if (clock.now() < until.offline) return refuse(name === 'state.get' ? offlineCode : 'timeout', 500)
    if (name === 'state.get') return Promise.resolve(current())
    if (name === 'viewer.heartbeat') return Promise.resolve({ rev, viewer: 'live' })
    if (Object.hasOwn(KEYED, name) && key !== null && asked?.pageKey !== key) {
      return Promise.resolve(fail('not_from_page', errorText('not_from_page')))
    }
    if (name === 'viewer.input') return input(asked)
    if (name === 'lease.handBack') return handBack(asked)
    if (name === 'lease.take') {
      return later(chance(500), () => {
        if (app.lease.owner !== 'human') change({ lease: humanLease(app.lease.epoch + 1) })
        return done({ lease: app.lease })
      })
    }
    if (name === 'viewer.open' || name === 'viewer.close') onSpace.clear()
    if (name !== 'viewer.open') return Promise.resolve(done(null))
    viewer = `v${++viewers}`
    return Promise.resolve(done({ viewerId: viewer }))
  }

  const handlers: Record<string, ((event: any) => void)[]> = {}
  const fire = (type: string, event: object = {}) => {
    for (const run of handlers[type] ?? []) run(event)
  }
  let focused = false
  const canvas = {
    width: 0,
    height: 0,
    tabIndex: -1,
    className: '',
    setAttribute() {},
    setPointerCapture() {},
    getContext: () => ({ drawImage() {} }),
    // Square, so a 16:10 picture leaves a strip above and below it: it covers y 150 to 650.
    getBoundingClientRect: () => ({ left: 0, top: 0, width: 800, height: 800 }),
    addEventListener(type: string, run: (event: any) => void) {
      ;(handlers[type] ??= []).push(run)
    },
    focus: () => void (focused = true),
    blur() {
      if (!focused) return
      focused = false
      fire('blur')
    }
  }
  const events = { addEventListener() {}, removeEventListener() {} }
  const view = {
    ...events,
    performance: { now: clock.now },
    setTimeout: (run: () => void, ms: number) => clock.setTimer(run, ms),
    clearTimeout: (cancel: () => void) => cancel(),
    requestAnimationFrame: (run: () => void) => run(),
    createImageBitmap: async () => ({ width: 640, height: 400, close() {} })
  }
  const document = { ...events, visibilityState: 'visible', defaultView: view, createElement: () => canvas, body: {}, activeElement: null, hasFocus: () => true }
  const secrets = {
    get: (_name: string) => (key === null ? Promise.reject(new Error('no secrets')) : Promise.resolve(key)),
    set: async () => {},
    delete: async () => {}
  }
  const orca = {
    locale: 'en-AU',
    secrets,
    plugin: {
      request,
      on(event: string, handler: (payload: any) => void) {
        posts[event] = handler
        return { dispose: () => delete posts[event] }
      }
    },
    settings: { get: () => Promise.reject(new Error('not granted')), onDidChange: () => ({ dispose() {} }) }
  }

  return {
    orca,
    document,
    canvas,
    fire,
    change,
    /** Keys by code and buttons by name that the Space has down. */
    onSpace,
    get focused() {
      return focused
    },
    /** The Space as the worker has it. */
    get app() {
      return app
    },
    /** True while a `lease.handBack` is unanswered. */
    get handing() {
      return handing
    },
    /** Hears every request as the UI makes it. */
    listen(listener: typeof hear): void {
      hear = listener
    },
    /** A new page key, as a restart of the worker writes. */
    rekey(): void {
      key = `host-key-${++keys}`
    },
    /** A Mac that cannot encrypt: every read fails and no key is asked for. */
    noSecrets(): void {
      key = null
    },
    /** Every request fails from now; a `state.get` with `code`. */
    cutOff(ms: number, code: 'timeout' | 'rate_limited'): void {
      until.offline = clock.now() + ms
      offlineCode = code
    },
    /** Whether pasokon can run computers, posted as the worker posts a change. */
    setHealth(state: typeof health): void {
      health = state
      change({})
    },
    rateLimit(ms: number): void {
      until.limited = clock.now() + ms
    },
    failInput(ms: number): void {
      until.failing = clock.now() + ms
    },
    busy(ms: number): void {
      until.busy = clock.now() + ms
      change({ status: { kind: 'busy', op: 'starting' } })
    },
    heal(): void {
      until.offline = until.limited = until.failing = until.busy = 0
    },
    /** Time passes, a busy Space comes back when due, and a picture arrives. */
    async wait(ms: number): Promise<void> {
      await clock.advance(ms)
      if (app.status.kind === 'busy' && clock.now() >= until.busy) change({ status: { kind: 'running' } })
      if (viewer) posts['viewer.frame']?.(frame(++seq, { viewerId: viewer, codec: 'jpeg', key: true }))
      await settle()
    }
  }
}
