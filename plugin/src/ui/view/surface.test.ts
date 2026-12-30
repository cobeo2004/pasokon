import { assert, test } from 'orca/testing'
import type { InputEvent, Snapshot, Space } from '../../protocol.ts'
import { done, fail } from '../core/result.ts'
import { selectSpace } from '../core/state/store.ts'
import { fakeClock, settle } from '../testing/fake-clock.ts'
import { frame } from '../testing/frames.ts'
import { short } from '../testing/fake-space.ts'
import { agentLease, askingLease, humanLease, snapshot, space } from '../testing/snapshots.ts'
import { createSurface, type Choose } from './surface.ts'

type Call = { name: string; input: any; options: unknown; at: number }

/** A surface on a fake browser and a worker that does what a test tells it. */
function rig({ kind = 'panel' as 'panel' | 'tab', choose = selectSpace as Choose, spaces = [space('app'), space('web')] } = {}) {
  const clock = fakeClock(1000)
  const calls: Call[] = []
  const posted: Record<string, (payload: any) => void> = {}
  const listeners = new Map<string, Set<() => void>>()
  const events = {
    addEventListener(type: string, run: () => void) {
      listeners.set(type, (listeners.get(type) ?? new Set()).add(run))
    },
    removeEventListener(type: string, run: () => void) {
      listeners.get(type)?.delete(run)
    }
  }
  let focused = 0
  const canvas = {
    width: 0,
    height: 0,
    tabIndex: -1,
    className: '',
    setAttribute() {},
    focus: () => void focused++,
    getContext: () => ({ drawImage() {} })
  }
  const view = {
    ...events,
    performance: { now: clock.now },
    setTimeout: (run: () => void, ms: number) => clock.setTimer(run, ms),
    clearTimeout: (cancel: () => void) => cancel(),
    requestAnimationFrame: (run: () => void) => run(),
    createImageBitmap: async () => ({ width: 640, height: 400, close() {} })
  }
  const document = { ...events, visibilityState: 'visible', defaultView: view, createElement: () => canvas }

  let state: Snapshot = snapshot(1, { spaces })
  let viewers = 0
  let seq = 0
  let rev = 1
  const find = (id: string) => state.spaces.find((s) => s.id === id)!
  /** Changes the worker's Snapshot; `post` sends it, as the worker does unless a post is dropped. */
  function change(id: string, over: Partial<Space>): void {
    state = { ...state, rev: ++rev, spaces: state.spaces.map((s) => (s.id === id ? { ...s, ...over } : s)) }
  }
  const post = () => posted['state.changed']!(state)
  const answers: Record<string, (input: any) => unknown> = {
    'state.get': () => state,
    'viewer.open': () => done({ viewerId: `v${++viewers}` }),
    'viewer.heartbeat': () => ({ rev: state.rev, viewer: 'live' }),
    'viewer.close': () => done(null),
    'viewer.setProfile': () => done(null),
    'viewer.input': () => done(null),
    'lease.take': ({ spaceId }) => {
      change(spaceId, { lease: humanLease(find(spaceId).lease.epoch + 1) })
      return done({ lease: find(spaceId).lease })
    },
    'lease.handBack': ({ spaceId }) => {
      change(spaceId, { lease: agentLease(find(spaceId).lease.epoch + 1) })
      return done({ lease: find(spaceId).lease })
    }
  }
  const external: string[] = []
  /** `down` refuses everything at once; `silent` answers nothing, so only a timeout ends a request. */
  let worker: 'up' | 'down' | 'silent' = 'up'
  let document_: ((doc: unknown) => void) | undefined
  let settings: unknown = undefined
  let settingsChanged: (() => void) | undefined
  const orca = {
    locale: 'en-AU',
    plugin: {
      request(name: string, input?: unknown, options?: unknown) {
        calls.push({ name, input, options, at: clock.now() - 1000 })
        if (worker === 'down') return Promise.reject(Object.assign(new Error('gone'), { code: 'action_failed' }))
        if (worker === 'silent') {
          // As Orca's own bridge does: 30 s unless the call asks for less.
          const wait = (options as { timeoutMs?: number } | undefined)?.timeoutMs ?? 30_000
          return new Promise((_, reject) =>
            clock.setTimer(() => reject(Object.assign(new Error('late'), { code: 'timeout' })), wait)
          )
        }
        return Promise.resolve().then(() => answers[name]!(input))
      },
      on(event: string, handler: (payload: any) => void) {
        posted[event] = handler
        return { dispose: () => delete posted[event] }
      }
    },
    settings: {
      get: async () => {
        if (settings === undefined) throw Object.assign(new Error('no'), { code: 'capability_denied' })
        return settings
      },
      onDidChange(listener: () => void) {
        settingsChanged = listener
        return { dispose() {} }
      }
    },
    shell: { openExternal: (url: string) => (external.push(url), Promise.resolve({ opened: true })) },
    document: {
      onDidChange(handler: (doc: unknown) => void) {
        document_ = handler
        return { dispose() {} }
      }
    }
  }

  const surface = createSurface({ kind, orca: orca as never, document: document as never, choose })
  let changes = 0
  surface.onChange(() => changes++)
  const sent = (name: string) => calls.filter((call) => call.name === name).map((call) => call.input)

  const r = {
    clock,
    surface,
    calls,
    sent,
    answers,
    canvas,
    external,
    change,
    post,
    listeners,
    changes: () => changes,
    focused: () => focused,
    worker(next: typeof worker) {
      worker = next
    },
    /** When each `name` was asked, in ms since the surface opened. */
    times: (name: string) => calls.filter((call) => call.name === name).map((call) => call.at),
    opens: () => sent('viewer.open').map((input) => [input.spaceId, input.takeOver]),
    /** The events of every `viewer.input`, flattened to short names. */
    typed: () =>
      sent('viewer.input').flatMap((input) =>
        input.events.map((e: any) => (e.kind === 'key' ? `${e.code}${e.down ? '+' : '-'}` : `${e.kind}@${input.epoch}`))
      ),
    async picture() {
      posted['viewer.frame']!(frame(++seq, { viewerId: `v${viewers}`, codec: 'jpeg', key: true }))
      await settle()
    },
    async ended(why: string) {
      posted['viewer.ended']!({ viewerId: `v${viewers}`, why, message: why })
      await settle()
    },
    async file(text: string) {
      document_!({ content: { kind: 'text', text } })
      await settle()
    },
    async setting(value: unknown) {
      settings = value
      settingsChanged!()
      await settle()
    },
    /** Takes control and gets a picture, so input goes out. */
    async control() {
      await settle()
      await surface.takeControl()
      await settle()
      await r.picture()
    }
  }
  return r
}

