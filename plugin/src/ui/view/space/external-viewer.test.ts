import { assert, test } from 'orca/testing'
import type { Result } from '../../../protocol.ts'
import { done, fail } from '../../core/result.ts'
import { fakeClock, settle } from '../../testing/fake-clock.ts'
import type { Request } from '../../core/state/store.ts'
import { createExternalViewer } from './external-viewer.ts'

type Answer = Result<{ url: string; expiresAt: number }>

function setUp() {
  const clock = fakeClock(1000)
  const calls: unknown[] = []
  const waiting: { resolve: (answer: Answer) => void; reject: (error: Error) => void }[] = []
  let changes = 0
  const request = ((name: string, input: unknown) => {
    calls.push([name, input])
    return new Promise((resolve, reject) => waiting.push({ resolve: resolve as (answer: Answer) => void, reject }))
  }) as Request
  const viewer = createExternalViewer({ request, now: clock.now, setTimer: clock.setTimer, onChange: () => changes++ })
  const answer = async (value: Answer) => {
    waiting.shift()!.resolve(value)
    await settle()
  }
  return { clock, calls, viewer, answer, waiting, changes: () => changes }
}

const url = (expiresAt: number, address = 'http://127.0.0.1:9/x/one/'): Answer => done({ url: address, expiresAt })

test('it asks once, is preparing until the answer, then has the address', async () => {
  const { calls, viewer, answer, changes } = setUp()
  viewer.prepare('app', 'app:1')
  viewer.prepare('app', 'app:1')
  assert.deepEqual(calls, [['external.prepare', { spaceId: 'app' }]])
  assert.deepEqual(viewer.state('app:1'), { kind: 'preparing' })
  await answer(url(61_000))
  assert.deepEqual(viewer.state('app:1'), { kind: 'ready' })
  assert.equal(changes(), 1)
  viewer.prepare('app', 'app:1')
  assert.equal(calls.length, 1)
})

test('an address is used once', async () => {
  const { calls, viewer, answer } = setUp()
  viewer.prepare('app', 'app:1')
  await answer(url(61_000))
  assert.equal(viewer.take('app:1'), 'http://127.0.0.1:9/x/one/')
  assert.equal(viewer.take('app:1'), null)
  viewer.prepare('app', 'app:1')
  assert.equal(calls.length, 2)
})

test('an address is for one Space and one lease', async () => {
  const { calls, viewer, answer } = setUp()
  viewer.prepare('app', 'app:1')
  await answer(url(61_000))
  assert.deepEqual(viewer.state('app:2'), { kind: 'preparing' })
  assert.equal(viewer.take('app:2'), null)
  viewer.prepare('app', 'app:2')
  assert.equal(calls.length, 2)
})

test('once it has expired it is not used, and is asked for again', async () => {
  const { clock, calls, viewer, answer, changes } = setUp()
  viewer.prepare('app', 'app:1')
  await answer(url(61_000))
  await clock.advance(59_999)
  assert.deepEqual(viewer.state('app:1'), { kind: 'ready' })
  await clock.advance(1)
  assert.equal(changes(), 2, 'the menu is told')
  assert.deepEqual(viewer.state('app:1'), { kind: 'preparing' })
  assert.equal(viewer.take('app:1'), null)
  viewer.prepare('app', 'app:1')
  assert.equal(calls.length, 2)
})

test('a refusal and a lost answer are shown, and the next ask tries again', async () => {
  const { calls, viewer, answer, waiting } = setUp()
  viewer.prepare('app', 'app:1')
  await answer(fail('not_supported', 'No viewer here.'))
  assert.deepEqual(viewer.state('app:1'), { kind: 'failed', message: 'No viewer here.' })
  viewer.prepare('app', 'app:1')
  assert.deepEqual(viewer.state('app:1'), { kind: 'preparing' })
  waiting.shift()!.reject(new Error('gone'))
  await settle()
  assert.deepEqual(viewer.state('app:1'), { kind: 'failed', message: 'Something went wrong with this computer.' })
  assert.equal(calls.length, 2)
})

test('a late answer for a Space that was left is dropped', async () => {
  const { viewer, answer } = setUp()
  viewer.prepare('app', 'app:1')
  viewer.prepare('docs', 'docs:1')
  await answer(url(61_000, 'http://127.0.0.1:9/x/app/'))
  assert.deepEqual(viewer.state('docs:1'), { kind: 'preparing' })
  await answer(url(61_000, 'http://127.0.0.1:9/x/docs/'))
  assert.equal(viewer.take('docs:1'), 'http://127.0.0.1:9/x/docs/')
})

test('an open menu can tell what has not been asked for, so it never asks again after a refusal', async () => {
  const { clock, viewer, answer } = setUp()
  assert.equal(viewer.unasked('app:1'), true)
  viewer.prepare('app', 'app:1')
  assert.equal(viewer.unasked('app:1'), false)
  await answer(fail('not_supported', 'No viewer here.'))
  assert.equal(viewer.unasked('app:1'), false)
  viewer.prepare('app', 'app:1')
  await answer(url(61_000))
  assert.equal(viewer.unasked('app:2'), true, 'the lease moved')
  await clock.advance(60_000)
  assert.equal(viewer.unasked('app:1'), true, 'it expired')
})

test('an address that is already too old is a failure, not something to ask for again at once', async () => {
  const { calls, viewer, answer, clock } = setUp()
  viewer.prepare('app', 'app:1')
  await answer(url(1000))
  assert.deepEqual(viewer.state('app:1'), { kind: 'failed', message: 'Something went wrong with this computer.' })
  assert.equal(viewer.unasked('app:1'), false)
  assert.equal(clock.pending(), 0)
  assert.equal(calls.length, 1)
})
