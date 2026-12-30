import { assert, test } from 'orca/testing'
import type { Failure, InputEvent, Result } from '../../../protocol.ts'
import { fakeClock, settle } from '../../testing/fake-clock.ts'
import { fakeSpace } from '../../testing/fake-space.ts'
import { click, key, move, press, scroll } from '../../testing/input.ts'
import { createInputQueue } from './input-queue.ts'
import { done, fail } from '../result.ts'

const rateLimited = (retryAfterMs: number) => Object.assign(new Error('slow down'), { code: 'rate_limited', retryAfterMs })

/** A queue whose sends a test answers by hand. */
function rig() {
  const clock = fakeClock(1000)
  const sent: InputEvent[][] = []
  const reports: Failure[] = []
  const waiting: { resolve: (result: Result) => void; reject: (error: Error) => void }[] = []
  const queue = createInputQueue({
    send: (events) => {
      sent.push(events)
      return new Promise<Result>((resolve, reject) => waiting.push({ resolve, reject }))
    },
    now: clock.now,
    setTimer: clock.setTimer,
    onError: (failure) => reports.push(failure)
  })
  return {
    clock,
    sent,
    reports,
    queue,
    push: (...events: InputEvent[]) => events.forEach(queue.push),
    async answer(result: Result = done(null)) {
      waiting.shift()!.resolve(result)
      await settle()
    },
    async refuse(error: Error) {
      waiting.shift()!.reject(error)
      await settle()
    },
    /** Sends a first key so that whatever follows gathers behind a call in flight. */
    async occupy() {
      queue.push(key('F1', true))
      queue.push(key('F1', false))
      await settle()
    }
  }
}

/** A queue sending to a Space behind a link whose answers take `latency` ms. */
function linked(latency: number) {
  const clock = fakeClock(1000)
  const space = fakeSpace(clock, { latency })
  const reports: Failure[] = []
  const queue = createInputQueue({
    send: space.send,
    now: clock.now,
    setTimer: clock.setTimer,
    onError: (failure) => reports.push(failure)
  })
  return { clock, space, reports, queue, push: (...events: InputEvent[]) => events.forEach(queue.push) }
}

const kinds = (events: InputEvent[]) => events.map((e) => (e.kind === 'key' ? `${e.code}${e.down ? '+' : '-'}` : e.kind))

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

test('stale_lease drops the queue and what is held, and says nothing', async () => {
  const r = rig()
  r.push(press(true))
  await settle()
  r.push(key('KeyA', true))
  await r.answer(fail('stale_lease', 'moved on'))
  r.queue.releaseAll()
  await r.clock.advance(5000)
  assert.equal(r.sent.length, 1)
  assert.deepEqual(r.reports, [])
  r.push(key('KeyB', true))
  await settle()
  assert.deepEqual(kinds(r.sent[1]!), ['KeyB+'])
})

/** Both ways a send can fail for a reason other than the lease, the viewer or the rate limit. */
const failures = [
  ['backend_failed', (r: ReturnType<typeof rig>) => r.answer(fail('backend_failed', 'The desktop did not answer.'))],
  ['a thrown timeout', (r: ReturnType<typeof rig>) => r.refuse(Object.assign(new Error('gone'), { code: 'timeout' }))]
] as const

const downs = (batch: InputEvent[]) => batch.filter((e) => (e.kind === 'key' || e.kind === 'button') && e.down)

for (const [name, failNow] of failures) {
  test(`after ${name} the queue is dropped, what the Space may hold is let go, and it is said once`, async () => {
    const r = rig()
    r.push(key('ShiftLeft', true))
    await settle()
    await r.answer()
    r.push(press(true, 0.2))
    await settle()
    r.push(key('KeyA', true)) // waits behind the press, so the Space never had it
    await failNow(r)
    assert.equal(r.reports.length, 1)
    assert.equal(r.reports[0]!.code, 'backend_failed')
    assert.deepEqual(kinds(r.sent[2]!), ['button', 'ShiftLeft-'], 'newest first')
    assert.deepEqual(downs(r.sent[2]!), [])
    await r.answer()
    r.queue.releaseAll()
    await r.clock.advance(5000)
    assert.equal(r.sent.length, 3, 'nothing is left to release')
  })

  test(`an up that fails with ${name} is sent again`, async () => {
    const r = rig()
    r.push(key('ShiftLeft', true))
    await settle()
    await r.answer()
    r.push(key('ShiftLeft', false))
    await settle()
    await failNow(r)
    assert.deepEqual(kinds(r.sent[2]!), ['ShiftLeft-'])
  })

  test(`when the releases fail with ${name} too, they go again each second, five times, then wait for blur and hand back`, async () => {
    const r = rig()
    r.push(key('ShiftLeft', true))
    await settle()
    await r.answer()
    r.push(key('KeyA', true))
    await settle()
    await failNow(r) // the typing
    await failNow(r) // the releases, sent at once
    for (let i = 0; i < 5; i++) {
      await r.clock.advance(999)
      assert.equal(r.sent.length, 3 + i)
      await r.clock.advance(1)
      assert.deepEqual(kinds(r.sent[3 + i]!), ['KeyA-', 'ShiftLeft-'])
      await failNow(r)
    }
    await r.clock.advance(60_000)
    assert.equal(r.sent.length, 8, 'no more after the fifth')
    r.queue.releaseAll() // blur
    await settle()
    assert.deepEqual(kinds(r.sent[8]!), ['KeyA-', 'ShiftLeft-'])
    await failNow(r)
    await r.clock.advance(60_000)
    assert.equal(r.sent.length, 9)
    r.queue.releaseAll() // hand back
    await settle()
    await r.answer()
    r.queue.releaseAll()
    await r.clock.advance(5000)
    assert.equal(r.sent.length, 10, 'nothing is left')
    assert.equal(r.reports.length, 1)
  })
}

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

