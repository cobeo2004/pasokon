// The panel's surface: which Space it stays on while a Snapshot is behind, and when lost typing is said.

import { assert, test } from 'orca/testing'
import type { Result, Snapshot, Space } from '../../../protocol.ts'
import { done, fail } from '../../core/result.ts'
import { selectSpace } from '../../core/state/selection.ts'
import { fakeClock, settle } from '../../testing/fake-clock.ts'
import { frame } from '../../testing/frames.ts'
import { agentLease, humanLease, snapshot, space } from '../../testing/snapshots.ts'
import { createSurface } from './surface.ts'

const inWorkspace = (id: string) => space(id, { workspace: { id: `ws-${id}`, name: id } })
const spaces = [inWorkspace('app'), inWorkspace('web')]
const focusedOn = (rev: number, id: string, list: Space[] = spaces) => ({
  ...snapshot(rev, { spaces: list }),
  focused: { id: `ws-${id}`, name: id, local: true }
})

/** A surface on a stand-in browser and a worker whose answers a test may replace. */
function setUp() {
  const clock = fakeClock(1000)
  const posts: Record<string, (payload: any) => void> = {}
  const answers: Record<string, () => unknown> = {
    'state.get': () => focusedOn(1, 'app'),
    'viewer.open': () => done({ viewerId: 'v1' }),
    'viewer.heartbeat': () => ({ rev: 1, viewer: 'live' }),
    'viewer.input': () => done(null),
    'viewer.close': () => done(null),
    'viewer.setProfile': () => done(null),
    'lease.take': () => done({ lease: humanLease(agentLease().epoch + 1) })
  }
  const canvas = { width: 0, height: 0, setAttribute() {}, focus() {}, getContext: () => ({ drawImage() {} }) }
  const events = { addEventListener() {}, removeEventListener() {} }
  const view = {
    ...events,
    performance: { now: clock.now },
    setTimeout: (run: () => void, ms: number) => clock.setTimer(run, ms),
    clearTimeout: (cancel: () => void) => cancel(),
    requestAnimationFrame: (run: () => void) => run(),
    createImageBitmap: async () => ({ width: 640, height: 400, close() {} })
  }
  const orca = {
    locale: 'en-AU',
    plugin: {
      request: (name: string) => Promise.resolve().then(() => answers[name]!()),
      on: (event: string, handler: (payload: any) => void) => ((posts[event] = handler), { dispose() {} })
    },
    settings: { get: async () => null, onDidChange: () => ({ dispose() {} }) }
  }
  const document = { ...events, visibilityState: 'visible', defaultView: view, createElement: () => canvas, body: {}, activeElement: null, hasFocus: () => true }
  const surface = createSurface({ kind: 'panel', orca: orca as never, document: document as never, choose: selectSpace })
  return {
    clock,
    surface,
    answers,
    post: (next: Snapshot) => posts['state.changed']!(next),
    picture: async () => {
      posts['viewer.frame']!(frame(1, { viewerId: 'v1', codec: 'jpeg', key: true }))
      await settle()
    }
  }
}

test('a Snapshot made before Take Control does not move the panel off the Space just taken', async () => {
  const r = setUp()
  await settle()
  assert.equal(r.surface.space?.id, 'app')
  r.answers['state.get'] = () => new Promise(() => {}) // the fresh one has not come
  await r.surface.takeControl()
  r.post(focusedOn(2, 'web'))
  await settle()
  assert.deepEqual([r.surface.space?.id, r.surface.space?.lease.owner], ['app', 'human'])
})

test('a lost mouse move is forgotten at the next input that gets through, even another move', async () => {
  const r = setUp()
  await settle()
  r.answers['state.get'] = () =>
    focusedOn(2, 'app', [space('app', { workspace: spaces[0]!.workspace, lease: humanLease(2) }), spaces[1]!])
  await r.surface.takeControl()
  await settle()
  await r.picture()
  const move = (x: number) => r.surface.pointer({ kind: 'move', x, y: 0.5, mods: [] })

  r.answers['viewer.input'] = () => fail('backend_failed', 'No answer.') as Result<null>
  move(0.2)
  await r.clock.advance(1000)
  assert.equal(r.surface.inputError, 'No answer.')

  r.answers['viewer.input'] = () => done(null)
  move(0.4)
  await r.clock.advance(1000)
  assert.equal(r.surface.inputError, 'No answer.', 'it stays long enough to be read')
  await r.clock.advance(1000)
  assert.equal(r.surface.inputError, null)
})

test('a key dropped behind a failed move is more than movement: the next move does not clear it', async () => {
  const r = setUp()
  await settle()
  r.answers['state.get'] = () =>
    focusedOn(2, 'app', [space('app', { workspace: spaces[0]!.workspace, lease: humanLease(2) }), spaces[1]!])
  await r.surface.takeControl()
  await settle()
  await r.picture()
  const move = (x: number) => r.surface.pointer({ kind: 'move', x, y: 0.5, mods: [] })

  r.answers['viewer.input'] = () => fail('backend_failed', 'No answer.') as Result<null>
  move(0.2)
  r.surface.keyDown({ key: 'a', code: 'KeyA', repeat: false, shiftKey: false, ctrlKey: false, altKey: false, metaKey: false })
  await r.clock.advance(1000)
  r.answers['viewer.input'] = () => done(null)
  await r.clock.advance(7000)
  move(0.4)
  await r.clock.advance(1000)
  assert.equal(r.surface.inputError, 'No answer.')
})

test('lost typing is still said after a mouse move gets through, and not after the next key does', async () => {
  const r = setUp()
  await settle()
  r.answers['state.get'] = () =>
    focusedOn(2, 'app', [space('app', { workspace: spaces[0]!.workspace, lease: humanLease(2) }), spaces[1]!])
  await r.surface.takeControl()
  await settle()
  await r.picture()
  const key = (code: string) => ({ key: code, code, repeat: false, shiftKey: false, ctrlKey: false, altKey: false, metaKey: false })

  r.answers['viewer.input'] = () => fail('backend_failed', 'No answer.') as Result<null>
  r.surface.keyDown(key('KeyA'))
  await settle()
  await r.clock.advance(300)
  assert.equal(r.surface.inputError, 'No answer.')

  r.answers['viewer.input'] = () => done(null)
  await r.clock.advance(7000)
  r.surface.pointer({ kind: 'move', x: 0.5, y: 0.5, mods: [] })
  await r.clock.advance(1000)
  assert.equal(r.surface.inputError, 'No answer.')

  r.surface.keyDown(key('KeyB'))
  await r.clock.advance(1000)
  assert.equal(r.surface.inputError, null)
})
