import { assert, test } from 'orca/testing'
import type { InputEvent, Result } from '../../../protocol.ts'
import { fakeClock, settle } from '../../testing/fake-clock.ts'
import { click, key, move, press, scroll } from '../../testing/input.ts'
import { kinds, rateLimited, rig } from '../../testing/queue-rig.ts'
import { createInputQueue } from './input-queue.ts'
import { done } from '../result.ts'

test('the first event goes at once and the rest wait for that call, in order', async () => {
  const r = rig()
  r.push(key('KeyA', true))
  r.push(key('KeyA', false), ...click(0.2), key('KeyB', true))
  await settle()
  assert.equal(r.sent.length, 1)
  await r.answer()
  assert.equal(r.sent.length, 2)
  assert.deepEqual(kinds(r.sent[1]!), ['KeyA-', 'button', 'button', 'KeyB+'])
})

test('consecutive moves become the last one', async () => {
  const r = rig()
  await r.occupy()
  r.push(move(0.1), move(0.2), move(0.3), key('KeyA', true), move(0.4), move(0.5))
  await r.answer()
  assert.deepEqual(r.sent[1]!.slice(-3), [move(0.3), key('KeyA', true), move(0.5)])
})

test('consecutive scrolls with the same modifiers add up', async () => {
  const r = rig()
  await r.occupy()
  r.push(scroll(10), scroll(5), scroll(1, ['shift']), scroll(2, ['shift']), scroll(4))
  await r.answer()
  assert.deepEqual(r.sent[1]!.slice(-3), [scroll(15), scroll(3, ['shift']), scroll(4)])
})

test('a drag keeps 8 evenly spaced points, the first and the last among them', async () => {
  const r = rig()
  await r.occupy()
  r.push(press(true, 0))
  for (let i = 0; i < 30; i++) r.push(move(i / 100))
  r.push(press(false, 0.3))
  await r.answer()
  const batch = r.sent[1]!.slice(1)
  const xs = batch.filter((e) => e.kind === 'move').map((e) => (e as { x: number }).x)
  assert.deepEqual(xs, [0, 4, 8, 12, 17, 21, 25, 29].map((i) => i / 100))
  assert.deepEqual(batch.map((e) => e.kind), ['button', ...xs.map(() => 'move'), 'button'])
})

test('moves after the button is released are not drag points', async () => {
  const r = rig()
  await r.occupy()
  r.push(press(true, 0), move(0.1), move(0.2), press(false, 0.2), move(0.3), move(0.4))
  await r.answer()
  assert.deepEqual(r.sent[1]!.slice(1), [press(true, 0), move(0.1), move(0.2), press(false, 0.2), move(0.4)])
})

test('a batch holds at most 64 events', async () => {
  const r = rig()
  await r.occupy()
  for (let i = 0; i < 100; i++) r.push(key(`K${i}`, true))
  await r.answer()
  await r.answer()
  assert.deepEqual(
    r.sent.slice(1).map((batch) => batch.length),
    [64, 37]
  )
})

test('a batch of only moves waits 125 ms after the last batch', async () => {
  const r = rig()
  r.push(move(0.1))
  await r.answer()
  r.push(move(0.2))
  await r.clock.advance(124)
  assert.equal(r.sent.length, 1)
  await r.clock.advance(1)
  assert.deepEqual(r.sent[1], [move(0.2)])
})

test('a batch of only moves needs 10 tokens, a key only 1', async () => {
  const r = rig()
  for (let i = 0; i < 20; i++) {
    r.push(key('KeyA', i % 2 === 0))
    await r.answer()
  }
  r.push(move(0.5))
  await r.clock.advance(1249)
  assert.equal(r.sent.length, 20)
  await r.clock.advance(1)
  assert.equal(r.sent.length, 21)
  await r.answer()
  r.push(move(0.6))
  await r.clock.advance(10)
  assert.equal(r.sent.length, 21)
  r.push(key('KeyB', true)) // overtakes the wait and takes the move with it, in order
  await settle()
  assert.deepEqual(r.sent[21], [move(0.6), key('KeyB', true)])
})