test('typing dropped behind a release that fails is said too', async () => {
  const r = rig()
  r.push(key('ShiftLeft', true))
  await settle()
  await r.answer(fail('backend_failed', 'no')) // releases go out
  await r.clock.advance(0)
  r.push(key('KeyB', true)) // waits behind them
  await r.answer(fail('backend_failed', 'no'))
  assert.equal(r.reports.length, 2)
})

test('a failure after a later success is said again', async () => {
  const r = rig()
  r.push(key('KeyA', true))
  await settle()
  await r.answer(fail('backend_failed', 'no'))
  await r.answer() // the release
  r.push(key('KeyB', true))
  await settle()
  await r.answer(fail('backend_failed', 'no'))
  assert.equal(r.reports.length, 2)
})

test('viewer_gone forgets what is held: the worker let go when the viewer ended', async () => {
  const r = rig()
  r.push(press(true))
  await settle()
  await r.answer(fail('viewer_gone', 'gone'))
  r.queue.releaseAll()
  await r.clock.advance(5000)
  assert.equal(r.sent.length, 1)
  assert.equal(r.reports.length, 1)
})

test('releaseAll sends an up for everything held, newest first and at the last position', async () => {
  const r = rig()
  r.push(key('ShiftLeft', true))
  await settle()
  r.push(press(true, 0.1), key('KeyA', true), key('KeyA', true), move(0.8))
  r.queue.releaseAll()
  r.queue.releaseAll()
  await r.answer()
  assert.deepEqual(r.sent[1]!.slice(-3), [
    { kind: 'key', key: 'KeyA', code: 'KeyA', down: false, repeat: false, mods: [] },
    { kind: 'button', button: 'left', down: false, x: 0.8, y: 0.8, mods: [] },
    { kind: 'key', key: 'ShiftLeft', code: 'ShiftLeft', down: false, repeat: false, mods: [] }
  ])
})

test('what was already released is not released again', async () => {
  const r = rig()
  r.push(...click(), key('KeyA', true), key('KeyA', false))
  await r.answer()
  await r.answer()
  r.queue.releaseAll()
  await r.clock.advance(5000)
  assert.equal(r.sent.flat().length, 4)
})

test('clear drops everything, and the outcome of the old call is ignored', async () => {
  const r = rig()
  r.push(press(true))
  await settle()
  r.push(key('KeyA', true))
  r.queue.clear()
  r.push(key('KeyB', true))
  await settle()
  assert.equal(r.sent.length, 1, 'still one call at a time')
  await r.answer(fail('backend_failed', 'too late'))
  assert.deepEqual(r.reports, [])
  assert.deepEqual(kinds(r.sent[1]!), ['KeyB+'])
})

test('clear cancels a waiting resend', async () => {
  const r = rig()
  r.push(key('KeyA', true))
  await settle()
  await r.refuse(rateLimited(1000))
  r.queue.clear()
  await r.clock.advance(5000)
  assert.equal(r.sent.length, 1)
})

test('drain resolves when everything has been answered', async () => {
  const r = rig()
  await r.queue.drain()
  r.push(key('KeyA', true))
  await settle()
  r.push(key('KeyA', false))
  let drained = false
  void r.queue.drain().then(() => (drained = true))
  await r.answer()
  assert.equal(drained, false)
  await r.answer()
  assert.equal(drained, true)
  assert.equal(r.clock.pending(), 0, 'no timer left behind')
})

test('drain rejects after 2 s', async () => {
  const r = rig()
  r.push(key('KeyA', true))
  let outcome = 'waiting'
  void r.queue.drain().then(
    () => (outcome = 'resolved'),
    () => (outcome = 'rejected')
  )
  await r.clock.advance(1999)
  assert.equal(outcome, 'waiting')
  await r.clock.advance(1)
  assert.equal(outcome, 'rejected')
})

test('a key let go while its release is on the way is released again', async () => {
  const w = linked(50)
  w.push(key('ShiftLeft', true), press(true))
  await w.clock.advance(300)
  w.space.drop(80)
  w.push(key('KeyA', true))
  await w.clock.advance(60) // that failed, and the releases are on their way, unanswered
  w.push(key('KeyA', false), press(false), key('ShiftLeft', false))
  await w.clock.advance(60_000)
  assert.deepEqual([...w.space.down], [])
})

