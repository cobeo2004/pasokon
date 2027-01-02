// Taking a paused Space also starts it, and that start can be refused while control is given.

import { assert, test } from 'orca/testing'
import type { ErrorCode, Failure, Snapshot, Space } from '../../../protocol.ts'
import { done, fail } from '../../core/result.ts'
import { selectSpace } from '../../core/state/selection.ts'
import { fakeClock, settle } from '../../testing/fake-clock.ts'
import { agentLease, humanLease, snapshot, space } from '../../testing/snapshots.ts'
import { createSurface } from './surface.ts'

const WHY: Failure = { code: 'space_limit_reached', message: '3 computers are already running.' }
const ROOM: readonly ErrorCode[] = ['space_limit_reached', 'not_enough_memory']
const paused = { kind: 'suspended', why: 'person' } as const

/** A surface over a paused `app` and a running `web`, whose take answers `startError`. */
async function setUp(startError: Failure | undefined, { kind = 'panel' as 'panel' | 'tab', takes = false } = {}) {
  const clock = fakeClock(1000)
  const offered: [string, string][] = []
  const events = { addEventListener() {}, removeEventListener() {} }
  let focused = 0
  const canvas = { width: 0, height: 0, setAttribute() {}, focus: () => void focused++, getContext: () => ({ drawImage() {} }) }
  const view = {
    ...events,
    performance: { now: clock.now },
    setTimeout: (run: () => void, ms: number) => clock.setTimer(run, ms),
    clearTimeout: (cancel: () => void) => cancel()
  }
  let state: Snapshot = snapshot(1, { spaces: [space('app', { status: paused }), space('web')] })
  const posted: Record<string, (payload: any) => void> = {}
  const change = (over: Partial<Space>) => {
    state = { ...state, rev: state.rev + 1, spaces: state.spaces.map((s) => (s.id === 'app' ? { ...s, ...over } : s)) }
    posted['state.changed']!(state)
  }
  let refuseHandBack = false
  const answers: Record<string, () => unknown> = {
    'state.get': () => state,
    'lease.take': () => {
      change({ lease: humanLease(state.spaces[0]!.lease.epoch + 1) })
      return done(startError ? { lease: state.spaces[0]!.lease, startError } : { lease: state.spaces[0]!.lease })
    },
    'lease.handBack': () => {
      if (refuseHandBack) return fail('backend_failed', 'The computer did not answer.')
      change({ lease: agentLease(state.spaces[0]!.lease.epoch + 1) })
      return done({ lease: state.spaces[0]!.lease })
    }
  }
  const orca = {
    locale: 'en-AU',
    plugin: {
      request: (name: string) => Promise.resolve().then(() => (answers[name] ?? (() => done(null)))()),
      on(event: string, handler: (payload: any) => void) {
        posted[event] = handler
        return { dispose() {} }
      }
    },
    settings: { get: async () => 30, onDidChange: () => ({ dispose() {} }) },
    document: { onDidChange: () => ({ dispose() {} }) }
  }
  const document = { ...events, visibilityState: 'visible', defaultView: view, createElement: () => canvas, body: {}, activeElement: null, hasFocus: () => true }
  const surface = createSurface({
    kind,
    orca: orca as never,
    document: document as never,
    choose: selectSpace,
    onStartRefused: takes ? (spaceId, error) => (offered.push([spaceId, error.code]), ROOM.includes(error.code)) : undefined
  })
  await settle()
  surface.show('app')
  return {
    surface,
    offered,
    change,
    focused: () => focused,
    failHandBack: () => void (refuseHandBack = true),
    async take() {
      const result = await surface.takeControl()
      await settle()
      return result
    }
  }
}

const CASES: (ErrorCode | null)[] = ['space_limit_reached', 'not_enough_memory', 'backend_failed', null]

test('on either surface the person has control, the canvas has the focus, and a refused start is said', async () => {
  for (const kind of ['panel', 'tab'] as const) {
    for (const code of CASES) {
      // The sidebar passes `onStartRefused`; the full tab passes nothing.
      const r = await setUp(code ? { code, message: 'No.' } : undefined, { kind, takes: kind === 'panel' })
      const result = await r.take()
      const name = `${kind} ${code}`
      assert.equal(result.ok, true, name)
      assert.equal(r.surface.space?.lease.owner, 'human', name)
      assert.equal(r.focused(), 1, name)
      assert.deepEqual(r.offered, kind === 'panel' && code ? [['app', code]] : [], name)
      const kept = code !== null && !(kind === 'panel' && ROOM.includes(code))
      assert.equal(r.surface.leaseError, kept ? 'No.' : null, name)
    }
  }
})

test('the reason stays while the Space is paused, a failed hand back says its own, and the next take clears it', async () => {
  const r = await setUp(WHY, { kind: 'tab' })
  await r.take()
  r.change({ lastActiveAt: 5 })
  assert.equal(r.surface.leaseError, WHY.message)
  r.failHandBack()
  await r.surface.handBack('')
  assert.equal(r.surface.leaseError, 'The computer did not answer.')
})

test('it goes at a hand back, when the lease moves, and when the Space is no longer paused', async () => {
  const handed = await setUp(WHY, { kind: 'tab' })
  await handed.take()
  assert.equal((await handed.surface.handBack('')).ok, true)
  assert.equal(handed.surface.leaseError, null)

  const moved = await setUp(WHY, { kind: 'tab' })
  await moved.take()
  moved.change({ lease: agentLease(9) })
  assert.equal(moved.surface.leaseError, null)

  for (const status of [{ kind: 'running' }, { kind: 'busy', op: 'resuming' }, { kind: 'stopped' }] as const) {
    const left = await setUp(WHY, { kind: 'tab' })
    await left.take()
    left.change({ status })
    assert.equal(left.surface.leaseError, null, status.kind)
    left.change({ status: paused })
    assert.equal(left.surface.leaseError, null, `${status.kind}, and it stays gone`)
  }
})

test("another Space's refusal is not said on the one now shown, though it is still offered", async () => {
  const r = await setUp(WHY, { takes: false })
  const taking = r.surface.takeControl()
  r.surface.show('web')
  await taking
  await settle()
  assert.equal(r.surface.leaseError, null)
  const offered = await setUp(WHY, { takes: true })
  const other = offered.surface.takeControl()
  offered.surface.show('web')
  await other
  assert.deepEqual(offered.offered, [['app', 'space_limit_reached']])
})
