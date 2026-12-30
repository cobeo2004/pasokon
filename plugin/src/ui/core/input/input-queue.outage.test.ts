import { assert, test } from 'orca/testing'
import type { Failure, InputEvent, Result } from '../../../protocol.ts'
import { fakeClock, settle } from '../../testing/fake-clock.ts'
import { key, press } from '../../testing/input.ts'
import { createInputQueue } from './input-queue.ts'
import { done, fail } from '../result.ts'

/** A Space that fails every send for a while, and otherwise takes each event. */
function outage() {
  const clock = fakeClock(1000)
  const down = new Set<string>()
  const sent: InputEvent[][] = []
  const reports: Failure[] = []
  let brokenUntil = 0
  const queue = createInputQueue({
    now: clock.now,
    setTimer: clock.setTimer,
    onError: (failure) => reports.push(failure),
    send: async (events) => {
      sent.push(events)
      if (clock.now() < brokenUntil) return fail('backend_failed', 'The desktop did not answer.')
      for (const e of events) {
        if (e.kind !== 'key' && e.kind !== 'button') continue
        const name = e.kind === 'key' ? e.code : e.button
        if (e.down) down.add(name)
        else down.delete(name)
      }
      return done(null)
    }
  })
  return {
    clock,
    queue,
    sent,
    reports,
    down,
    break: (ms: number) => (brokenUntil = clock.now() + ms),
    push: (...events: InputEvent[]) => events.forEach(queue.push)
  }
}

for (const ms of [50, 300]) {
  test(`an outage of ${ms} ms while Shift and the left button are let go ends with nothing down`, async () => {
    const o = outage()
    o.push(key('ShiftLeft', true), press(true))
    await o.clock.advance(200)
    o.break(ms)
    o.push(press(false), key('ShiftLeft', false))
    await o.clock.advance(2000)
    assert.deepEqual([...o.down], [])
    assert.equal(o.reports.length, 1)
  })
}

test('a key pressed again during the wait is not released under the finger', async () => {
  const o = outage()
  o.push(key('ShiftLeft', true), press(true))
  await o.clock.advance(200)
  o.break(50)
  o.push(key('ShiftLeft', false))
  await o.clock.advance(100)
  o.push(key('ShiftLeft', true)) // the outage is over, and the retry is still to come
  await o.clock.advance(10_000)
  assert.deepEqual([...o.down], ['ShiftLeft'], 'the button was let go, Shift is held again')
})

test('a key pressed and let go during the wait is not released again', async () => {
  const o = outage()
  o.push(key('ShiftLeft', true))
  await o.clock.advance(200)
  o.break(50)
  o.push(key('ShiftLeft', false))
  await o.clock.advance(100)
  o.push(key('ShiftLeft', true), key('ShiftLeft', false))
  await o.clock.advance(100)
  const count = o.sent.length
  await o.clock.advance(10_000)
  assert.equal(o.sent.length, count)
})

for (const [name, end] of [
  ['clear()', (o: ReturnType<typeof outage>) => o.queue.clear()],
  [
    'stale_lease',
    async (o: ReturnType<typeof outage>) => {
      o.push(key('KeyS', true)) // its answer says the lease moved
      await settle()
    }
  ],
  [
    'viewer_gone',
    async (o: ReturnType<typeof outage>) => {
      o.push(key('KeyS', true))
      await settle()
    }
  ]
] as const) {
  test(`${name} during the wait sends no more releases`, async () => {
    const clock = fakeClock(1000)
    const sent: InputEvent[][] = []
    let answer: Result = fail('backend_failed', 'no')
    const queue = createInputQueue({
      now: clock.now,
      setTimer: clock.setTimer,
      onError() {},
      send: async (events) => (sent.push(events), answer)
    })
    queue.push(key('ShiftLeft', true))
    await clock.advance(200) // the press, then the release, both fail
    if (name !== 'clear()') answer = fail(name, 'moved on')
    await end({ queue, push: queue.push } as unknown as ReturnType<typeof outage>)
    const count = sent.length
    await clock.advance(60_000)
    assert.equal(sent.length, count)
    assert.equal(clock.pending(), 0)
  })
}

test('typing lost after the releases failed is said again', async () => {
  const o = outage()
  o.push(key('ShiftLeft', true))
  await o.clock.advance(200)
  o.break(60_000)
  o.push(key('KeyA', true))
  await o.clock.advance(100)
  assert.equal(o.reports.length, 1)
  o.push(key('KeyB', true))
  await o.clock.advance(100)
  assert.equal(o.reports.length, 2)
})