test('moving the mouse in an outage neither restarts the tries nor reports again', async () => {
  const w = linked(30)
  w.push(key('ShiftLeft', true))
  await w.clock.advance(300)
  w.space.drop(10_000)
  for (let i = 0; i < 400; i++) {
    w.push(move((i % 100) / 100))
    await w.clock.advance(25)
  }
  assert.equal(w.reports.length, 1)
})

test('the first send that gets through pays what is still owed, however many tries were spent', async () => {
  const w = linked(20)
  w.push(key('ShiftLeft', true))
  await w.clock.advance(300)
  w.space.drop(7000)
  w.push(key('ShiftLeft', false))
  await w.clock.advance(8000)
  assert.deepEqual([...w.space.down], ['ShiftLeft'], 'the release and all five tries failed')
  w.push(move(0.2))
  await w.clock.advance(500)
  assert.deepEqual([...w.space.down], [])
})

test('what is owed goes out before a new press, so an old Control cannot make W into Ctrl+W', async () => {
  // While the next try waits, and after the last one has failed.
  for (const [outage, wait] of [[60, 350], [7000, 8000]] as const) {
    const w = linked(20)
    w.push(key('ControlLeft', true))
    await w.clock.advance(300)
    w.space.drop(outage)
    w.push(key('ControlLeft', false))
    await w.clock.advance(wait)
    w.push(key('KeyW', true))
    await w.clock.advance(5000)
    assert.deepEqual(w.space.arrived, ['ControlLeft+', 'ControlLeft-', 'KeyW+'], `after ${outage} ms`)
  }
})

test('what is owed goes out before a scroll, so an old Control cannot make it a zoom', async () => {
  // While the next try waits, and after the last one has failed.
  for (const [outage, wait] of [[60, 350], [7000, 8000]] as const) {
    const w = linked(20)
    w.push(key('ControlLeft', true))
    await w.clock.advance(300)
    w.space.drop(outage)
    w.push(key('ControlLeft', false))
    await w.clock.advance(wait)
    w.push(scroll(10))
    await w.clock.advance(5000)
    assert.deepEqual(w.space.arrived, ['ControlLeft+', 'ControlLeft-', 'scroll'], `after ${outage} ms`)
  }
})

test('a failed move is not reported when what waits behind it is kept and arrives', async () => {
  const w = linked(50)
  w.push(key('ControlLeft', true))
  await w.clock.advance(300)
  w.space.drop(520)
  w.push(key('ControlLeft', false))
  await w.clock.advance(500)
  w.push(move(0.3)) // fails, with the key behind it
  await w.clock.advance(30)
  w.push(key('KeyW', true))
  await w.clock.advance(5000)
  assert.equal(w.space.arrived.at(-1), 'KeyW+', 'nothing was lost')
  assert.equal(w.reports.length, 1, 'only the release that failed at first')
})

test('releaseAll stops the next try, so what is owed goes out once', async () => {
  const w = linked(150)
  w.push(key('ShiftLeft', true))
  await w.clock.advance(500)
  w.space.drop(200)
  w.push(key('ShiftLeft', false))
  await w.clock.advance(1250) // the next try is 50 ms away
  w.queue.releaseAll()
  await w.clock.advance(3000)
  assert.deepEqual(w.space.arrived, ['ShiftLeft+', 'ShiftLeft-'])
})


test('after pause the releases get their five tries again', async () => {
  const r = rig()
  const broken = fail('backend_failed', 'The desktop did not answer.')
  r.push(key('ShiftLeft', true))
  await settle()
  await r.answer()
  r.push(key('KeyA', true))
  await settle()
  await r.answer(broken) // the typing
  await r.answer(broken) // the releases, sent at once
  for (let i = 0; i < 5; i++) {
    await r.clock.advance(1000)
    await r.answer(broken)
  }
  r.queue.pause() // contact is lost
  r.queue.releaseAll() // and back
  await settle()
  const before = r.sent.length
  await r.answer(broken)
  for (let i = 1; i <= 5; i++) {
    await r.clock.advance(1000)
    assert.equal(r.sent.length, before + i, `try ${i}`)
    await r.answer(broken)
  }
})

// A move that fails mid drag lets the button go as well, which cuts the drag short.
test('a lost move counts as movement only while nothing is held', async () => {
  for (const [name, held, movesOnly] of [
    ['nothing held', [], true],
    ['the left button held', [press(true, 0.2)], false],
    ['Shift held', [key('ShiftLeft', true)], false]
  ] as const) {
    const clock = fakeClock(1000)
    const space = fakeSpace(clock)
    const told: boolean[] = []
    const queue = createInputQueue({
      send: space.send,
      now: clock.now,
      setTimer: clock.setTimer,
      onError: (_failure, only) => told.push(only)
    })
    for (const event of held) queue.push(event)
    await clock.advance(500)
    space.drop(100)
    queue.push(move(0.4))
    await clock.advance(2000)
    assert.deepEqual(told, [movesOnly], name)
  }
})