const press = (code: string) => ({ key: code, code, repeat: false, shiftKey: false, ctrlKey: false, altKey: false, metaKey: false })

test('opening the surface takes the picture; what it follows afterwards does not', async () => {
  const r = rig()
  await settle()
  assert.deepEqual(r.opens(), [['app', true]])
  // The worker gives up on an open after 8 s; the default 30 s would leave a hung one on screen.
  assert.deepEqual(r.calls.find((call) => call.name === 'viewer.open')!.options, { timeoutMs: 10_000 })
  assert.equal(r.surface.space!.id, 'app')
  assert.equal(r.canvas.tabIndex, 0)
  r.change('app', { status: { kind: 'stopped' } })
  r.post()
  r.answers['state.get'] = () => snapshot(9, { spaces: [space('web')] })
  await r.surface.store.refresh()
  await settle()
  assert.deepEqual(r.opens().at(-1), ['web', false])
})

test('the tab waits for its file, and opening it still takes the picture', async () => {
  const r = rig({
    kind: 'tab',
    choose: (_snapshot, _selection, file) => ({ shownId: file ? JSON.parse(file).spaceId : null, picked: null })
  })
  await settle()
  assert.equal(r.surface.file, undefined)
  assert.deepEqual(r.opens(), [])
  await r.file('{"version":1,"spaceId":"web"}')
  assert.equal(r.surface.file, '{"version":1,"spaceId":"web"}')
  assert.deepEqual(r.opens(), [['web', true]])
})

test('a Space that is not running, or a worker that is not ready, is not opened', async () => {
  const r = rig({
    spaces: [space('app', { status: { kind: 'stopped' } })],
    choose: () => ({ shownId: 'app', picked: null })
  })
  await settle()
  assert.deepEqual(r.opens(), [])
  assert.equal(r.surface.space!.id, 'app')
  r.change('app', { status: { kind: 'running' } })
  r.post()
  await settle()
  assert.deepEqual(r.opens(), [['app', false]], 'by itself by now')
})