test('a click during constant movement goes out as soon as the call in flight returns', async () => {
  const r = rig()
  for (let i = 0; i < 300; i++) {
    r.push(move((i % 100) / 100))
    await r.clock.advance(16)
    if (r.sent.length && i % 9 === 8) await r.answer().catch(() => {})
  }
  r.push(move(0.01))
  await r.clock.advance(200)
  const before = r.sent.length
  r.push(move(0.5), ...click(0.7))
  await settle()
  assert.equal(r.sent.length, before, 'one call at a time')
  await r.answer()
  assert.equal(r.sent.length, before + 1, 'no waiting once it returns')
  assert.deepEqual(r.sent.at(-1)!.slice(-2), click(0.7))
})

test('bucket: 10 minutes of movement and 16 key events a second never pass 100 sends in any 10 s', async () => {
  const clock = fakeClock()
  const at: number[] = []
  const keys: InputEvent[] = []
  const delivered: InputEvent[] = []
  const queue = createInputQueue({
    send: async (events) => {
      at.push(clock.now())
      delivered.push(...events.filter((e) => e.kind === 'key'))
      return done(null)
    },
    now: clock.now,
    setTimer: clock.setTimer,
    onError: () => assert.fail('no failure expected')
  })
  let nextKey = 0
  for (let ms = 0; ms < 600_000; ms += 16) {
    queue.push(move((ms % 1000) / 1000))
    while (nextKey <= ms) {
      const event = key('KeyA', keys.length % 2 === 0)
      keys.push(event)
      queue.push(event)
      nextKey += 62.5
    }
    await clock.advance(16)
  }
  await clock.advance(5000)
  let start = 0
  let worst = 0
  for (let i = 0; i < at.length; i++) {
    while (at[i]! - at[start]! >= 10_000) start++
    worst = Math.max(worst, i - start + 1)
  }
  assert.ok(worst <= 100, `${worst} sends in one window`)
  assert.ok(worst >= 90, `the run reaches the budget (${worst})`)
  assert.deepEqual(delivered, keys, 'every key arrived, in order')
})

test('rate_limited waits retryAfterMs, then sends the same batch again', async () => {
  const r = rig()
  r.push(...click(0.1))
  await settle()
  r.push(key('KeyA', true))
  await r.refuse(rateLimited(3000))
  await r.clock.advance(2999)
  assert.equal(r.sent.length, 1)
  await r.clock.advance(1)
  assert.equal(r.sent.length, 2)
  assert.deepEqual(r.sent[1], r.sent[0])
  await r.answer()
  await r.answer()
  assert.deepEqual(r.sent[2], [press(false, 0.1), key('KeyA', true)])
  assert.deepEqual(r.reports, [])
})

test('a press is never lost, reordered or merged across rate_limited, calls in flight and drags', async () => {
  let seed = 7
  const random = (n: number) => (seed = (seed * 1103515245 + 12345) % 2147483648) % n
  const clock = fakeClock()
  const pushed: InputEvent[] = []
  const accepted: InputEvent[] = []
  const queue = createInputQueue({
    send: (events) =>
      new Promise<Result>((resolve, reject) => {
        const limited = random(5) === 0
        clock.setTimer(() => {
          if (limited) return reject(rateLimited(random(900)))
          accepted.push(...events)
          resolve(done(null))
        }, random(300))
      }),
    now: clock.now,
    setTimer: clock.setTimer,
    onError: () => assert.fail('no failure expected')
  })
  let held = false
  for (let i = 0; i < 3000; i++) {
    const roll = random(10)
    let event: InputEvent
    if (roll < 2) event = press((held = !held), random(100) / 100)
    else if (roll < 4) event = key(`K${random(4)}`, random(2) === 0)
    else event = move(random(1000) / 1000)
    if (event.kind !== 'move') pushed.push(event)
    queue.push(event)
    await clock.advance(random(40))
  }
  await clock.advance(600_000)
  assert.deepEqual(accepted.filter((e) => e.kind !== 'move'), pushed)
})
