import { assert, test } from 'orca/testing'
import { fakeClock, settle } from '../../testing/fake-clock.ts'
import { fakeSpace } from '../../testing/fake-space.ts'
import { key, move, press, scroll } from '../../testing/input.ts'
import { linked, rig } from '../../testing/queue-rig.ts'
import { createInputQueue } from './input-queue.ts'
import { fail } from '../result.ts'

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