test('an ask holds only for its moment: a Space that starts later does not take the picture', async () => {
  const stopped = { status: { kind: 'stopped' as const } }
  // The tab's moment is when its file is in.
  const tab = rig({
    kind: 'tab',
    spaces: [space('app', stopped)],
    choose: (_snapshot, _selection, file) => ({ shownId: file ? 'app' : null, picked: null })
  })
  await settle()
  await tab.file('{}')
  tab.change('app', { status: { kind: 'running' } })
  tab.post()
  await settle()
  assert.deepEqual(tab.opens(), [['app', false]])

  const panel = rig({ spaces: [space('app'), space('web', stopped)] })
  await settle()
  panel.surface.show('web')
  await settle()
  panel.change('web', { status: { kind: 'running' } })
  panel.post()
  await settle()
  assert.deepEqual(panel.opens(), [['app', true], ['web', false]])
})

test('showing the Space already on screen leaves nothing asked for', async () => {
  const r = rig()
  await settle()
  await r.picture()
  r.surface.show('app')
  await settle()
  r.answers['state.get'] = () => snapshot(9, { spaces: [space('web')] })
  await r.surface.store.refresh()
  await settle()
  assert.deepEqual(r.opens(), [['app', true], ['web', false]])
})

test('show takes the picture; showing the same live Space again does nothing; Show here takes it back', async () => {
  const r = rig()
  await settle()
  await r.picture()
  r.surface.show('web')
  await settle()
  assert.deepEqual(r.opens(), [['app', true], ['web', true]])
  assert.deepEqual(r.sent('viewer.close'), [{ viewerId: 'v1' }])
  await r.picture()
  r.surface.show('web')
  await settle()
  assert.equal(r.opens().length, 2)
  await r.ended('displaced')
  r.surface.showHere()
  await settle()
  assert.deepEqual(r.opens().at(-1), ['web', true])
  await r.ended('displaced')
  r.surface.show('web') // picking it again is asking for it
  await settle()
  assert.equal(r.opens().length, 4)
})

test('take control waits for the answer, then holds it, focuses the canvas and takes input', async () => {
  const r = rig()
  await settle()
  await r.picture()
  let answer!: (value: unknown) => void
  r.answers['lease.take'] = () => new Promise((resolve) => (answer = resolve))
  const taking = r.surface.takeControl()
  await settle()
  assert.equal(r.surface.busy, 'taking')
  assert.equal(r.surface.space!.lease.owner, 'agent', 'nothing is assumed')
  assert.equal(r.surface.controlling, false)
  assert.equal(r.focused(), 0)
  answer(done({ lease: humanLease(2) }))
  assert.equal((await taking).ok, true)
  await settle()
  assert.equal(r.surface.busy, null)
  assert.equal(r.focused(), 1)
})

test('a lease answer counts before any Snapshot says so, and a later Snapshot wins', async () => {
  const r = rig()
  await settle()
  await r.picture()
  r.answers['lease.take'] = () => done({ lease: humanLease(2) }) // the worker's Snapshot lags behind
  r.answers['state.get'] = () => Promise.reject(new Error('gone'))
  await r.surface.takeControl()
  await settle()
  assert.equal(r.surface.space!.lease.owner, 'human')
  r.change('app', { lease: agentLease(3) })
  r.post()
  assert.equal(r.surface.space!.lease.owner, 'agent')
})

test('nothing is sent until the lease is held, and each call carries its epoch and a 5 s timeout', async () => {
  const r = rig()
  await settle()
  await r.picture()
  r.surface.keyDown(press('KeyA'))
  r.surface.pointer({ kind: 'move', x: 0.5, y: 0.5, mods: [] })
  await r.clock.advance(1000)
  assert.deepEqual(r.sent('viewer.input'), [])
  await r.control()
  r.surface.keyDown(press('KeyA'))
  r.surface.keyUp(press('KeyA'))
  await r.clock.advance(1000)
  assert.deepEqual(r.typed(), ['KeyA+', 'KeyA-'])
  assert.deepEqual(r.sent('viewer.input')[0], {
    viewerId: 'v1',
    epoch: 2,
    events: [{ kind: 'key', key: 'KeyA', code: 'KeyA', down: true, repeat: false, mods: [] }]
  })
  assert.deepEqual(r.calls.find((call) => call.name === 'viewer.input')!.options, { timeoutMs: 5000 })
})

