// Lost contact with the worker: how it is noticed, what stops, and how the picture comes back.

import { assert, test } from 'orca/testing'
import { settle } from '../../testing/fake-clock.ts'
import { press, rateLimited, rig } from '../../testing/surface-rig.ts'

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
