// Lost contact with the worker: how it is noticed, what stops, and how the picture comes back.

import { assert, test } from 'orca/testing'
import type { SpaceStatus } from '../../../protocol.ts'
import { done, fail } from '../../core/result.ts'
import { settle } from '../../testing/fake-clock.ts'
import { keyPress, rateLimit, rateLimited, rig } from '../../testing/surface-rig.ts'

test('lost contact stops input; the lease stays as last known', async () => {
  const r = rig()
  await r.control()
  r.surface.keyDown(keyPress('ShiftLeft'))
  await r.clock.advance(500)
  r.answers['state.get'] = () => Promise.reject(new Error('gone'))
  await r.surface.store.refresh()
  await settle()
  assert.equal(r.surface.store.lost, true)
  assert.equal(r.surface.controlling, false)
  assert.equal(r.surface.space!.lease.owner, 'human')
  r.surface.keyDown(keyPress('KeyA'))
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

const SAID = 'Something went wrong with this computer.'

/** Contact is lost: a `state.get` gets no answer. */
async function loseContact(r: ReturnType<typeof rig>) {
  r.answers['state.get'] = () => Promise.reject(new Error('gone'))
  await r.surface.store.refresh()
  await settle()
  assert.equal(r.surface.store.lost, true)
}

/** Every message about lost input there has been, each time it came up. */
function heard(r: ReturnType<typeof rig>) {
  const said: string[] = []
  let up = r.surface.inputError
  r.surface.onChange(() => {
    const next = r.surface.inputError
    if (next !== null && next !== up) said.push(next)
    up = next
  })
  return said
}

/** A batch with `first` is on its way, and waits to be answered; `second` waits behind it. */
async function typing(first = 'KeyA', second: string | null = 'KeyB') {
  const r = rig()
  await r.control()
  let answer!: (result: unknown) => void
  r.answers['viewer.input'] = () => new Promise((resolve) => (answer = resolve))
  r.surface.keyDown(keyPress(first))
  await settle()
  if (second) r.surface.keyDown(keyPress(second))
  return { r, answer: async (result: unknown) => (answer(result), settle()) }
}

test('typing that waits when contact is lost is said to be lost', async () => {
  const { r } = await typing()
  await loseContact(r)
  assert.equal(r.surface.inputError, SAID)
})

test('typing that waits out a rate limit when contact is lost is said too', async () => {
  const r = rig()
  await r.control()
  r.answers['viewer.input'] = rateLimit(5000)
  r.surface.keyDown(keyPress('KeyA'))
  await r.clock.advance(100)
  await loseContact(r)
  assert.equal(r.surface.inputError, SAID)
})

test('it is said once, though the batch on its way fails too', async () => {
  const { r, answer } = await typing()
  const said = heard(r)
  await loseContact(r)
  await answer(fail('backend_failed', 'The link dropped.'))
  await r.clock.advance(5000)
  assert.deepEqual(said, [SAID])
})

const STOPS: SpaceStatus[] = [
  { kind: 'stopped' },
  { kind: 'suspended', why: 'person' },
  { kind: 'busy', op: 'restarting' }
]

for (const status of STOPS) {
  test(`typing that waits for a computer that is ${status.kind} says nothing: that is there to be seen`, async () => {
    const { r } = await typing()
    r.change('app', { status })
    r.post()
    await r.clock.advance(1000)
    assert.equal(r.surface.inputError, null)
  })
}

test('nothing is said when only movement and releases wait', async () => {
  const { r } = await typing('ShiftLeft', null)
  r.surface.keyUp(keyPress('ShiftLeft'))
  r.surface.pointer({ kind: 'move', x: 0.5, y: 0.5, mods: [] })
  await loseContact(r)
  assert.equal(r.surface.inputError, null)
})

test('contact lost while a hand back drains: after one that works, nothing is said', async () => {
  const { r, answer } = await typing()
  const back = r.surface.handBack('')
  await loseContact(r)
  await r.clock.advance(2000)
  assert.equal((await back).ok, true)
  await settle()
  assert.equal(r.surface.space!.lease.owner, 'agent')
  assert.equal(r.surface.inputError, null)
  await answer(done(null))
  assert.equal(r.surface.inputError, null)
})

test('contact lost while a hand back drains: after one that fails, the typing is said to be lost', async () => {
  const { r } = await typing()
  r.answers['lease.handBack'] = () => fail('backend_failed', 'The computer did not answer.')
  const back = r.surface.handBack('')
  await loseContact(r)
  await r.clock.advance(2000)
  assert.equal((await back).ok, false)
  assert.equal(r.surface.inputError, SAID)
})