const rateLimited = () => Promise.reject(Object.assign(new Error('slow down'), { code: 'rate_limited', retryAfterMs: 8000 }))

test('an Enter waiting on the rate limit is not sent under a later epoch', async () => {
  const r = rig()
  await r.control()
  r.answers['viewer.input'] = rateLimited
  r.surface.keyDown(press('Enter'))
  await r.clock.advance(1000)
  r.answers['viewer.input'] = () => done(null)
  r.change('app', { lease: humanLease(4) }) // handed back and taken again elsewhere
  r.post()
  await r.clock.advance(5000)
  await r.picture()
  await r.clock.advance(5000)
  assert.equal(r.sent('viewer.input').length, 1)
})

test('an Enter waiting on the rate limit is not sent to a later viewer', async () => {
  const r = rig()
  await r.control()
  r.answers['viewer.input'] = rateLimited
  r.surface.keyDown(press('Enter'))
  await r.clock.advance(1000)
  r.answers['viewer.input'] = () => done(null)
  await r.ended('timed_out') // reopens at once
  await r.picture()
  await r.clock.advance(8000)
  assert.equal(r.sent('viewer.input').length, 1)
})

test('lost contact stops input; the lease stays as last known', async () => {
  const r = rig()
  await r.control()
  r.surface.keyDown(press('ShiftLeft'))
  await r.clock.advance(500)
  r.answers['state.get'] = () => Promise.reject(new Error('gone'))
  await r.surface.store.refresh()
  await settle()
  assert.equal(r.surface.store.lost, true)
  assert.equal(r.surface.controlling, false)
  assert.equal(r.surface.space!.lease.owner, 'human')
  r.surface.keyDown(press('KeyA'))
  r.surface.releaseAll()
  await r.clock.advance(100)
  assert.deepEqual(r.typed(), ['ShiftLeft+'])
})

test('a worker that rejects everything is noticed at the second heartbeat', async () => {
  const r = rig()
  await settle()
  await r.picture()
  r.worker('down')
  await r.clock.advance(3900)
  assert.equal(r.surface.store.lost, false)
  await r.clock.advance(200)
  assert.equal(r.surface.store.lost, true)
})

test('a worker that never answers is noticed: heartbeats and state.get are given 5 s', async () => {
  const r = rig()
  await settle()
  r.worker('silent')
  await r.clock.advance(13_900) // heartbeats at 2 and 4 s, the second given up at 9 s, state.get at 14 s
  assert.equal(r.surface.store.lost, false)
  await r.clock.advance(200)
  assert.equal(r.surface.store.lost, true)
  for (const name of ['viewer.heartbeat', 'state.get'])
    assert.deepEqual(r.calls.filter((call) => call.name === name).at(-1)!.options, { timeoutMs: 5000 }, name)
})

test('one failed heartbeat alone does nothing', async () => {
  const r = rig()
  await settle()
  let beats = 0
  r.answers['viewer.heartbeat'] = () => {
    if (++beats === 2) throw new Error('one')
    return { rev: 1, viewer: 'live' }
  }
  await r.clock.advance(12_000)
  assert.deepEqual(r.times('state.get'), [0])
  assert.equal(r.surface.store.lost, false)
})

test('rate limited heartbeats never show lost contact', async () => {
  const r = rig()
  await settle()
  r.answers['viewer.heartbeat'] = () => rateLimited()
  await r.clock.advance(60_000)
  assert.deepEqual(r.times('state.get'), [0])
  assert.equal(r.surface.store.lost, false)
})

test('while contact is lost, heartbeats that go on failing do not cut the retries short', async () => {
  const r = rig()
  await settle()
  r.worker('down')
  await r.clock.advance(28_000)
  // At the second heartbeat, then after 1, 2, 4, 8 and 8 s.
  assert.deepEqual(r.times('state.get'), [0, 4000, 5000, 7000, 11_000, 19_000, 27_000])
})

test('contact comes back and the picture given up on is opened again, without taking over', async () => {
  const r = rig()
  await settle()
  await r.picture()
  r.worker('down')
  await r.clock.advance(15_000)
  assert.equal(r.surface.viewer.kind, 'failed', 'nothing to watch, and the reopen was refused')
  r.worker('up')
  await r.clock.advance(8000)
  assert.equal(r.surface.store.lost, false)
  assert.deepEqual(r.opens().at(-1), ['app', false])
  await r.picture()
  assert.equal(r.surface.viewer.kind, 'live')
})

test('an open still unanswered when contact comes back gets one more try', async () => {
  const r = rig()
  await settle()
  await r.picture()
  r.worker('silent')
  await r.clock.advance(14_200) // lost; the reopen sent at 10 s is still unanswered
  r.worker('up')
  await r.clock.advance(7000)
  assert.equal(r.surface.store.lost, false)
  assert.equal(r.surface.viewer.kind, 'connecting')
  assert.deepEqual(r.opens().at(-1), ['app', false])
  await r.picture()
  assert.equal(r.surface.viewer.kind, 'live')
})

test('hand back sends the releases before lease.handBack, with the note and the epoch', async () => {
  const r = rig()
  await r.control()
  r.surface.keyDown(press('ShiftLeft'))
  r.surface.pointer({ kind: 'button', button: 'left', down: true, x: 0.5, y: 0.5, mods: [] })
  await r.clock.advance(500)
  r.surface.externalOpened = true
  const back = r.surface.handBack('signed in')
  assert.equal(r.surface.controlling, false, 'no more input')
  r.surface.keyDown(press('KeyZ'))
  assert.equal((await back).ok, true)
  await settle()
  assert.deepEqual(r.typed(), ['ShiftLeft+', 'button@2', 'button@2', 'ShiftLeft-'])
  const names = r.calls.map((call) => call.name)
  assert.ok(names.lastIndexOf('viewer.input') < names.indexOf('lease.handBack'))
  assert.deepEqual(r.sent('lease.handBack'), [{ spaceId: 'app', epoch: 2, note: 'signed in' }])
  assert.equal(r.surface.space!.lease.owner, 'agent')
  assert.equal(r.surface.externalOpened, false)
})

test('hand back goes ahead when the releases do not drain in time', async () => {
  const r = rig()
  await r.control()
  r.answers['viewer.input'] = () => new Promise(() => {})
  r.surface.keyDown(press('ShiftLeft'))
  const back = r.surface.handBack('')
  await r.clock.advance(2000)
  assert.equal((await back).ok, true)
  assert.equal(r.sent('lease.handBack').length, 1)
})

test('a failed hand back answers why, and can be tried again', async () => {
  const r = rig()
  await r.control()
  r.answers['lease.handBack'] = () => fail('backend_failed', 'The computer did not answer.')
  const first = await r.surface.handBack('note')
  assert.deepEqual(first, fail('backend_failed', 'The computer did not answer.'))
  assert.equal(r.surface.leaseError, 'The computer did not answer.')
  assert.equal(r.surface.busy, null)
  assert.equal(r.surface.space!.lease.owner, 'human')
  r.answers['lease.handBack'] = () => Promise.reject(new Error('timeout'))
  const second = await r.surface.handBack('note')
  assert.equal(!second.ok && second.error.code, 'backend_failed')
})

test('a failed send is shown until input works again or the lease moves', async () => {
  const r = rig()
  await r.control()
  const broken = () => fail('backend_failed', 'The computer did not answer.')
  r.answers['viewer.input'] = broken
  r.surface.keyDown(press('KeyA'))
  await r.clock.advance(500)
  assert.equal(r.surface.inputError, 'The computer did not answer.')
  r.answers['viewer.input'] = () => done(null)
  r.surface.keyDown(press('KeyB'))
  await r.clock.advance(500)
  assert.equal(r.surface.inputError, null)
  r.answers['viewer.input'] = broken
  r.surface.keyDown(press('KeyC'))
  await r.clock.advance(500)
  r.change('app', { lease: agentLease(3) })
  r.post()
  assert.equal(r.surface.inputError, null)
})

test('the external viewer note stays while control comes to the person, and goes when it leaves them', async () => {
  const r = rig()
  await settle()
  await r.picture()
  r.surface.externalOpened = true // opened to watch, before taking control
  r.change('app', { lease: askingLease(2) })
  r.post()
  await r.surface.takeControl()
  await settle()
  assert.equal(r.surface.space!.lease.owner, 'human')
  assert.equal(r.surface.externalOpened, true, 'hand back will close it, so the note box says so')
  r.change('app', { lease: agentLease(4) })
  r.post()
  assert.equal(r.surface.externalOpened, false)

  // A Snapshot that skips the time someone else had it still says control left the person.
  await r.surface.takeControl()
  await settle()
  r.surface.externalOpened = true
  r.change('app', { lease: humanLease(7) })
  r.post()
  assert.equal(r.surface.externalOpened, false)

  r.surface.externalOpened = true
  r.surface.show('web')
  assert.equal(r.surface.externalOpened, false, 'another Space')
})

test('openExternal reaches Orca in the same tick as the press', async () => {
  const r = rig()
  void r.surface.openExternal('http://127.0.0.1:9/x')
  assert.deepEqual(r.external, ['http://127.0.0.1:9/x'])
})

test('the idle minutes come from the setting, and are unknown when it cannot be read', async () => {
  const r = rig()
  await settle()
  assert.equal(r.surface.idleMinutes, null)
  await r.setting(45)
  assert.equal(r.surface.idleMinutes, 45)
  for (const wrong of [0, 1.5, '30']) {
    await r.setting(wrong)
    assert.equal(r.surface.idleMinutes, null)
  }
})

test('onChange is told of a new Snapshot and of the picture, not of every frame', async () => {
  const r = rig()
  await settle()
  await r.picture()
  const before = r.changes()
  await r.picture()
  await r.picture()
  assert.equal(r.changes(), before)
  r.change('app', { name: 'renamed' })
  r.post()
  assert.ok(r.changes() > before)
})

test('leaving the page closes the viewer and stops everything', async () => {
  const r = rig()
  await settle()
  await r.picture()
  for (const run of r.listeners.get('pagehide')!) run()
  await r.clock.advance(60_000)
  assert.deepEqual(r.sent('viewer.close'), [{ viewerId: 'v1' }])
  assert.equal(r.sent('viewer.heartbeat').length, 0)
  assert.equal(r.clock.pending(), 0)
  assert.deepEqual([...r.listeners.values()].map((set) => set.size).filter(Boolean), [])
})

test('why a lease change failed is kept for the strip until the next try; a stale lease says nothing', async () => {
  const r = rig()
  await settle()
  r.answers['lease.take'] = () => fail('backend_failed', 'The computer did not answer.')
  await r.surface.takeControl()
  assert.equal(r.surface.leaseError, 'The computer did not answer.')
  r.answers['lease.take'] = () => fail('stale_lease', 'moved on')
  const taking = r.surface.takeControl()
  assert.equal(r.surface.leaseError, null, 'cleared by the next try')
  await taking
  assert.equal(r.surface.leaseError, null)
})

/** The events of every `viewer.input`, as `KeyA+` and `left-`. */
const keysSent = (r: ReturnType<typeof rig>) => r.sent('viewer.input').flatMap((input) => input.events.map(short))
const hold = (r: ReturnType<typeof rig>) => {
  r.surface.keyDown(press('ShiftLeft'))
  r.surface.pointer({ kind: 'button', button: 'left', down: true, x: 0.5, y: 0.5, mods: [] })
}
/** Answers with `value` after `ms` on the fake clock. */
const after = <T>(r: ReturnType<typeof rig>, ms: number, value: () => T) =>
  new Promise<T>((resolve) => r.clock.setTimer(() => resolve(value()), ms))
/** How many `viewer.input` calls came after `lease.handBack` was asked. */
const sentAfterHandBack = (r: ReturnType<typeof rig>) =>
  r.calls.slice(r.calls.findIndex((call) => call.name === 'lease.handBack') + 1).filter((call) => call.name === 'viewer.input').length
const rateLimit = (retryAfterMs: number) => () =>
  Promise.reject(Object.assign(new Error('slow down'), { code: 'rate_limited', retryAfterMs }))

test('what is held through a short loss of contact is let go when it returns', async () => {
  const r = rig()
  await r.control()
  hold(r)
  await r.clock.advance(500)
  const get = r.answers['state.get']!
  r.answers['state.get'] = () => Promise.reject(new Error('gone'))
  await r.surface.store.refresh()
  await settle()
  assert.equal(r.surface.store.lost, true)
  r.surface.releaseAll() // the window loses focus meanwhile: nothing can go yet
  await r.clock.advance(500)
  assert.deepEqual(keysSent(r), ['ShiftLeft+', 'left+'])
  r.answers['state.get'] = get
  await r.clock.advance(1000)
  assert.equal(r.surface.store.lost, false)
  assert.deepEqual(keysSent(r), ['ShiftLeft+', 'left+', 'left-', 'ShiftLeft-'])
})

test('a new lease or viewer met while contact is lost still clears what is held', async () => {
  for (const moved of ['lease', 'viewer']) {
    const r = rig()
    await r.control()
    hold(r)
    await r.clock.advance(500)
    const get = r.answers['state.get']!
    r.answers['state.get'] = () => Promise.reject(new Error('gone'))
    await r.surface.store.refresh()
    await settle()
    if (moved === 'lease') {
      r.change('app', { lease: humanLease(9) })
      r.post()
    } else await r.ended('timed_out')
    r.answers['state.get'] = get
    await r.clock.advance(1000)
    await r.picture()
    assert.deepEqual(keysSent(r), ['ShiftLeft+', 'left+'], moved)
  }
})

test('nothing goes to a Space that is not running, and what it holds is let go when it runs again', async () => {
  const r = rig()
  await r.control()
  hold(r)
  await r.clock.advance(500)
  r.change('app', { status: { kind: 'busy', op: 'starting' } })
  r.post()
  assert.equal(r.surface.controlling, false)
  r.surface.keyDown(press('KeyA'))
  r.surface.releaseAll()
  await r.clock.advance(500)
  assert.deepEqual(keysSent(r), ['ShiftLeft+', 'left+'])
  r.change('app', { status: { kind: 'running' } })
  r.post()
  await r.clock.advance(500)
  assert.deepEqual(keysSent(r), ['ShiftLeft+', 'left+', 'left-', 'ShiftLeft-'])
})

test('nothing leaves once the hand back is asked for, though the queue did not drain; a failed one pays', async () => {
  const r = rig()
  await r.control()
  r.surface.keyDown(press('ShiftLeft'))
  await r.clock.advance(500)
  r.answers['viewer.input'] = rateLimit(5000)
  r.surface.keyDown(press('KeyA'))
  r.answers['lease.handBack'] = () => after(r, 8000, () => fail('backend_failed', 'The computer did not answer.'))
  const back = r.surface.handBack('')
  await r.clock.advance(2000)
  assert.equal(r.sent('lease.handBack').length, 1)
  r.answers['viewer.input'] = () => done(null)
  r.surface.releaseAll() // the window loses focus while the answer is awaited
  await r.clock.advance(4000)
  await r.picture() // or a silent picture is opened again, and a new viewer owes nothing
  await r.clock.advance(3900)
  assert.equal(sentAfterHandBack(r), 0)
  await r.clock.advance(200)
  assert.equal((await back).ok, false)
  await settle()
  assert.deepEqual(keysSent(r).slice(-2), ['KeyA-', 'ShiftLeft-'])
})

test('a release still being retried does not go out after the hand back is asked for', async () => {
  const r = rig()
  await r.control()
  r.surface.keyDown(press('ShiftLeft'))
  await r.clock.advance(500)
  r.answers['viewer.input'] = () => fail('backend_failed', 'The link dropped.')
  r.answers['lease.handBack'] = () => after(r, 4000, () => done({ lease: agentLease(3) }))
  const back = r.surface.handBack('')
  await r.clock.advance(5000)
  assert.equal((await back).ok, true)
  assert.equal(sentAfterHandBack(r), 0)
})

test('what the person asked for by opening the surface lasts 2 s, however late the first answer is', async () => {
  for (const [late, takes] of [[1900, true], [3000, false]] as const) {
    const r = rig()
    const get = r.answers['state.get']!
    r.answers['state.get'] = () => after(r, late, () => get(undefined))
    await r.clock.advance(late)
    await settle()
    assert.deepEqual(r.opens(), [['app', takes]], `answered at ${late} ms`)
  }
  const tab = rig({ kind: 'tab', choose: (_snapshot, _selection, file) => ({ shownId: file ? 'app' : null, picked: null }) })
  await tab.clock.advance(2500)
  await tab.file('{}')
  assert.deepEqual(tab.opens(), [['app', false]], 'the tab counts from when it was made')
})

test('a retried open counts the 2 s from when the person asked, not from the first try', async () => {
  const r = rig()
  const get = r.answers['state.get']!
  r.answers['state.get'] = () => after(r, 1500, () => get(undefined))
  r.answers['viewer.open'] = rateLimit(1000)
  await r.clock.advance(1500)
  r.answers['viewer.open'] = () => done({ viewerId: 'v1' })
  await r.clock.advance(1000)
  assert.deepEqual(r.opens(), [['app', true], ['app', false]])
})

test('why a take or hand back failed is not shown on another Space', async () => {
  const r = rig()
  await settle()
  await r.picture()
  r.answers['lease.take'] = () => after(r, 500, () => fail('backend_failed', 'The computer did not answer.'))
  const taking = r.surface.takeControl()
  r.surface.show('web')
  await r.clock.advance(500)
  await taking
  assert.equal(r.surface.space!.id, 'web')
  assert.equal(r.surface.leaseError, null)
})

test('the external viewer note goes when a request is handed back without taking control', async () => {
  const r = rig()
  await settle()
  r.change('app', { lease: askingLease(2) })
  r.post()
  r.surface.externalOpened = true // opened to look at what is asked
  await r.surface.handBack('')
  await settle()
  assert.equal(r.surface.space!.lease.owner, 'agent')
  assert.equal(r.surface.externalOpened, false)
})

test('the external viewer note goes when the shown Space changes, whoever holds it', async () => {
  const r = rig()
  await settle()
  r.surface.externalOpened = true
  r.surface.show('web')
  assert.equal(r.surface.externalOpened, false)
})

test('typing lost because a hand back failed after a long rate limit is said, and stays said', async () => {
  const r = rig()
  await r.control()
  r.answers['viewer.input'] = rateLimit(5000)
  r.surface.keyDown(press('KeyA'))
  await r.clock.advance(100)
  r.answers['lease.handBack'] = () => fail('backend_failed', 'The computer did not answer.')
  const back = r.surface.handBack('')
  r.answers['viewer.input'] = () => done(null)
  await r.clock.advance(2000)
  assert.equal((await back).ok, false)
  await r.clock.advance(1000)
  assert.deepEqual(keysSent(r).slice(-1), ['KeyA-'], 'what is owed went')
  assert.equal(r.surface.inputError, 'Something went wrong with this computer.', 'and a release getting through says nothing')
  r.surface.keyDown(press('KeyB'))
  await r.clock.advance(500)
  assert.equal(r.surface.inputError, null, 'until something the person does gets there')
})

test('a failed hand back that lost no typing says nothing of input', async () => {
  const r = rig()
  await r.control()
  r.surface.keyDown(press('ShiftLeft'))
  await r.clock.advance(500)
  r.answers['lease.handBack'] = () => fail('backend_failed', 'The computer did not answer.')
  await r.surface.handBack('')
  await r.clock.advance(500)
  assert.equal(r.surface.inputError, null)
})

const move: InputEvent = { kind: 'move', x: 0.5, y: 0.5, mods: [] }
const unanswered = () => fail('backend_failed', 'The computer did not answer.')

test('a move lost after typing was lost keeps the message, and a move that gets through does not clear it', async () => {
  const r = rig()
  await r.control()
  let broken = true
  r.answers['viewer.input'] = () => (broken ? unanswered() : done(null))
  r.surface.keyDown(press('KeyA'))
  await r.clock.advance(100) // the typing fails, and so do the releases it owes
  broken = false
  await r.clock.advance(5000)
  assert.equal(r.surface.inputError, 'The computer did not answer.')
  broken = true
  r.surface.pointer(move)
  await r.clock.advance(500)
  broken = false
  r.surface.pointer(move)
  await r.clock.advance(500)
  assert.equal(r.surface.inputError, 'The computer did not answer.', 'what was lost is still lost')
})

test('a hand back that fails having dropped typing says so through a move, though only movement was lost before', async () => {
  const r = rig()
  await r.control()
  r.answers['viewer.input'] = unanswered
  r.surface.pointer(move)
  await r.clock.advance(100)
  assert.equal(r.surface.inputError, 'The computer did not answer.')
  r.answers['viewer.input'] = rateLimit(5000)
  r.surface.keyDown(press('KeyA'))
  await r.clock.advance(200)
  r.answers['lease.handBack'] = unanswered
  const back = r.surface.handBack('') // the key has not drained when it is dropped
  r.answers['viewer.input'] = () => done(null)
  await r.clock.advance(2000)
  assert.equal((await back).ok, false)
  await r.clock.advance(1000)
  r.surface.pointer(move)
  await r.clock.advance(500)
  assert.equal(r.surface.inputError, 'Something went wrong with this computer.')
})
